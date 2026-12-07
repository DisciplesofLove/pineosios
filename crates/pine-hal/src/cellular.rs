//! Cellular service: the SIM card, the mobile network, and the carrier
//! profile (data APN and VoLTE) that a carrier such as Joy Wireless needs.
//!
//! The [`Modem`](crate::Modem) trait has default methods for these, so a
//! backend that can't do them reports a plain sentence instead of failing to
//! build. AT command helpers here are for the PinePhone's Quectel EG25-G.
use serde::{Deserialize, Serialize};

/// What's in the SIM slot.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SimInfo {
    /// A SIM is inserted and unlocked.
    pub present: bool,
    /// The SIM's serial number (ICCID), digits only. This is what a carrier
    /// activates.
    pub iccid: Option<String>,
    /// Subscriber identity; its first 5-6 digits name the home network.
    pub imsi: Option<String>,
    /// `READY`, `SIM PIN`, `NOT INSERTED`, ... as the modem reports it.
    pub state: String,
}

/// The mobile network the modem sees right now.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct NetworkInfo {
    pub operator: Option<String>,
    pub registered: bool,
    pub roaming: bool,
    /// 0-100, `None` when unknown.
    pub signal: Option<u8>,
    /// "LTE", "WCDMA", "GSM", ...
    pub tech: Option<String>,
    /// VoLTE (IMS) is registered, so calls work on LTE.
    pub volte: Option<bool>,
}

/// Settings a carrier needs on the phone.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CarrierProfile {
    /// Shown in the status bar and as the NetworkManager connection name.
    pub name: String,
    /// Mobile data access point name.
    pub apn: String,
    /// `IPV4V6`, `IP` or `IPV6`.
    pub ip_type: String,
    /// Turn on IMS so voice calls go over LTE (needed in the US: 3G is gone).
    pub volte: bool,
    /// EG25-G modem configuration (MBN) to select, such as `Commercial-TMO`.
    /// `None` lets the modem pick from the SIM (`AutoSel`).
    pub mbn: Option<String>,
}

/// What applying a profile did.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ProfileReport {
    pub steps: Vec<String>,
    /// The modem must restart before the change takes effect.
    pub restart_needed: bool,
}

/// Digits of an ICCID as modems print them: strips spaces and the `F`
/// padding some SIMs add. Checks the length (19-20 digits) and, for 19 or
/// 20 digit numbers, the Luhn check digit (ITU-T E.118).
pub fn normalize_iccid(raw: &str) -> crate::Result<String> {
    let s: String = raw.trim().trim_end_matches(['F', 'f']).chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("'{raw}' isn't a SIM number (it should be 19 or 20 digits)"));
    }
    if !(19..=20).contains(&s.len()) {
        return Err(format!("a SIM number has 19 or 20 digits, this one has {}", s.len()));
    }
    if !s.starts_with("89") {
        return Err("a SIM number starts with 89".into());
    }
    if !luhn_ok(&s) {
        return Err("that SIM number has a typo (its check digit doesn't match)".into());
    }
    Ok(s)
}

pub fn luhn_ok(digits: &str) -> bool {
    let mut sum = 0u32;
    for (i, b) in digits.bytes().rev().enumerate() {
        let mut d = (b - b'0') as u32;
        if i % 2 == 1 { d *= 2; if d > 9 { d -= 9 } }
        sum += d;
    }
    sum % 10 == 0
}

/// The ICCID in an `AT+QCCID` (Quectel), `AT+CCID` or `AT+ICCID` answer.
pub fn parse_iccid(lines: &[String]) -> Option<String> {
    lines.iter().find_map(|l| {
        let v = l.strip_prefix("+QCCID:").or_else(|| l.strip_prefix("+CCID:")).or_else(|| l.strip_prefix("+ICCID:"))
            .unwrap_or(l).trim().trim_matches('"');
        normalize_iccid(v).ok()
    })
}

/// `AT+CIMI` answers with the bare IMSI.
pub fn parse_imsi(lines: &[String]) -> Option<String> {
    lines.iter().map(|l| l.trim()).find(|l| (14..=15).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_digit())).map(String::from)
}

/// `+CPIN: READY`
pub fn parse_cpin(lines: &[String]) -> Option<String> {
    lines.iter().find_map(|l| l.strip_prefix("+CPIN:").map(|s| s.trim().to_string()))
}

/// `+COPS: 0,0,"T-Mobile",7` → (operator, tech)
pub fn parse_cops(lines: &[String]) -> (Option<String>, Option<String>) {
    let Some(rest) = lines.iter().find_map(|l| l.strip_prefix("+COPS:")) else { return (None, None) };
    let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
    let op = parts.get(2).map(|s| s.trim_matches('"').to_string()).filter(|s| !s.is_empty());
    let tech = parts.get(3).and_then(|t| t.parse::<u8>().ok()).map(|t| match t {
        0 | 1 | 3 => "GSM",
        2 | 4 | 5 | 6 => "WCDMA",
        7 => "LTE",
        _ => "unknown",
    }.to_string());
    (op, tech)
}

