# BUA Dive v6

**v6 is about finishing the job.** BUA Dive now waits for the right moment, checks that an action really worked, reads what is off screen, remembers across restarts and model switches, and drops many of the detours it used to take. Over 300 commits since v5.0.0.

## On timed benchmark tasks

The ten web tasks of [Realtime-Bench 1.5](https://realtimeagents.org/), GPT-6.1 Terra with reasoning off:

| | Partway through v6 | v6 |
| --- | ---: | ---: |
| Tasks passed | 3 of 10 | **9 of 10** |
| Median time between actions | 1.81 s | **1.72 s** |
| Mean time between actions | 2.95 s | 3.17 s |

Time between actions includes waiting for the page, and a run that passes stays on its task longer, which raises the mean. The one miss is an air-traffic-control task. Claude Sonnet 5.6 through Claude Code passed 7 of 10. These are local development runs on one Windows PC with a fixed seed and one attempt per task, not a leaderboard result.

## Accuracy

### It waits for the right moment

- Waits now **watch the screen's text and values** against what the model last saw, so a change that lands while it is still thinking counts. Before, one test run spent about 90 model turns in 150 seconds waiting for a single reply.
- Running clocks, countdowns, focus and element order are ignored. A state that was already true is not mistaken for the event you asked for.
- Phrases split across neighbouring elements are matched, and each changing number is tracked on its own.
- Steps that depend on a wait stop if it expires.

### It sees more

- **Reads the whole page**, including what is scrolled out of view (36–62 ms on Chrome), instead of spending turns scrolling for it.
- The planner sees up to 160 controls, plus the names of buttons and fields a dialog keeps out of view.
- Asks the accessibility tree for a named control before guessing from pixels.

### It checks its work

- Checkbox state is read back. A toggle that didn't change is an error.
- A send counts as delivered only with new evidence, and an unverified one is reported instead of sent again.
- A summary that admits a failure is no longer marked as success.
- “Don't send” and “don't press Enter” are enforced.
- Re-checks who holds a role right before acting, collects the old booking's details before replacing it, and never commits on a provisional value.

### It actually draws

- A reply with both a plan and “done” in it (seen with GPT-6 Luna) threw the plan away, so nothing was drawn. The plan now runs first.
- A drawing can't be reported finished while the canvas is still empty.
- **Excalidraw:** the shape tool is chosen before every drag, so a diagram is no longer only its first box. The number keys in the model's instructions were wrong and are fixed.
- A short add-on said mid-drawing, such as a label, belongs to the drawing you are making.
- **Paint:** strokes are drawn while the rest of the plan is still arriving, and only what you ask for is drawn, without extra trees or fences.

### It doesn't go in circles

- Repeated click routes are caught even when control IDs change, and the plan is redone.
- An unchanged second look changes strategy, and a stalled task is marked as uncertain.
- Page reloads you didn't ask for are blocked.
- Controls that went stale are found again before clicking.

### Games, video and canvas pages

- Reads the game's picture near its native size. Visual pointing on one game frame went from **0 of 7 to 7 of 7**.
- The model is told a game won't wait, and it looks again within 3 seconds. A single long wait had slept through 33 seconds of a 100-second level.

### Dive-Vision 2.5, the local eyes

- A new pinned model with finer detail for zoomed-in pointing.
- Its one-line view of the screen is no longer cut off. At the old limit, 8 of 10 reads of benchmark screens lost part of the line.
- Fresh hints are used beside screenshots without making the main model wait.

## Speed

- **A whole task stays in one Codex or Claude conversation.** It used to be replaced every 10 model calls, losing what had been read. Now it is replaced only as the context window fills.
- The connection readiness check no longer takes over your conversation.
- Your chosen reasoning effort now applies to image and recovery turns too.
- **Claude Code:** BUA Dive's effort now wins over your Claude Code settings (a `max` there had applied to every step), and the extra title call is off.
- Skips slow visual searches when the control tree already has the answer (about 3–4.5 seconds each time).
- Waits and actions are sent in one batch, long typing is batched, and fresh screen reads are reused.
- **Codex Ultrafast** is available as an opt-in.
- Offline retries now wait for the connection to return instead of burning all three in about 7 seconds.
- Leftover local model servers are closed with the app. Each held about 1.6 GB, and they could pile up.

## Memory that lasts

- **Your session continues after a restart.**
- **Switch provider or model mid-task** and the new one takes over with handoff notes and the log.
- Before a model's context fills, it writes its own notes and carries on in a fresh conversation.
- Memory search is ranked (BM25), and related notes are recalled automatically.
- Interrupted tasks and their progress are carried across turns and conversations.
- Text typed into password fields is stored as `[hidden]`.

## Voice and languages

- **Hold to talk** on Windows and macOS.
- **“Hey Dive”** wake phrase, with greetings in many languages.
- **“What does this mean?”** about whatever your mouse points at.
- **Replies read aloud**, with a local voice on Windows and system voices on macOS.
- Queue follow-ups while it works: “after that, open Maps”.
- Record your voice to filter out other speakers (experimental).
- New speech models: **Whisper Small Sindhi** for Sindhi, **TinyASR** (about 35 MB) for English, Bengali and Turkish, the **full Cohere Transcribe 2** for PCs with the memory for it, and **Whisper Medium** and **Indic-Transcribe-Flex** for Bengali.
- New or much improved: **Turkish, Bengali, Chinese, French and Russian** commands and speech.
- Interface in **简体中文, বাংলা and Türkçe**, and correct shaping for Arabic and Sindhi text.

## Interface

- Put the notch at the bottom or show it only while you speak. On Windows you can type straight into it.
- Long answers are paged, and recent replies can appear as desktop bubbles.
- A new agent cursor, and annotations drawn alongside the pointer.
- The run timeline reads like a chat, with a panel for active and paused tasks.
- Downloaded models can be listed and deleted.

## Providers

- New presets: **DeepInfra, OpenCode Go, 1Endpoint, MartLLM and AI API**, plus **Connect Trace** for models on your own computers.
- **Refresh models** lists what an OpenAI-compatible endpoint really serves.
- **Easier bring-your-own-key:** a Gemini preset for the OpenAI-compatible API, pasted quotes or `Bearer` are cleaned from keys, a base URL ending in `/chat/completions` or `/models` just works, and local servers such as Ollama and LM Studio need no key.
- Small models' trailing commas and curly quotes in replies are repaired.
- **Reasoning Off now works with GPT Sol and Astra** models that have no such level. They run at Low instead of reporting the model as unavailable.
- Fixes for OpenCode and Antigravity sign-in and discovery, and for MCP registration in Codex.
- With CLI isolation on, your personal extensions stay out of Antigravity prompts.

## Security

- **API keys moved to your system keychain.**
- Asks before German send, buy and delete buttons, and before opening a terminal under any name.
- A spoken “no” wins over a bypass phrase.
- A button cut off at the bottom of a window is no longer clicked through the taskbar, which could open whatever app was pinned there.
- Private browsing links are limited to `http` and `https`.
- Recent history is saved without screen text or tool input.

## Platform fixes

- **Windows:** falls back to Start search when an app fails to open.
- **macOS:** opens the right app window, clicks system overlays without stealing focus, clearer microphone and accessibility permissions, headset microphones, custom shortcuts and native window controls.
- **Linux:** X11 window control without `wmctrl`, smooth wheel scrolling, sharp notch text on HiDPI, placement beside a camera cutout, CJK fonts, and copying that no longer freezes KDE.

## Before you upgrade

- **New Windows installs leave your mouse alone by default.** Turn off **Keep my mouse free** for drawing, dragging and games. A choice you had saved is kept.
- **Save your settings once** so existing API keys move to the keychain.
- **The app now picks up where you left off.** Use **New session** for a clean start.

## Thank you

To the contributors who made v6: @GrandpaEJ, @Tree-oil, @audreyt, @bloosheddev, @Raahim58, @rifqi96, @Sim0nW0lf, @Sahillatif0, @Mohamed-Jameel-13, @jasonarend, @TupolevFox, @Thomaspeel6, @IamSAL, @CyberguySilent, @OsirisMedici, @Vineet3693, @YuvraSingh, @al-global-tech, @fresnel2006, @Dev-priyaa and @deepa-wagent.
