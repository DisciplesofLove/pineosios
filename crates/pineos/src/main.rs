//! `pineos` – the PineOS userspace in one binary.
//!
//!   pineos daemon          system services + agent on the bus socket
//!   pineos shell           text shell talking to the daemon (stand-in for the GUI)
//!   pineos ctl SVC METHOD [JSON]   raw bus call
//!   pineos demo            daemon + scripted session in one process (smoke test)

mod system;

use pine_core::bus::{Client, Request, Response};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::sync::{Arc, Mutex};
use system::System;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("daemon") => daemon(),
        Some("shell") => shell(),
        Some("ctl") if args.len() >= 3 => ctl(&args[1], &args[2], args.get(3)),
        Some("demo") => demo(),
        _ => {
            eprintln!("usage: pineos daemon | shell | ctl SVC METHOD [JSON] | demo");
            std::process::exit(2);
        }
    };
    if let Err(e) = r {
        eprintln!("pineos: {e}");
        std::process::exit(1);
    }
}

type Res = Result<(), Box<dyn std::error::Error>>;

fn serve(sys: Arc<Mutex<System>>) -> Result<std::thread::JoinHandle<()>, std::io::Error> {
    let dir = pine_core::runtime_dir();
    std::fs::create_dir_all(&dir)?;
    let path = pine_core::bus_socket();
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    {
        let s = sys.lock().unwrap();
        eprintln!("pineos: bus at {} (hardware: {}, ai: {})", path.display(), s.hal.backend, s.agent_backend());
    }
    Ok(std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let sys = sys.clone();
            std::thread::spawn(move || {
                let mut w = match conn.try_clone() { Ok(w) => w, Err(_) => return };
                for line in BufReader::new(conn).lines().map_while(Result::ok) {
                    let resp = match serde_json::from_str::<Request>(&line) {
                        Ok(req) => sys.lock().unwrap().handle(&req),
                        Err(e) => Response::err(format!("bad request: {e}")),
                    };
                    let mut out = serde_json::to_string(&resp).unwrap();
                    out.push('\n');
                    if w.write_all(out.as_bytes()).is_err() { break }
                }
            });
        }
    }))
}

fn daemon() -> Res {
    let sys = Arc::new(Mutex::new(System::new()));
    start_link(&sys);
    {
        let sys = sys.clone();
        system::start_call_watch(move |service, method, params| {
            let req = Request { service: service.into(), method: method.into(), params };
            match sys.lock().unwrap().handle(&req) { Response::Ok { result } => Ok(result), Response::Error { message } => Err(message) }
        });
    }
    {
        let sys = sys.clone();
        system::start_routine_watch(move |service, method, params| {
            let req = Request { service: service.into(), method: method.into(), params };
            match sys.lock().unwrap().handle(&req) { Response::Ok { result } => Ok(result), Response::Error { message } => Err(message) }
        });
    }
    serve(sys)?.join().ok();
    Ok(())
}

/// The phone link to JoyCreate (when JOY_GATEWAY_URL is set): jobs from the
/// PC run on this bus, and the phone's data goes to the PC.
#[cfg(feature = "remote")]
fn start_link(sys: &Arc<Mutex<System>>) {
    let hardware = sys.lock().unwrap().hal.backend.to_string();
    let Some(link) = pine_agent::link::Link::from_env(&hardware) else { return };
    eprintln!("pineos: phone link to {} as \"{}\"", link.url, link.device);
    let sys = sys.clone();
    link.start(Arc::new(move |service: &str, method: &str, params: Value| {
        let req = Request { service: service.into(), method: method.into(), params };
        match sys.lock().unwrap().handle(&req) {
            Response::Ok { result } => Ok(result),
            Response::Error { message } => Err(message),
        }
    }));
}

#[cfg(not(feature = "remote"))]
fn start_link(_: &Arc<Mutex<System>>) {}

fn connect() -> Result<Client, Box<dyn std::error::Error>> {
    Client::connect(&pine_core::bus_socket())
        .map_err(|e| format!("can't reach daemon at {}: {e}", pine_core::bus_socket().display()).into())
}

