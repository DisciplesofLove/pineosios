//! Real-hardware backends. Written against the PinePhone's documented
//! interfaces but NOT yet verified on a device.
use crate::*;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

/// Quectel EG25-G over its AT serial port. With eg25-manager running the
/// port is `/dev/EG25.AT`; on raw kernels it is usually `/dev/ttyUSB2`.
pub struct AtModem { port: fs::File, state: CallState }

impl AtModem {
    pub fn open_default() -> Option<Self> {
        for p in ["/dev/EG25.AT", "/dev/ttyUSB2"] {
            if let Ok(f) = fs::OpenOptions::new().read(true).write(true).open(p) {
                let mut m = AtModem { port: f, state: CallState::Idle };
                // Text-mode SMS. Ignore failure here; commands will report it.
                let _ = m.at("AT+CMGF=1");
                return Some(m);
            }
        }
        None
    }

    fn at(&mut self, cmd: &str) -> Result<Vec<String>> {
        self.raw(&format!("{cmd}\r"))
    }

    fn raw(&mut self, data: &str) -> Result<Vec<String>> {
        self.port.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
        let mut r = BufReader::new(self.port.try_clone().map_err(|e| e.to_string())?);
        let mut lines = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            let mut l = String::new();
            if r.read_line(&mut l).map_err(|e| e.to_string())? == 0 { break }
            let l = l.trim().to_string();
            if l == "OK" { return Ok(lines) }
            if l.starts_with("ERROR") || l.starts_with("+CMS ERROR") || l.starts_with("+CME ERROR") {
                return Err(l);
            }
            if !l.is_empty() { lines.push(l) }
        }
        Err("modem timeout".into())
    }
}

impl Modem for AtModem {
    fn dial(&mut self, number: &str) -> Result<()> {
        self.at(&format!("ATD{number};"))?;
        self.state = CallState::Dialing;
        Ok(())
    }
    fn hang_up(&mut self) -> Result<()> { self.at("ATH")?; self.state = CallState::Idle; Ok(()) }
    fn call_state(&self) -> CallState { self.state }
    fn calls(&mut self) -> Result<Vec<ActiveCall>> {
        let calls = parse_clcc(&self.at("AT+CLCC")?);
        self.state = if calls.is_empty() { CallState::Idle } else if calls.iter().any(|c| c.state == "active" || c.state == "held") { CallState::Active } else if calls.iter().any(|c| c.incoming) { CallState::Ringing } else { CallState::Dialing };
        Ok(calls)
    }
    fn answer(&mut self) -> Result<()> { self.at("ATA")?; self.state = CallState::Active; Ok(()) }
    fn location(&mut self) -> Result<Location> {
        // The EG25-G's own GNSS: switch it on once, then ask for a fix.
        if !self.at("AT+QGPS?").map(|l| l.iter().any(|x| x.replace(' ', "").starts_with("+QGPS:1"))).unwrap_or(false) {
            let _ = self.at("AT+QGPS=1");
        }
        match self.at("AT+QGPSLOC=2") {
            Ok(lines) => parse_qgpsloc(&lines).ok_or_else(|| "The GPS answered in a way PineOS can't read yet.".to_string()),
            Err(e) if e.contains("516") => Err("No GPS fix yet. It can take a few minutes outdoors the first time.".into()),
            Err(e) => Err(format!("The GPS isn't working: {e}")),
        }
    }
    fn send_sms(&mut self, to: &str, body: &str) -> Result<()> {
        self.port.write_all(format!("AT+CMGS=\"{to}\"\r").as_bytes()).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(300)); // wait for '>' prompt
        self.raw(&format!("{body}\x1a")).map(|_| ())
    }
    fn inbox(&mut self) -> Result<Vec<Sms>> {
        let lines = self.at("AT+CMGL=\"ALL\"")?;
        Ok(parse_cmgl(&lines))
    }
    fn sim_info(&mut self) -> Result<SimInfo> {
        use crate::cellular::*;
        let state = self.at("AT+CPIN?").map(|l| parse_cpin(&l)).unwrap_or(None)
            .unwrap_or_else(|| "NOT INSERTED".into());
        if state != "READY" {
            // The ICCID can often still be read from a locked SIM.
            let iccid = self.at("AT+QCCID").ok().and_then(|l| parse_iccid(&l));
            return Ok(SimInfo { present: iccid.is_some(), iccid, imsi: None, state });
        }
        let iccid = self.at("AT+QCCID").ok().and_then(|l| parse_iccid(&l));
        let imsi = self.at("AT+CIMI").ok().and_then(|l| parse_imsi(&l));
        Ok(SimInfo { present: true, iccid, imsi, state })
    }
    fn network_info(&mut self) -> Result<NetworkInfo> {
        use crate::cellular::*;
        let (operator, tech) = parse_cops(&self.at("AT+COPS?")?);
        let signal = self.at("AT+CSQ").ok().and_then(|l| parse_csq(&l));
        let (registered, roaming) = self.at("AT+CEREG?").map(|l| parse_creg(&l)).unwrap_or_default();
        let volte = self.at("AT+QCFG=\"ims\"").ok().and_then(|l| parse_ims(&l));
        Ok(NetworkInfo { operator, registered, roaming, signal, tech, volte })
    }
    fn apply_profile(&mut self, p: &CarrierProfile) -> Result<ProfileReport> {
        let mut report = ProfileReport::default();
        for cmd in crate::cellular::eg25_profile_commands(p) {
            self.at(&cmd).map_err(|e| format!("{cmd}: {e}"))?;
            report.restart_needed |= cmd.contains("QMBNCFG") || cmd.contains("\"ims\"");
            report.steps.push(cmd);
        }
        // ModemManager/NetworkManager bring mobile data up; give them the APN too.
        if NmWifi::available() {
            let name = p.name.as_str();
            let r = NmWifi::nmcli(&["connection", "modify", name, "gsm.apn", &p.apn])
                .or_else(|_| NmWifi::nmcli(&["connection", "add", "type", "gsm", "ifname", "*", "con-name", name, "apn", &p.apn]));
            report.steps.push(match r { Ok(_) => format!("nmcli: mobile data connection '{name}' uses APN {}", p.apn), Err(e) => format!("nmcli: {e}") });
        }
        Ok(report)
    }
}

