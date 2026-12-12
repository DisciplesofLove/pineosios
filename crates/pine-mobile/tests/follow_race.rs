//! A background follow whose check began before a connection change never
//! commits, even when the change ends with the very same settings.
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{mpsc, Arc, Condvar, Mutex};

/// Holds the gateway's answers until opened.
#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<bool>, Condvar)>);
impl Gate {
    fn open(&self) { *self.0 .0.lock().unwrap() = true; self.0 .1.notify_all() }
    fn wait(&self) { let mut o = self.0 .0.lock().unwrap(); while !*o { o = self.0 .1.wait(o).unwrap() } }
}

/// A gateway that tells `seen` about each call and answers /v1/models only
/// once `gate` is open, one thread per call.
fn held_gateway(gate: Gate, seen: mpsc::Sender<()>) -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let (gate, seen) = (gate.clone(), seen.clone());
            std::thread::spawn(move || {
                let mut s = s;
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut len = 0usize;
                let mut first = String::new();
                r.read_line(&mut first).unwrap();
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") { len = v.trim().parse().unwrap() }
                    if h.trim().is_empty() { break }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let _ = seen.send(());
                gate.wait();
                let out = json!({ "data": [{ "id": "joy-ai" }] }).to_string();
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len());
            });
        }
    });
    addr
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[test]
fn stale_probe_never_switches_after_a_change_that_changed_back() {
    std::env::set_var("PINEOS_HAL", "sim");
    let dir = std::env::temp_dir().join(format!("pine-mobile-race-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rt = pine_mobile::start(None, Some(dir.clone()));
    let act = |a: serde_json::Value| rt.ui_action(&a.to_string());

    let (pc_gate, cloud_gate) = (Gate::default(), Gate::default());
    cloud_gate.open();
    let (pc_seen, pc_calls) = mpsc::channel();
    let pc = held_gateway(pc_gate.clone(), pc_seen);
    let cloud = held_gateway(cloud_gate, mpsc::channel().0);
    // Pairing with the PC needs its answer; pair, then close the gate again.
    pc_gate.open();
    act(json!({ "type": "ask", "text": format!("joy://pair?w=pc&k=jc_test&h={}", enc(&format!("http://{pc}/v1"))) }));
    act(json!({ "type": "ask", "text": format!("joy://pair?w=cloud&k=jc_test&h={}", enc(&format!("http://{cloud}/v1"))) }));
    *pc_gate.0 .0.lock().unwrap() = false;
    while pc_calls.try_recv().is_ok() {}
    let original = pine_mobile::joy::JoyConfig::load();
    assert_eq!(original.url, format!("http://{cloud}/v1"));
    assert_eq!(original.places.len(), 2);

    // Follow starts probing the (slow) PC, which would win: it is preferred.
    let follow = std::thread::spawn(|| pine_mobile::runtime().unwrap().joy_follow());
    // Wait until the PC probe has really started (and is held), so follow
    // already read the original settings.
    pc_calls.recv_timeout(std::time::Duration::from_secs(10)).expect("follow probed the PC");
    // Meanwhile the settings change and change back.
    {
        let _g = pine_mobile::joy_lock();
        pine_mobile::joy::JoyConfig::default().save().unwrap();
    }
    {
        let _g = pine_mobile::joy_lock();
        original.save().unwrap();
    }
    // Only now does the PC answer.
    pc_gate.open();
    follow.join().unwrap();
    assert_eq!(pine_mobile::joy::JoyConfig::load().url, format!("http://{cloud}/v1"), "the stale probe didn't switch Joy");

    // Control: with nothing in between, the same follow does move to the PC.
    pine_mobile::runtime().unwrap().joy_follow();
    assert_eq!(pine_mobile::joy::JoyConfig::load().url, format!("http://{pc}/v1"));
    let _ = std::fs::remove_dir_all(&dir);
}
