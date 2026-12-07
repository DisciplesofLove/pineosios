use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

/// A request on the system bus. `service` routes it ("phone", "wifi", "agent", ...).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Request {
    pub service: String,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Response {
    Ok { result: Value },
    Error { message: String },
}

impl Response {
    pub fn ok(v: impl Serialize) -> Self {
        Response::Ok { result: serde_json::to_value(v).unwrap_or(Value::Null) }
    }
    pub fn err(m: impl Into<String>) -> Self {
        Response::Error { message: m.into() }
    }
}

/// Minimal synchronous bus client.
pub struct Client {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Client {
    pub fn connect(path: &Path) -> std::io::Result<Self> {
        let s = UnixStream::connect(path)?;
        Ok(Client { reader: BufReader::new(s.try_clone()?), writer: s })
    }

    pub fn call(&mut self, service: &str, method: &str, params: Value) -> std::io::Result<Response> {
        let req = Request { service: service.into(), method: method.into(), params };
        let mut line = serde_json::to_string(&req)?;
        line.push('\n');
        self.writer.write_all(line.as_bytes())?;
        let mut buf = String::new();
        self.reader.read_line(&mut buf)?;
        serde_json::from_str(&buf).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn response_wire_format() {
        let s = serde_json::to_string(&Response::ok(3)).unwrap();
        assert_eq!(s, r#"{"status":"ok","result":3}"#);
        let r: Request = serde_json::from_str(r#"{"service":"wifi","method":"scan"}"#).unwrap();
        assert_eq!(r.params, Value::Null);
    }
}