/// Parse `+CMGL: idx,"stat","from",,"date"` header lines followed by bodies.
pub fn parse_cmgl(lines: &[String]) -> Vec<Sms> {
    let mut out = Vec::new();
    let mut it = lines.iter().peekable();
    while let Some(l) = it.next() {
        if let Some(rest) = l.strip_prefix("+CMGL:") {
            let from = rest.split(',').nth(2).unwrap_or("").trim_matches('"').to_string();
            let body = it.next().cloned().unwrap_or_default();
            out.push(Sms { from, body });
        }
    }
    out
}

/// `+CLCC: <id>,<dir>,<stat>,<mode>,<mpty>[,"<number>",<type>]` lines.
pub fn parse_clcc(lines: &[String]) -> Vec<ActiveCall> {
    lines.iter().filter_map(|l| {
        let rest = l.strip_prefix("+CLCC:")?;
        let f: Vec<&str> = rest.split(',').map(str::trim).collect();
        // Voice calls only (mode 0); data "calls" show here too.
        if f.get(3).copied().unwrap_or("0") != "0" { return None }
        let state = match f.get(2)? { &"0" => "active", &"1" => "held", &"2" => "dialing", &"3" => "alerting", &"4" => "incoming", &"5" => "waiting", _ => "unknown" };
        Some(ActiveCall { index: f.first()?.parse().ok()?, incoming: f.get(1) == Some(&"1"), state: state.into(), number: f.get(5).map(|n| n.trim_matches('"').to_string()).unwrap_or_default() })
    }).collect()
}

/// `+QGPSLOC: <UTC>,<lat>,<lon>,<hdop>,<altitude>,<fix>,<cog>,<spkm>,<spkn>,<date>,<nsat>` (mode 2: decimal degrees).
pub fn parse_qgpsloc(lines: &[String]) -> Option<Location> {
    let rest = lines.iter().find_map(|l| l.strip_prefix("+QGPSLOC:"))?;
    let f: Vec<&str> = rest.split(',').map(str::trim).collect();
    let num = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok());
    Some(Location { lat: num(1)?, lon: num(2)?, accuracy: num(3).map(|h| h * 5.0), altitude: num(4), speed_kmh: num(7), source: "gps".into() })
}

