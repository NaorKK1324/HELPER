//! BYOS (Bring Your Own Subscription) providers — one client per vendor CLI transport.
//!
//! Add a new subscription CLI provider as a new file here and register it in `discovery`
//! and `ProviderEngine`.

pub mod acp;
pub mod claude_stream;
pub mod cli_runners;
pub mod codex_app;
