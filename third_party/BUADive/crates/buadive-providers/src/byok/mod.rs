//! BYOK (Bring Your Own Key) providers — API-key HTTP clients and helpers.
//!
//! Add a new API-key provider here (client + discovery + probes).

pub mod client;
pub(crate) mod freebuff;
pub mod trace_engine;