pub struct SysfsPower { dir: PathBuf }

impl SysfsPower {
    pub fn detect() -> Option<Self> {
        let root = fs::read_dir("/sys/class/power_supply").ok()?;
        for e in root.flatten() {
            let t = fs::read_to_string(e.path().join("type")).unwrap_or_default();
            if t.trim() == "Battery" { return Some(SysfsPower { dir: e.path() }) }
        }
        None
    }
}

impl Power for SysfsPower {
    fn battery(&self) -> Result<Battery> {
        let read = |f: &str| fs::read_to_string(self.dir.join(f)).map(|s| s.trim().to_string());
        let percent = read("capacity").map_err(|e| e.to_string())?.parse().map_err(|_| "bad capacity")?;
        let charging = read("status").map(|s| s == "Charging").unwrap_or(false);
        Ok(Battery { percent, charging })
    }
}

/// Wi-Fi through NetworkManager's `nmcli` (D-Bus client to come later).
#[derive(Default)]
pub struct NmWifi;

impl NmWifi {
    pub fn available() -> bool {
        Command::new("nmcli").arg("-v").output().map(|o| o.status.success()).unwrap_or(false)
    }
    fn nmcli(args: &[&str]) -> Result<String> {
        let o = Command::new("nmcli").args(args).output().map_err(|e| e.to_string())?;
        if o.status.success() { Ok(String::from_utf8_lossy(&o.stdout).into()) }
        else { Err(String::from_utf8_lossy(&o.stderr).trim().into()) }
    }
}

impl Wifi for NmWifi {
    fn scan(&mut self) -> Result<Vec<WifiNetwork>> {
        let out = Self::nmcli(&["-t", "-f", "SSID,SIGNAL,SECURITY", "dev", "wifi", "list"])?;
        Ok(out.lines().filter_map(|l| {
            let mut p = l.split(':');
            let ssid = p.next()?.to_string();
            if ssid.is_empty() { return None }
            let signal = p.next()?.parse().ok()?;
            let secure = !p.next().unwrap_or("").is_empty();
            Some(WifiNetwork { ssid, signal, secure })
        }).collect())
    }
    fn connect(&mut self, ssid: &str, psk: Option<&str>) -> Result<()> {
        let mut args = vec!["dev", "wifi", "connect", ssid];
        if let Some(p) = psk { args.extend(["password", p]) }
        Self::nmcli(&args).map(|_| ())
    }
    fn current(&self) -> Option<String> {
        let out = Self::nmcli(&["-t", "-f", "ACTIVE,SSID", "dev", "wifi"]).ok()?;
        out.lines().find_map(|l| l.strip_prefix("yes:").map(String::from))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn clcc_and_gps() {
        let l: Vec<String> = ["+CLCC: 1,1,4,0,0,\"+15550100\",145", "+CLCC: 2,0,0,0,0,\"5551234\",129", "+CLCC: 3,0,0,1,0"].iter().map(|s| s.to_string()).collect();
        let c = super::parse_clcc(&l);
        assert_eq!(c.len(), 2);
        assert!(c[0].incoming && c[0].state == "incoming" && c[0].number == "+15550100");
        assert!(!c[1].incoming && c[1].state == "active");
        let g = super::parse_qgpsloc(&["+QGPSLOC: 081209.0,45.52345,-122.67621,1.2,62.5,3,0.0,4.3,2.3,301126,07".to_string()]).unwrap();
        assert_eq!((g.lat, g.lon), (45.52345, -122.67621));
        assert_eq!(g.speed_kmh, Some(4.3));
    }

    #[test]
    fn cmgl() {
        let l: Vec<String> = [
            "+CMGL: 1,\"REC READ\",\"+15551234\",,\"24/11/01,10:00:00+00\"", "hello there",
        ].iter().map(|s| s.to_string()).collect();
        let v = super::parse_cmgl(&l);
        assert_eq!(v[0].from, "+15551234");
        assert_eq!(v[0].body, "hello there");
    }
}
