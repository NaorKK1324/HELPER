//! Provider layer for BUA Dive.
//!
//! Organized by provider class:
//!   byos/       BYOS — subscription-CLI providers (ACP, Codex app-server, Claude stream, CLI runs)
//!   byok/       BYOK — API-key providers (OpenAI/Anthropic/Gemini-compatible, Freebuff, Trace Engine)
//!   decision/   decision models (TypeSafe Jev today; more decision models can be added here)
//!   local/      offline llama-server packs (Dive-Reflex-0.6B, OneJev-0.8B / Dive-Vision v2.5)
//!   parsing/    model output / streamed records / RIL -> typed steps and decisions
//!   discovery/  find CLIs, version checks, live probes, readiness cache
//!
//! The flat module names below (`buadive_providers::jev`, `::discovery`, `::onejev`, ...) are the
//! stable public API for other crates; keep the aliases when moving files between categories.

pub mod byok;
pub mod byos;
pub mod decision;
pub mod discovery;
pub mod engine;
pub mod local;
pub mod parsing;
pub mod types;
mod usage;

pub use byos::{acp, claude_stream, cli_runners, codex_app};
pub use byok::trace_engine;
pub use decision::jev;
pub use discovery::{cli_version, readiness};
pub use local::{local_reflex, onejev};
pub use parsing::{plan, ril, stream_parser};

pub use cli_runners::test_byok_connection;
pub use cli_version::{CliVersion, OutdatedCli, check_version};
pub use plan::{AgentDecision, PlannedStep, extract_decision};
pub use discovery::{clean_provider_env, discover_provider, probe_all_providers, resolve_executable};
pub use engine::ProviderEngine;
pub use local_reflex::{
    discover_local_reflex, reflex_pack_dir, LocalReflexClient, LocalReflexReply, LocalReflexStatus,
};
pub use onejev::{
    discover_dive_vision, discover_onejev, onejev_pack_dir, parse_backend_log, shared_onejev,
    vision_max_tokens_for, ServerBackend,
    vision_pack_dir, LiveVisualEyeSummary, OneJevClient, OneJevStatus, VisualCheckResult,
    DIVE_VISION_DISPLAY_NAME, DIVE_VISION_VERSION,
};
pub use readiness::{ReadinessCache, ReadinessKey};
pub use ril::{
    parse_reflex_ril, scale_normalized_vision_decision, EscalateKind, ReflexDecision,
    RilStreamParser,
};
pub use stream_parser::{
    is_allowed_tool, is_consequential_label, is_consequential_step, is_message_field,
    is_navigation_tool, is_reversible_early_stream_tool,
    validate_tool_schema, StreamParseEvent, StreamedAction, StreamingActionParser,
};
pub use types::{
    ChatImage, ContextFill, ModelInfo, ProviderCapabilities, ProviderStatus, TurnDelta, TurnRequest, TurnResponse,
};