/// `+CSQ: 20,99` → percent (RSSI 0-31; 99 = unknown).
pub fn parse_csq(lines: &[String]) -> Option<u8> {
    let rest = lines.iter().find_map(|l| l.strip_prefix("+CSQ:"))?;
    let rssi: u32 = rest.split(',').next()?.trim().parse().ok()?;
    (rssi <= 31).then(|| (rssi * 100 / 31) as u8)
}

/// `+CEREG: 0,1` (or `+CREG:`) → (registered, roaming). 1 = home, 5 = roaming.
pub fn parse_creg(lines: &[String]) -> (bool, bool) {
    let stat = lines.iter().find_map(|l| l.strip_prefix("+CEREG:").or_else(|| l.strip_prefix("+CREG:")))
        .and_then(|r| r.split(',').nth(1)).and_then(|s| s.trim().parse::<u8>().ok());
    (matches!(stat, Some(1 | 5)), stat == Some(5))
}

/// EG25-G `AT+QCFG="ims"` → `+QCFG: "ims",<enabled>,<volte ready>`.
pub fn parse_ims(lines: &[String]) -> Option<bool> {
    let rest = lines.iter().find_map(|l| l.strip_prefix("+QCFG:"))?;
    let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
    if parts.first() != Some(&"\"ims\"") { return None }
    parts.get(2).map(|v| *v == "1")
}

/// AT commands that put a carrier profile on the EG25-G. Data context 1
/// gets the APN; VoLTE needs IMS on and the right MBN.
pub fn eg25_profile_commands(p: &CarrierProfile) -> Vec<String> {
    let mut v = vec![format!("AT+CGDCONT=1,\"{}\",\"{}\"", p.ip_type, p.apn.replace('"', ""))];
    if p.volte {
        match &p.mbn {
            Some(m) => {
                v.push("AT+QMBNCFG=\"AutoSel\",0".into());
                v.push(format!("AT+QMBNCFG=\"Select\",\"{}\"", m.replace('"', "")));
            }
            None => v.push("AT+QMBNCFG=\"AutoSel\",1".into()),
        }
        v.push("AT+QCFG=\"ims\",1".into());
    } else {
        v.push("AT+QCFG=\"ims\",0".into());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn l(v: &[&str]) -> Vec<String> { v.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn iccid() {
        assert_eq!(normalize_iccid("8901 2601 2345 6789 0128").unwrap_err(), "that SIM number has a typo (its check digit doesn't match)");
        let good = "89012601234567890121";
        assert!(luhn_ok(good));
        assert_eq!(normalize_iccid("8901260123456789012F5").ok(), None); // F in the middle is junk
        assert_eq!(normalize_iccid(&format!("{good}F")).unwrap(), good);
        assert_eq!(parse_iccid(&l(&["+QCCID: 89012601234567890121"])).as_deref(), Some(good));
        assert_eq!(parse_iccid(&l(&["+CCID: \"89012601234567890121\""])).as_deref(), Some(good));
        assert!(normalize_iccid("1234").is_err());
    }

    #[test]
    fn network_answers() {
        assert_eq!(parse_cops(&l(&["+COPS: 0,0,\"T-Mobile\",7"])), (Some("T-Mobile".into()), Some("LTE".into())));
        assert_eq!(parse_cops(&l(&["+COPS: 0"])), (None, None));
        assert_eq!(parse_csq(&l(&["+CSQ: 31,99"])), Some(100));
        assert_eq!(parse_csq(&l(&["+CSQ: 99,99"])), None);
        assert_eq!(parse_creg(&l(&["+CEREG: 0,5"])), (true, true));
        assert_eq!(parse_creg(&l(&["+CEREG: 0,2"])), (false, false));
        assert_eq!(parse_ims(&l(&["+QCFG: \"ims\",1,1"])), Some(true));
        assert_eq!(parse_cpin(&l(&["+CPIN: READY"])).as_deref(), Some("READY"));
        assert_eq!(parse_imsi(&l(&["310260123456789"])).as_deref(), Some("310260123456789"));
    }

    #[test]
    fn profile_commands() {
        let p = CarrierProfile { name: "Joy Wireless".into(), apn: "joy".into(), ip_type: "IPV4V6".into(), volte: true, mbn: Some("Commercial-TMO".into()) };
        assert_eq!(eg25_profile_commands(&p), vec![
            "AT+CGDCONT=1,\"IPV4V6\",\"joy\"",
            "AT+QMBNCFG=\"AutoSel\",0",
            "AT+QMBNCFG=\"Select\",\"Commercial-TMO\"",
            "AT+QCFG=\"ims\",1",
        ]);
    }
}
