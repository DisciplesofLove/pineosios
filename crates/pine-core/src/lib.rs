//! Shared types for PineOS: the system bus protocol and notifications.
//!
//! Every service talks JSON lines over a Unix socket (`$PINEOS_RUNTIME/bus.sock`).
//! A client writes one `Request` per line and reads one `Response` per line.

pub mod bus;
pub mod notify;

use std::path::PathBuf;

/// Directory holding sockets and runtime state. Defaults to `/run/pineos`
/// on the phone; override with `PINEOS_RUNTIME` for desktop development.
pub fn runtime_dir() -> PathBuf {
    std::env::var_os("PINEOS_RUNTIME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/run/pineos"))
}

pub fn bus_socket() -> PathBuf {
    runtime_dir().join("bus.sock")
}
