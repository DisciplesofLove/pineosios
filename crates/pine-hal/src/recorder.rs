//! Call recording on the phone. Two tracks are kept, so the PC can tell who
//! said what: `you` (the microphone) and `them` (what the earpiece plays,
//! the sound server's monitor of the call audio). The PC transcribes them.
//!
//! * PinePhone (Linux): `parecord`, else `pw-record`, else `arecord`.
//! * Android/iOS app: the app records (`recorder.start` / `recorder.stop`).
//! * Simulated hardware: writes a short silent WAV for each track.
//!
//! Where recording calls needs everyone's consent, the owner must tell the
//! other side; PineOS says "This call is being recorded" on screen.
use crate::Result;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub struct Recorder {
    pub id: String,
    tracks: Vec<(String, PathBuf, Option<Child>)>,
    host: bool,
}

impl Recorder {
    /// Starts recording call `id` into `dir`.
    pub fn start(dir: &Path, id: &str, backend: &str) -> Result<Recorder> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let path = |t: &str| dir.join(format!("{id}-{t}.wav"));
        if let Some(p) = crate::host::installed() {
            p.call("recorder.start", serde_json::json!({ "id": id, "you": path("you"), "them": path("them") }))?;
            return Ok(Recorder { id: id.into(), tracks: vec![("you".into(), path("you"), None), ("them".into(), path("them"), None)], host: true });
        }
        if backend == "sim" {
            for t in ["you", "them"] { std::fs::write(path(t), silent_wav(1)).map_err(|e| e.to_string())?; }
            return Ok(Recorder { id: id.into(), tracks: vec![("you".into(), path("you"), None), ("them".into(), path("them"), None)], host: false });
        }
        let you = spawn(&path("you"), None).ok_or("This phone has no way to record sound (install pulseaudio-utils or pipewire).")?;
        // The call's far side: the monitor of the default output.
        let them = spawn(&path("them"), Some("@DEFAULT_MONITOR@"));
        let mut tracks = vec![("you".into(), path("you"), Some(you))];
        if let Some(c) = them { tracks.push(("them".into(), path("them"), Some(c))) }
        Ok(Recorder { id: id.into(), tracks, host: false })
    }

    /// Stops and returns the finished tracks (label, file).
    pub fn stop(mut self) -> Vec<(String, PathBuf)> {
        if self.host {
            if let Some(p) = crate::host::installed() { let _ = p.call("recorder.stop", serde_json::json!({ "id": self.id })); }
        }
        for (_, _, child) in self.tracks.iter_mut() {
            if let Some(c) = child {
                // SIGINT lets the recorder finish the WAV header.
                let _ = Command::new("kill").arg("-INT").arg(c.id().to_string()).status();
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
                while std::time::Instant::now() < deadline {
                    if let Ok(Some(_)) = c.try_wait() { break }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                let _ = c.kill();
                let _ = c.wait();
            }
        }
        self.tracks.into_iter().map(|(t, p, _)| (t, p)).filter(|(_, p)| p.metadata().map(|m| m.len() > 44).unwrap_or(false)).collect()
    }
}

fn spawn(out: &Path, monitor: Option<&str>) -> Option<Child> {
    let quiet = |c: &mut Command| { c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()); };
    let mut pa = Command::new("parecord");
    pa.args(["--file-format=wav", "--rate=8000", "--channels=1"]);
    if let Some(m) = monitor { pa.arg(format!("--device={m}")); }
    pa.arg(out);
    quiet(&mut pa);
    if let Ok(c) = pa.spawn() { return Some(c) }
    let mut pw = Command::new("pw-record");
    pw.args(["--rate", "8000", "--channels", "1"]);
    if monitor.is_some() { pw.args(["--target", "@DEFAULT_MONITOR@"]); }
    pw.arg(out);
    quiet(&mut pw);
    if let Ok(c) = pw.spawn() { return Some(c) }
    if monitor.is_some() { return None }
    let mut ar = Command::new("arecord");
    ar.args(["-q", "-f", "S16_LE", "-r", "8000", "-c", "1"]).arg(out);
    quiet(&mut ar);
    ar.spawn().ok()
}

/// Calls are recorded at 8 kHz, mono (phone-call quality, an hour is ~58 MB a side).
pub const RATE: u32 = 8000;

/// A mono WAV of silence at [`RATE`], `secs` long.
pub fn silent_wav(secs: u32) -> Vec<u8> {
    let data = RATE * 2 * secs;
    let mut v = Vec::with_capacity(44 + data as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&RATE.to_le_bytes());
    v.extend_from_slice(&(RATE * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data.to_le_bytes());
    v.resize(44 + data as usize, 0);
    v
}

#[cfg(test)]
mod tests {
    #[test]
    fn sim_records_two_tracks() {
        let d = std::env::temp_dir().join(format!("pine-rec-{}", std::process::id()));
        let r = super::Recorder::start(&d, "c1", "sim").unwrap();
        let t = r.stop();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].0, "you");
        let _ = std::fs::remove_dir_all(d);
    }
}
