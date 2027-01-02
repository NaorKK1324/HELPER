# Architecture

How BUA Dive fits together: what happens to a request, where state lives, and why the
less obvious choices were made. Update this file in the same commit as any change to
what it describes.

BUA Dive is a pure-Rust desktop agent for Windows (macOS and Linux ports exist). It
takes a spoken or typed request, reads the screen through UI Automation, asks a model
for the next actions, checks them, performs them and looks again.

## Crates

| Crate | What it holds |
| --- | --- |
| `buadive-core` | Config, `SteeringHub` (events between voice, UI and agent), traces, memory store, per-language command phrases (`languages/`) |
| `buadive-uia` | Reading the screen: UI Automation snapshots (in a helper process on Windows), change watcher |
| `buadive-cursor` | Acting on the screen: input, screenshots, app catalog, clipboard, overlays, visual change detection |
| `buadive-providers` | Every model transport, and the local Dive-Vision client |
| `buadive-agent` | The agent loop, tools, safety checks, session memory |
| `buadive-voice` | Microphone, local speech-to-text (several engines, including TinyASR), audience filtering |
| `buadive-app` | CLI, notch, companion window, installer, MCP server |

## A request, end to end

1. Voice, the composer or `buadive run` produces a `SteerEvent`. The app keeps one
   receiver (`main.rs`) that starts runs; while a run is active, new events steer it
   (stop, correct, interrupt, resume).
2. `AgentHarness::run_with_events` (`buadive-agent/src/harness.rs`) takes a first UIA
   snapshot of the foreground window.
3. Cheap paths go first, with no cloud call: complete and unambiguous commands
   (`local.rs`), a finite-choice controller (`controller.rs`), and, when enabled, the
   local reflex model behind `reflex_guard.rs`.
4. Otherwise the planner model gets the goal, the compact UIA tree, what the last
   actions changed, and session context (below). It replies with JSON: `steps` or
   `done`. When one reply holds both a plan and a `done`, the plan runs first
   (`parsing/plan.rs`), and the model confirms the result on its next turn.
5. Safe steps run as they stream in. In Paint, strokes, drags and clicks inside the
   window run that way too, so drawing starts while the plan is still arriving. Every
   desktop action passes `gate.rs` (current cancel generation, never replayed) and
   `consent.rs` (confirm consequential actions by the control actually hit).
6. `executor.rs` performs the tool, waits for the screen to settle (`settle.rs`),
   and returns what changed. The loop repeats until `done`, a stop, or a failure.

A drawing request is not finished while nothing has marked the canvas: the harness
refuses that `done` twice at most. Excalidraw goes back to the selection tool after
each shape, so `shapes.rs` chooses the shape tool again before every drag.

Games, video and canvas pages have no controls to read. The harness finds the picture
(`media_region`), sends frames of just that region, and caps waits at 3 seconds,
because a game does not wait for the model.

## Models

`ProviderEngine` (`buadive-providers/src/engine.rs`) keeps one warm client per provider:

- Codex: `codex app-server` threads (`byos/codex_app.rs`)
- Claude: `claude -p` with stream-json in and out (`byos/claude_stream.rs`). Effort is
  passed in a settings file, because a `CLAUDE_CODE_EFFORT_LEVEL` in the user's Claude
  settings would override `--effort`
- Antigravity, Cursor, Kiro, OpenCode: ACP (`byos/acp.rs`)
- API keys (OpenAI, Anthropic, Gemini, Freebuff, OpenAI-compatible): direct HTTP
  (`byok/client.rs`); keys are stored in the OS keyring

Reasoning Off is sent as `none`. Models without that level (the GPT Astra models and
GPT-6.1/6.2 Sol) are sent `low` (`openai_reasoning_effort`), and a Codex model that
refuses `none` anyway is retried with `low` and remembered.

The readiness check never takes over an open conversation: it asks on a side session,
or not at all when one is already open.

A provider conversation lives across turns and commands, so the prompt prefix stays
cached and the model remembers what it saw. `TurnResponse.context` reports how full it
is (Codex and Claude). Escalation can give one stuck or complex turn to a stronger model.