fn ctl(svc: &str, method: &str, params: Option<&String>) -> Res {
    let p: Value = match params { Some(s) => serde_json::from_str(s)?, None => Value::Null };
    let r = connect()?.call(svc, method, p)?;
    println!("{}", serde_json::to_string_pretty(&r)?);
    Ok(())
}

/// Send one line to the agent and print the answer. Returns true if the
/// agent is waiting for a yes/no.
fn agent_turn(c: &mut Client, method: &str, params: Value) -> Result<bool, Box<dyn std::error::Error>> {
    match c.call("agent", method, params)? {
        Response::Error { message } => { println!("! {message}"); Ok(false) }
        Response::Ok { result } => match result["kind"].as_str() {
            Some("needs_confirmation") => { println!("agent> {} [y/n]", result["prompt"].as_str().unwrap_or("")); Ok(true) }
            _ => { println!("agent> {}", result["text"].as_str().unwrap_or("")); Ok(false) }
        },
    }
}

fn shell() -> Res {
    let mut c = connect()?;
    if let Response::Ok { result } = c.call("power", "battery", Value::Null)? {
        println!("PineOS shell. Battery {}%. Talk to the agent; Ctrl-D quits.", result["percent"]);
    }
    let mut waiting = false;
    let stdin = std::io::stdin();
    loop {
        print!("{}", if waiting { "y/n> " } else { "you> " });
        std::io::stdout().flush()?;
        let mut line = String::new();
        if stdin.lock().read_line(&mut line)? == 0 { break }
        let line = line.trim();
        if line.is_empty() { continue }
        waiting = if waiting {
            agent_turn(&mut c, "confirm", json!({ "approve": line.starts_with('y') }))?
        } else {
            agent_turn(&mut c, "ask", json!({ "text": line }))?
        };
    }
    Ok(())
}

fn demo() -> Res {
    if std::env::var_os("PINEOS_RUNTIME").is_none() {
        std::env::set_var("PINEOS_RUNTIME", std::env::temp_dir().join("pineos-demo"));
    }
    // The demo's notes and contacts are throwaway.
    if std::env::var_os("PINEOS_DATA").is_none() {
        let d = std::env::temp_dir().join("pineos-demo-data");
        let _ = std::fs::remove_dir_all(&d);
        std::env::set_var("PINEOS_DATA", d);
    }
    serve(Arc::new(Mutex::new(System::new())))?;
    let mut c = connect()?;
    let script: &[(&str, Value)] = &[
        ("ask", json!({ "text": "how's my battery?" })),
        ("ask", json!({ "text": "scan wifi" })),
        ("ask", json!({ "text": "connect to HomeNet" })),
        ("ask", json!({ "text": "text +15551234 running 10 min late" })),
        ("confirm", json!({ "approve": true })),
        ("ask", json!({ "text": "call +15550199" })),
        ("confirm", json!({ "approve": false })),
        ("ask", json!({ "text": "remind me to charge the phone" })),
        ("ask", json!({ "text": "any notifications?" })),
        // Built-in apps.
        ("ask", json!({ "text": "what's 15% of 80?" })),
        ("ask", json!({ "text": "add a note pick up the PinePhone case" })),
        ("ask", json!({ "text": "set a timer for 10 minutes for tea" })),
        ("ask", json!({ "text": "add contact Mom +15550100" })),
        ("ask", json!({ "text": "call mom" })),
        ("confirm", json!({ "approve": false })),
        ("ask", json!({ "text": "add dentist tomorrow at 3pm to my calendar" })),
        ("ask", json!({ "text": "what's on my calendar tomorrow" })),
    ];
    for (method, params) in script {
        match *method {
            "ask" => println!("you> {}", params["text"].as_str().unwrap()),
            _ => println!("y/n> {}", if params["approve"] == true { "y" } else { "n" }),
        }
        agent_turn(&mut c, method, params.clone())?;
    }
    println!("demo: ok");
    Ok(())
}
