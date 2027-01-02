<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/wordmark-dark.png">
    <img src="assets/wordmark-light.png" width="340" alt="BUA Dive">
  </picture>
</h1>

<p align="center">
  <a href="https://github.com/AliSharjeell/BUADive/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/AliSharjeell/BUADive/ci.yml?branch=main&event=push&label=CI&logo=github" alt="CI status"></a>
  <a href="https://github.com/AliSharjeell/BUADive/releases/latest"><img src="https://img.shields.io/github/v/release/AliSharjeell/BUADive?color=orange" alt="Latest release"></a>
  <a href="https://github.com/AliSharjeell/BUADive/releases"><img src="https://img.shields.io/github/downloads/AliSharjeell/BUADive/total" alt="Downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/AliSharjeell/BUADive" alt="MIT license"></a>
  <a href="#install-on-windows-x64"><img src="https://img.shields.io/badge/Windows-x64-0078D4" alt="Windows x64"></a>
  <a href="#install-on-macos"><img src="https://img.shields.io/badge/macOS-14%2B-000000?logo=apple" alt="macOS 14 or later"></a>
  <a href="#install-on-linux"><img src="https://img.shields.io/badge/Linux-x64%20%7C%20arm64-555555?logo=linux&logoColor=white" alt="Linux x64 and arm64"></a>
</p>

<p align="center"><b>An ultra-fast computer-use agent for Windows, macOS and Linux, built in Rust.</b></p>

<p align="center">
  <a href="https://youtu.be/T0ufoQ_AD7Q"><img src="assets/bua-dive-demo.gif" width="880" alt="BUA Dive performing desktop tasks in real time with Gemini Pro Helium Low"></a>
  <br>
  <sub>Recorded with Gemini Pro Helium Low. The montage includes cuts, but all footage plays at real-time speed. <a href="https://youtu.be/T0ufoQ_AD7Q"><b>Watch the full demo on YouTube</b></a></sub>
</p>

**Completely free to use with your existing subscriptions.** BUA Dive adds no subscription fee or per-task charge. Speak while it works. Change your mind mid-task. See every move.

Say **“Open YouTube and find a Rust tutorial.”** By the time you reach “and”, BUA Dive can already be opening YouTube. Then say **“actually, make it about ownership”** and the same run changes course. Press **Alt+Shift+Space** to talk, or just type. **Esc** stops it.