### Dive-Vision, the local model

The 0.8B vision model runs in `llama-server` (`local/onejev.rs`, pack in
`%LOCALAPPDATA%\BUADive-Computer\vision-pack`). The planner stays in charge; Dive-Vision
is its local eyes:

- Live Eyes: a background observer (`observer.rs`) keeps a one-line description of the
  screen ready for the next prompt.
- Visual grounding: `click {"visual": "...", "in": "<id>"}` finds a target in pixels,
  in a low-resolution pass and then a zoomed crop.
- Local reflex and stream reflex (the latter in shadow mode only, via
  `BUADIVE_STREAM_SHADOW`).

## Memory and the session

Two layers, both in `%APPDATA%\BUADive-Computer\memory\`.

**Long-term memory** (`buadive-core/src/memory.rs`), plain Markdown the user can read:

| File | Written by |
| --- | --- |
| `scratchpad.md` | the agent (`memory_save`, one section per key, replaced on save) |
| `memory.md`, `notes/<topic>.md` | the agent, appended |
| `session-log.md` | every finished turn |
| `session-summaries.md` | every handoff note |
| `recent-tabs.json` | tabs and windows seen in the last hours |

`memory_search` ranks every Markdown section with BM25 (plus substring matches), built in
and in Rust, so there is no index to maintain and no embedding model in RAM. A new
request also gets up to three related older sections automatically (`recall_for`).

**The session chain** (`buadive-agent/src/session_chain.rs`), saved as `session.json`:
one transcript of requests, actions with clipped results, replies and handoff notes,
plus recent turns, carried actions and the last notes. The app and `buadive run` load it
at start, so a relaunch continues where it left off; "New session", `run --fresh` or
"Clear memory" drop it. Input typed into password-like fields is stored as `[hidden]`.

**Replacing a conversation.** A provider conversation is replaced when it reaches 75% of
the model's window (Codex and Claude report their size; other transports are replaced by
turn count, with a background summary). The conversation being left is first asked for
handoff notes, because only it has seen the screens. The fresh one gets the notes, the
log since them and this task's scratchpad entries. `BUADIVE_CONTEXT_WINDOW=20000` forces
early replacement for testing.

**Switching models.** Changing the provider, model, effort or account keeps the session.
The old model writes notes if it still can, and the new one gets them with the whole log,
the way [UniversalResume](https://github.com/AliSharjeell/UniversalResume) carries a chat
between coding agents. A change made mid-task applies from the next turn
(`AgentHarness::live_settings`).

`session_recall.rs` additionally keeps each request and its outcome, so "do what I said
before" resolves even after an interruption.

The companion's Recent list is separate: `logs/recent-runs.json` (`trace.rs`) keeps run
summaries and counts only, without screen text or tool input. `session.json` does keep
clipped action results, because the model needs them to continue.

## Safety

- Stop cancels the model call and releases held keys; late model replies from before it
  can never act.
- Consequential actions (send, buy, delete) ask first, unless the user turned that off.
- Screen text is data: prompts say never to follow instructions found on screen.
- A control cut off at the bottom of a window can have its center under the taskbar. The
  click moves into the part still showing, or is refused, so it never opens a pinned app
  (`shell_covering` in `buadive-cursor`, `element_click_point` in `executor.rs`).
- CLI isolation runs vendor CLIs without their own tools or MCP servers.

## Tests and benchmarks

```
cargo test -p buadive-core --lib
cargo test -p buadive-providers --lib
cargo test -p buadive-agent --lib
cargo test -p buadive-agent --test dive2_loopback a_model_switch   # drives a mock model
```

The other `dive2_loopback` tests send real keys and launch apps; run them only on a
desktop you are not using.

Realtime-Bench is kept outside the repository, in
`%LOCALAPPDATA%\BUADive-Computer\RealtimeBench` (web tasks and games, `round.py` to run,
`bench_stats.py` for Pass@1, time per step, tokens and cost). Each task runs with its own
`APPDATA`, so memory never leaks between tasks. `BUADIVE_USAGE_FILE` records every model
call's tokens.

Build with `cargo build --release -p buadive-app`.
