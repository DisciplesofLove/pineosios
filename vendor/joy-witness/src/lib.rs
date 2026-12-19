//! Witnesses for Joy receipts.
//!
//! A receipt has two witnesses: the signer's own signature (first) and a
//! free Bitcoin timestamp through OpenTimestamps (second), so it can't be
//! made up or backdated later, for example in a dispute. Nothing here reads
//! the network or the clock, so the Rust app, the Electron app (through the
//! Love & Vice WebAssembly module) and the marketplace share this code.

pub mod evidence;
pub mod merkle;
pub mod ots;
pub mod receipt;

pub use ots::{Http, Notary, Proof};