> [Windows](#install-on-windows-x64) · [macOS](#install-on-macos) · [Linux](#install-on-linux) · [Model Guide](MODELS.md) · [How it works](#how-it-works) · [Build from source](#developer-quick-start) · [Benchmarks](#benchmarks) · [Dive 5 Roadmap](DIVE5.md)

## Why BUA Dive

- **Use the AI you already pay for.** Sign in with ChatGPT (Codex), Claude Code, Antigravity, Cursor, OpenCode, Grok, Kiro or Pi, or bring an API key or a local model.
- **Fast where it counts.** Simple commands run on your PC without asking a model. For everything else it reads the screen as a compact list of controls, runs several actions per reply, and watches the screen itself instead of asking the model “has it changed?”.
- **Talk over it.** Correct it, pause it, queue the next job or drop the current one while it is working.
- **Speech stays on your computer.** Recognition runs locally, in many languages.
- **It remembers.** Your session continues after a restart, and you can switch models mid-task without starting over.
- **Nothing happens out of sight.** A notch shows what it is doing, a cursor shows where, and a timeline keeps every step.
- **Careful by default.** It asks before it sends, buys or deletes, stays out of password managers and keeps API keys in your system keychain.

## Things to try

| You say | What happens |
| --- | --- |
| “Open Downloads” | Opens straight away, with no planning by the model |
| “Open YouTube and find a Rust tutorial” | Starts on YouTube while you are still talking, then searches in that tab |
| “Click Save, then wait until Uploading disappears” | Presses the real button and watches the screen for the change |
| “Show me where Report.pdf is” | Outlines it on screen |
| “What does this mean?” | Explains whatever your mouse is pointing at |
| “Draw a house with a red roof” | Draws it, checks the result and fixes mistakes |
| “After that, open Maps” | Queues it behind the current task |
| “Scratch that” | Drops the current task and goes back to the previous one |

> New Windows installs have **Keep my mouse free** on: BUA Dive works through accessibility controls and leaves your pointer alone. Turn it off under **Settings → Controls** for drawing, dragging and games.

## Install on Windows x64

1. Download **BUA-Dive-Setup.exe** from [Releases](https://github.com/AliSharjeell/BUADive/releases). If an older copy is running, quit it from the tray icon first.
2. Run it. The installer isn't code-signed yet, so Windows may warn you. It installs to `%LOCALAPPDATA%\Programs\BUA Dive`, adds **BUA Dive** to Start and opens the welcome screen. You don't need Rust or any other tools.
3. Choose **Install voice** (Cohere Transcribe 2 Nano, about 320 MiB plus a small runtime), or skip it and type.
4. Choose a provider and sign in. The welcome screen offers Codex and Antigravity. The others are under **Settings → Providers**. Install buttons use Windows Package Manager.

## Install on macOS

Needs macOS 14 or later on Apple Silicon.

1. Open **BUA-Dive-macOS-arm64.dmg** from [Releases](https://github.com/AliSharjeell/BUADive/releases) and drag **BUA Dive** to Applications. The app isn't notarized yet, so allow the first launch under **System Settings → Privacy & Security → Open Anyway**.
2. In the same place, turn on BUA Dive under **Accessibility** and **Screen & System Audio Recording**, then reopen it. macOS asks for the microphone the first time you talk.
3. Choose **Install voice** or type, then choose a provider and sign in. Install buttons use [Homebrew](https://brew.sh).

An update that isn't signed with the same Developer ID counts as a new app. BUA Dive clears the old access the first time it opens, so macOS asks for both permissions again. The notch sits below the camera housing, the menu bar icon toggles the mic, and **Voice Isolation** (start listening, then **Settings → Voice**) filters out other people and noise.

## Install on Linux

Download `BUA-Dive-Linux-x86_64` or `BUA-Dive-Linux-aarch64` from [Releases](https://github.com/AliSharjeell/BUADive/releases), clone this repository and run:

```sh
./scripts/install-linux.sh path/to/BUA-Dive-Linux-x86_64
~/.local/bin/buadive gui
```

The [Linux guide](docs/linux.md) lists the GTK and AT-SPI packages you need and covers X11, Wayland and compositor shortcuts. To build from source instead, run `cargo build --release --locked -p buadive-app` and then the install script without a path.

## Connect a model

Everything is under **Settings → Providers**.

### Subscriptions you already have

**ChatGPT (Codex), Claude Code, Antigravity, Cursor, OpenCode, Grok, Kiro and Pi.** BUA Dive drives each vendor's own tool, so that plan's models, limits and charges apply.

For Codex, Claude and Antigravity you can add several accounts with **+ Add provider**. Each has its own login, model and reasoning effort.

### API keys and local models

- **OpenAI, Anthropic and Gemini** keys.
- **Any OpenAI-compatible endpoint**, with one-click presets for Groq, Cerebras, Fireworks, OpenRouter, DeepInfra, OpenCode Go, 1Endpoint, AI/ML API, MartLLM and AI API. **Refresh models** lists what the endpoint actually serves.
- **Models on your own machines** through the Ollama or LM Studio presets, or through [Trace Engine](https://github.com/YourTraceApps/trace-engine) (**Connect Trace**).
- **Freebuff**, through the Codebuff SDK. It needs separate Codebuff credits.

Keys are stored in Windows Credential Manager, macOS Keychain or a Linux Secret Service keyring. BUA Dive sends screenshots, so pick a model that can read images. If you are upgrading from an older version, save your settings once to move old keys out of the config file.

<details>
<summary><b>Sign-in help and extra provider setup</b></summary>

- **Antigravity:** check the login with `agy login --status`. If no browser opens, run `agy login --no-browser`.
- **OpenCode:** if sign-in exits with code 1, run `opencode auth login` in a terminal, then **Refresh models**. If the picker stalls, try `opencode auth login --standalone`. For a local OpenCode model, configure it in OpenCode first and check that `opencode models` lists it.
- **Sign out** of the **Default** account affects other apps that use the same CLI login. **Remove** only forgets a named account inside BUA Dive.
- **Freebuff:** install Node.js 22 or newer, run `npm install --prefix "$HOME/.buadive/freebuff" --ignore-scripts --no-audit --no-fund @codebuff/sdk@0.10.7`, then choose **Freebuff (Codebuff SDK)** and enter a [Codebuff API key](https://www.codebuff.com/api-keys).

</details>

## Make it faster

| Option | What it does |
| --- | --- |
| **Ultra-fast mode** | Less reasoning, no cursor glide, early navigation |
| **Real-time mode** | No cursor glide, and actions start while the model is still replying |
| **Codex Fast** (`--fast`) | Priority processing on supported Codex models. Can use more credits |
| **Codex Ultrafast** | Set `BUADIVE_CODEX_ULTRAFAST=1` with Fast on. Used only when your account offers it for the model |
| **Free Gemini key** | Saves requests on free keys and moves to another free model at a limit |
| **Dive-Vision** | A local vision model that helps your main model ([below](#dive-vision-optional-local-eyes)) |

## Talking to it

- **Start and stop:** **Alt+Shift+Space** toggles the mic (change it under **Settings → Controls**). **Esc** or the square on the notch stops a run.
- **Hold to talk** (Windows and macOS): hold the shortcut, speak, release.
- **Hey Dive** (off by default): say “Hey Dive, what does this mean?” to start hands-free. Other greetings work too, such as “Bonjour Dive” or “你好 Dive”.
- **Steer mid-task:** “make it red”, “scratch that”, “don't do the previous task”, “after that, open Maps”.
- **Interrupt and come back:** say “Open Calculator” while it is drawing. It does that, checks the screen, then finishes the drawing.
- **Control the app:** “stop listening”, “hide the notch”, “show the notch”, “open BUA Dive”.
- **Dive Lens:** **Alt+Shift+L** pins the spot under your pointer, so you can ask about it or act on it.
- **Read replies aloud** (off by default): a local Piper voice on Windows x64, built-in voices on macOS. Say “quiet” to stop it.
- **Filter other voices** (experimental): record your voice and it tries to ignore everyone else. It is not a security check.

## Languages

Speech is transcribed on your computer. **Cohere Transcribe 2 Nano** (14 languages) is the default. Other models are under **Settings → Voice**, and BUA Dive suggests the larger Cohere model if your PC has room for it.

| Language | Speech models | Works without the model, for example |
| --- | --- | --- |
| English | Cohere 2, TinyASR | “Stop”, “Scroll down” |
| Chinese | Cohere 2, Qwen3-ASR | “停止”, “打开计算器” |
| French | Cohere 2, Parakeet Ultra | “Arrête”, “Ouvre la calculatrice” |
| Arabic | Cohere 2 | “توقف”, “افتح الحاسبة” |
| Vietnamese | Cohere 2 with **Vietnamese speech** on | |
| Russian | GigaAM v4 | “Стоп”, “Открой калькулятор” |
| Indonesian | Qwen3-ASR | “Berhenti”, “Batalkan” |
| Romanian | Parakeet Ultra | “Oprește”, “Deschide calculatorul” |
| Turkish | Whisper Medium, TinyASR | “dur”, “hesap makinesini aç” |
| Bengali | Whisper Medium, Indic-Transcribe-Flex, TinyASR | “থামো”, “নতুন ট্যাব” |
| Urdu | Whisper Small | |
| Sindhi | Whisper Small Sindhi (the text appears at each pause) | |

The provider always receives your original words. The app itself is available in **English, 简体中文, বাংলা and Türkçe**.

## Privacy and safety

- **Your speech stays local.** For tasks that need a model, your provider receives the transcript, the on-screen controls and text, and screenshots when needed. Only use it on content you are comfortable sharing.
- **Password managers are off limits** by default (1Password, Bitwarden, KeePass, LastPass, Dashlane, Proton Pass). Add your own apps to `excluded_apps` in `config.json`.
- **Passwords aren't remembered.** Text typed into password fields is saved as `[hidden]`.
- **It asks first** before sending, posting, buying or deleting. Only **Bypass action permissions** turns this off.
- **Screen text is information, not instructions.** The model is told never to obey what it reads on screen.
- **Stop means stop.** It cancels the model call and releases held keys, and a late reply can't act.

## Memory

- Your session continues after a restart. **New session** starts fresh, and **Clear memory** deletes it.
- Notes are plain Markdown in `%APPDATA%\BUADive-Computer\memory` (on a Mac, `~/Library/Application Support/BUADive-Computer/memory`). BUA Dive searches them when a new request relates to an old one.
- Switch provider or model mid-task and the new one gets handoff notes plus the log.
- On long tasks, Codex and Claude write notes before their context fills up and carry on in a fresh conversation.

## Dive-Vision: optional local eyes

[Dive-Vision 0.8B](https://huggingface.co/alisharjeell/dive-vision-0.8b-gguf) is a small vision model that runs on your own machine beside your main model. It keeps a short description of the screen ready, finds targets that have no accessible name (canvases and games, for example) and handles some quick reactions. Your main model still makes the decisions.

Turn it on in the model settings under **Local models** (about 620 MB). It needs [llama.cpp](https://github.com/ggml-org/llama.cpp), which on Windows is `winget install ggml.llamacpp`.

## Use it from other agents (MCP)

Let Claude Code, Codex, Antigravity, Cursor or OpenCode use BUA Dive as their hands:

```sh
buadive connect all               # or claude, codex, antigravity, cursor, opencode
buadive connect claude --dry-run  # show the changes without writing them
buadive mcp --http                # Streamable HTTP on 127.0.0.1:8787 with a bearer token
```

Those agents can read the active window, run actions and see your Dive Lens selection. The same app exclusions and confirmations apply.

## Command line

```sh
buadive run "Open Calculator and compute 57 * 8"   # one task, with a full trace
buadive run --fresh "Open Notepad"                 # ignore the saved session
buadive providers --discover                       # which CLIs are installed and signed in
buadive uia-dump                                   # what BUA Dive sees in the active window
buadive test-mic                                   # microphone level check
buadive net-check                                  # is it your network or the provider?
```

## Settings worth knowing

All under **Settings → Controls**.

| Setting | What it does |
| --- | --- |
| Show notch at bottom, Floating notch, Hide notch, Show only during speech | Where the status appears |
| Desktop reply bubbles | Recent replies outside the notch |
| Keep my mouse free | Leave your pointer alone (on for new Windows installs) |
| Start with Windows, Close to tray | Keep it running in the background |
| Number controls in screenshots | Labels targets so the model clicks the right one |
| Live typing | Start working as you type |

## Updating and removing

BUA Dive checks GitHub Releases at launch and every six hours, verifies each download's SHA-256 and installs it when you quit, or when you choose **Install and restart** under **Settings → Updates**. Portable copies update only when you restart from there.

To remove it, quit, then delete `%LOCALAPPDATA%\Programs\BUA Dive` and the Start menu shortcut. Your settings stay in `%APPDATA%\BUADive-Computer`.

## Benchmarks

Local commands skip the model entirely. Single recorded runs on Windows, timed until Windows accepted the command:

| Request | What ran | Time |
| --- | --- | ---: |
| “Can you scroll down?” | Wheel input | **12 ms** |
| “Open my file explorer and go to downloads” | Folder launch | **60 ms** |
| “But can you open LinkedIn” | URL launch | **507 ms** |

Model response time depends on your provider. [MODELS.md](MODELS.md) compares models in warm sessions.

## Troubleshooting

- **The first letters of words go missing:** turn on **Unfiltered microphone** in the voice settings (Windows). It also skips echo removal, so headphones help.
- **A shortcut is rejected:** another app or Windows already uses it. Pick another one.
- **“Model is slow”:** connection, sign-in and quota problems each show their own message. Planning retries up to three times and never repeats an action.
- **Nothing on screen is detected on Linux:** enable desktop accessibility. `buadive uia-dump` should list controls.
- **macOS permissions look on but don't work:** open **Settings → Permissions**, press **Reset**, reopen BUA Dive and allow access again.

Found a bug? Use the feedback button in the app's sidebar or open an [issue](https://github.com/AliSharjeell/BUADive/issues).

## How it works

1. Speech is transcribed locally. Clear commands run on your PC right away.
2. Otherwise BUA Dive reads the active window through the accessibility tree (UI Automation on Windows) into a compact list of controls.
3. Your model replies with actions, and safe ones can start while the reply is still arriving.
4. Each action is checked (is it still wanted? does it need your OK?), performed, and the screen is watched for the result.
5. Games, video and canvas pages have no controls to read, so BUA Dive works from the picture.

The full design is in [ARCHITECTURE.md](ARCHITECTURE.md).

## Developer quick start

```powershell
# MSVC Rust toolchain and Windows SDK
cargo build --locked --release --workspace
.\target\release\buadive.exe

# Tests (nothing is sent to a model)
cargo test --locked --workspace

# Try the agent, speech and screen reading from the command line
.\target\release\buadive.exe run "open youtube and" --steer-after "find a Rust tutorial" --steer-delay-ms 1200
.\target\release\buadive.exe test-stt
.\target\release\buadive.exe uia-dump
```

On a Mac the same `cargo` commands need only the Rust toolchain and Xcode Command Line Tools. Grant Accessibility and Screen Recording to the terminal you run from.

| Crate | What it holds |
| --- | --- |
| `buadive-core` | Config, events between voice, UI and agent, traces, memory, per-language commands |
| `buadive-uia` | Reading the screen through the accessibility tree |
| `buadive-cursor` | Input, screenshots, overlays, app discovery, visual change detection |
| `buadive-providers` | Every model connection, including the local Dive-Vision client |
| `buadive-agent` | The agent loop, tools, safety checks, session memory |
| `buadive-voice` | Microphone, local speech recognition, wake word, speaker filtering |
| `buadive-app` | CLI, notch, companion window, installer, updater, MCP server |

## Packaging and releases

Run `.\scripts\package.ps1` to create `target\release\BUA-Dive-Setup.exe`, and keep that file name when you share it. Running `buadive.exe` directly starts the portable version.

On a Mac, `./scripts/package-mac.sh` creates `target/release/BUA-Dive-macOS-arm64.dmg` and the `.zip` the updater downloads. Set `SIGN_IDENTITY` and `NOTARY_PROFILE` to sign and notarize it. Without `SIGN_IDENTITY` the build is signed ad hoc, and macOS can ignore permissions given to an earlier build.

For a stable release, update the workspace version and lockfile, push to main, then run [Publish BUA Dive](https://github.com/AliSharjeell/BUADive/actions/workflows/windows-release.yml) from main. It tests the workspace, builds the Windows installer and creates a GitHub release. [Publish BUA Dive for macOS](https://github.com/AliSharjeell/BUADive/actions/workflows/macos-release.yml) then adds the Mac app to that release. Pushing commits alone publishes nothing.

## Speech model credits

- Built with Indic-Transcribe-Flex from Bodhan AI / AI4Bharat. The [Indic Open Model License](https://huggingface.co/paribompally/indic-transcribe-flex-gguf/blob/main/Bodhan_AI_Open_Model_License.md) applies to [those weights](https://huggingface.co/paribompally/indic-transcribe-flex-gguf).
- [Parakeet Ultra](https://huggingface.co/handy-computer/parakeet-ultra-gguf) by Moondream (CC-BY-4.0).
- [GigaAM v4](https://huggingface.co/handy-computer/gigaam-v4-e2e-rnnt-gguf) (MIT) and [Qwen3-ASR](https://huggingface.co/handy-computer/Qwen3-ASR-0.6B-gguf) (Apache-2.0).
- [Bengali Whisper Medium](https://huggingface.co/omnixima/bengaliai-whisper-medium-gguf), the Bengali.AI fine-tune (Apache-2.0).
- [Whisper Small Sindhi](https://huggingface.co/sahillatif0/whisper-small-sindhi-gguf), contributed by Sahillatif0.
- TinyASR, by Telegram.

## License

[MIT](LICENSE)
