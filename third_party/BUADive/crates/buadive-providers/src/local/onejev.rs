//! Pure-Rust local `OmniJev/OneJev-0.8B` multimodal System-1 decision client (`llama-server`).
//!
//! Runs `OneJev-0.8B.Q4_K_M.gguf` (641 MB) + `OneJev-0.8B.mmproj-Q8_0.gguf` (111 MB) locally via
//! `llama-server` with zero Python/PyTorch dependencies. Complements `Dive-Reflex-0.6B`:
//! - `Dive-Reflex-0.6B` = Hands & Reflexes (fast UIA/voice RIL v2 action generation, ~80-180 ms)
//! - `OneJev-0.8B`      = Eyes & Conscience (calibrated 0-output-token `noul`/`choice`/`score`
//!                        for offline voice aside/navigation gating + async visual screen verification)

use crate::discovery::resolve_executable;
use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

pub const ONEJEV_MODEL_FILE: &str = "OneJev-0.8B.Q4_K_M.gguf";
pub const ONEJEV_MMPROJ_FILE: &str = "OneJev-0.8B.mmproj-Q8_0.gguf";
pub const DIVE_VISION_VERSION: &str = "v2.5";
pub const DIVE_VISION_DISPLAY_NAME: &str = "Dive-Vision 0.8B v2.5";
pub const DIVE_VISION_MODEL_FILE: &str = "dive-vision-0.8b-v2.5-Q4_K_M.gguf";
pub const DIVE_VISION_MMPROJ_FILE: &str = "dive-vision-0.8b-v2.5.mmproj-Q8_0.gguf";
pub const DIVE_VISION_LEGACY_MODEL_FILE: &str = "dive-vision-0.8b-Q4_K_M.gguf";
pub const DIVE_VISION_LEGACY_MMPROJ_FILE: &str = "dive-vision-0.8b.mmproj-Q8_0.gguf";

const SYSTEM_PROMPT: &str = "Apply the question to the state. Choose exactly one of the listed options. \
Respond with only its uppercase letter, with no explanation or reasoning.";

const LETTERS: &[&str] = &[
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M",
    "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z",
];

#[derive(Debug, Clone)]
pub struct OneJevStatus {
    pub model_path: Option<PathBuf>,
    pub mmproj_path: Option<PathBuf>,
    pub server_exe: Option<PathBuf>,
    pub total_size_mb: u64,
    /// True when the unified 5-mode `Dive-Vision-0.8B` model is installed and backing this slot.
    pub is_unified_vision: bool,
    /// True when an older legacy `Dive-Vision-0.8B` pack (v1) is installed on disk and an
    /// upgrade to `DIVE_VISION_VERSION` (`v2.5`) is available.
    pub needs_update: bool,
    /// Installed version label for unified Dive-Vision (`Some("v2.5")` or `Some("v1")`).
    pub installed_version: Option<&'static str>,
}

impl OneJevStatus {
    pub fn is_installed(&self) -> bool {
        self.model_path.is_some() && self.mmproj_path.is_some()
    }

    pub fn is_current(&self) -> bool {
        self.is_installed() && !self.needs_update
    }

    pub fn is_ready(&self) -> bool {
        self.model_path.is_some() && self.server_exe.is_some()
    }

    pub fn has_vision(&self) -> bool {
        self.is_ready() && self.mmproj_path.is_some()
    }

    pub fn summary(&self) -> String {
        if self.is_unified_vision && self.needs_update {
            return format!(
                "Update available · Dive-Vision 0.8B v1 installed — upgrade to {DIVE_VISION_VERSION} (90.7% ScreenSpot, Live Eyes)"
            );
        }
        let label = if self.is_unified_vision {
            DIVE_VISION_DISPLAY_NAME
        } else {
            "OneJev 0.8B"
        };
        match (&self.model_path, &self.mmproj_path, &self.server_exe) {
            (Some(_), Some(_), Some(_)) => {
                if self.is_unified_vision {
                    format!("Ready · {label} · {} MB (Vision + Live Eyes + Reflex, offline)", self.total_size_mb)
                } else {
                    format!("Ready · {label} · {} MB (Vision + Voice, offline)", self.total_size_mb)
                }
            }
            (Some(_), None, Some(_)) => {
                format!("Ready (text-only · {} MB; mmproj missing)", self.total_size_mb)
            }
            (Some(_), _, None) => "Installed, but llama-server not found (install ggml.llamacpp)".into(),
            (None, _, Some(_)) => {
                if self.is_unified_vision {
                    format!("Not installed (620 MB · {DIVE_VISION_DISPLAY_NAME} offline vision, Live Eyes + reflex)")
                } else {
                    "Not installed (752 MB · offline voice filter + visual verifier)".into()
                }
            }
            (None, _, None) => {
                if self.is_unified_vision {
                    format!("Not installed (620 MB · {DIVE_VISION_DISPLAY_NAME} requires llama-server)")
                } else {
                    "Not installed (752 MB · requires llama-server)".into()
                }
            }
        }
    }
}

/// Returns `%LOCALAPPDATA%\BUADive-Computer\vision-pack` (unified 4-mode `Dive-Vision-0.8B`).
pub fn vision_pack_dir() -> Option<PathBuf> {
    Some(
        buadive_core::paths::local_data_root()?
            .join("BUADive-Computer")
            .join("vision-pack"),
    )
}

/// Returns `%LOCALAPPDATA%\BUADive-Computer\onejev-pack` (or platform equivalent).
pub fn onejev_pack_dir() -> Option<PathBuf> {
    Some(
        buadive_core::paths::local_data_root()?
            .join("BUADive-Computer")
            .join("onejev-pack"),
    )
}

fn discover_dive_vision_in(
    dir: Option<&std::path::Path>,
    env_model: Option<PathBuf>,
    env_mmproj: Option<PathBuf>,
) -> OneJevStatus {
    let env_model = env_model.filter(|p| p.is_file());
    let env_mmproj = env_mmproj.filter(|p| p.is_file());

    let current_model = env_model.or_else(|| {
        let d = dir?;
        [
            DIVE_VISION_MODEL_FILE,
            "dive-vision-0.8b-v2.5-Q5_K_M.gguf",
            "dive-vision-0.8b-v2.5-Q8_0.gguf",
        ]
        .iter()
        .map(|n| d.join(n))
        .find(|p| p.is_file())
    });
    let current_mmproj = env_mmproj.or_else(|| {
        let d = dir?;
        [DIVE_VISION_MMPROJ_FILE, "dive-vision-0.8b-v2.5.mmproj-f16.gguf"]
            .iter()
            .map(|n| d.join(n))
            .find(|p| p.is_file())
    });

    let legacy_model = if current_model.is_none() {
        dir.and_then(|d| {
            [
                DIVE_VISION_LEGACY_MODEL_FILE,
                "dive-vision-0.8b-Q5_K_M.gguf",
                "dive-vision-0.8b-Q8_0.gguf",
            ]
            .iter()
            .map(|n| d.join(n))
            .find(|p| p.is_file())
        })
    } else {
        None
    };
    let legacy_mmproj = if current_mmproj.is_none() {
        dir.and_then(|d| {
            [DIVE_VISION_LEGACY_MMPROJ_FILE, "dive-vision-0.8b.mmproj-f16.gguf"]
                .iter()
                .map(|n| d.join(n))
                .find(|p| p.is_file())
        })
    } else {
        None
    };

    let using_legacy = legacy_model.is_some() || legacy_mmproj.is_some();
    let model_path = current_model.or(legacy_model);
    let mmproj_path = current_mmproj.or(legacy_mmproj);
    let needs_update = using_legacy && model_path.is_some();
    let installed_version = if model_path.is_none() {
        None
    } else if needs_update {
        Some("v1")
    } else {
        Some(DIVE_VISION_VERSION)
    };

    let mut bytes = 0u64;
    if let Some(ref p) = model_path {
        bytes += std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    }
    if let Some(ref p) = mmproj_path {
        bytes += std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    }
    let server_exe = dir
        .map(|d| d.join(if cfg!(windows) { "llama-server.exe" } else { "llama-server" }))
        .filter(|p| p.is_file())
        .or_else(|| {
            onejev_pack_dir()
                .map(|d| d.join(if cfg!(windows) { "llama-server.exe" } else { "llama-server" }))
                .filter(|p| p.is_file())
        })
        .or_else(|| resolve_executable("llama-server"));

    OneJevStatus {
        model_path,
        mmproj_path,
        server_exe,
        total_size_mb: bytes >> 20,
        is_unified_vision: true,
        needs_update,
        installed_version,
    }
}

/// Discovers the unified 5-mode `Dive-Vision-0.8B v2.5` local pack (`vision-pack/` or env overrides),
/// falling back cleanly to legacy `v1` files with `needs_update = true` so existing users keep
/// working and get prompted to upgrade.
pub fn discover_dive_vision() -> OneJevStatus {
    let dir = vision_pack_dir();
    let env_model = std::env::var("BUADIVE_VISION_MODEL").ok().map(PathBuf::from);
    let env_mmproj = std::env::var("BUADIVE_VISION_MMPROJ").ok().map(PathBuf::from);
    discover_dive_vision_in(dir.as_deref(), env_model, env_mmproj)
}

pub fn discover_onejev() -> OneJevStatus {
    let unified = discover_dive_vision();
    if unified.model_path.is_some() {
        return unified;
    }
    let dir = onejev_pack_dir();
    let model_path = std::env::var("BUADIVE_ONEJEV_MODEL")
        .ok()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| {
            let d = dir.as_ref()?;
            [ONEJEV_MODEL_FILE, "OneJev-0.8B.Q5_K_M.gguf", "OneJev-0.8B.Q8_0.gguf"]
                .iter()
                .map(|n| d.join(n))
                .find(|p| p.is_file())
        });
    let mmproj_path = std::env::var("BUADIVE_ONEJEV_MMPROJ")
        .ok()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| {
            let d = dir.as_ref()?;
            [ONEJEV_MMPROJ_FILE, "OneJev-0.8B.mmproj-f16.gguf"]
                .iter()
                .map(|n| d.join(n))
                .find(|p| p.is_file())
        });
    let mut bytes = 0u64;
    if let Some(ref p) = model_path {
        bytes += std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    }
    if let Some(ref p) = mmproj_path {
        bytes += std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    }
    let server_exe = dir
        .map(|d| d.join(if cfg!(windows) { "llama-server.exe" } else { "llama-server" }))
        .filter(|p| p.is_file())
        .or_else(|| resolve_executable("llama-server"));

    OneJevStatus {
        model_path,
        mmproj_path,
        server_exe,
        total_size_mb: bytes >> 20,
        is_unified_vision: false,
        needs_update: false,
        installed_version: None,
    }
}

/// Calibrated visual post-action verification result from `OneJev-0.8B` (single image prefill!).
#[derive(Debug, Clone)]
pub struct VisualCheckResult {
    pub done_prob: f64,
    pub loading_prob: f64,
    pub blocker: String,
    pub blocker_confidence: f64,
    pub elapsed_ms: u64,
}

/// Compact real-time visual scene summary from `Dive-Vision-0.8B` (Mode D continuous Eyes).
#[derive(Debug, Clone)]
pub struct LiveVisualEyeSummary {
    pub summary: String,
    pub elapsed_ms: u64,
}

/// Resolves `--image-max-tokens` for local `llama-server` vision prefill.
/// Unified `Dive-Vision-0.8B` uses the v2.5 training budget of `768` as a ceiling,
/// preserving legibility for scene summaries; set `BUADIVE_VISION_MAX_TOKENS` to override.
pub fn vision_max_tokens_for(is_unified_vision: bool) -> String {
    if let Ok(raw) = std::env::var("BUADIVE_VISION_MAX_TOKENS") {
        if let Ok(v) = raw.trim().parse::<u32>() {
            return v.clamp(256, 2048).to_string();
        }
    }
    if is_unified_vision {
        "768".into()
    } else {
        "1024".into()
    }
}

#[derive(Debug, Clone)]
pub struct RenderedQuestion {
    pub id: String,
    pub kind: String,
    pub labels: Vec<String>,
    pub suffix: String,
}

struct RunningOneJevServer {
    child: Child,
    port: u16,
    model_path: PathBuf,
    has_vision: bool,
    media_marker: String,
    backend: Option<ServerBackend>,
}

/// Compute backend the local `llama-server` actually loaded onto (parsed from its startup log).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerBackend {
    /// `vulkan` | `cuda` | `metal` | `cpu`.
    pub kind: String,
    pub offloaded_layers: Option<(u32, u32)>,
    pub device: String,
    /// True when GPU offload was requested (`-ngl > 0`) but the server fell back to CPU.
    pub cpu_fallback: bool,
    pub image_max_tokens: String,
}

/// Classifies the backend from `llama-server` startup stderr. Pure; unit-tested.
pub fn parse_backend_log(log: &str, requested_ngl: u32, image_max_tokens: &str) -> ServerBackend {
    let low = log.to_ascii_lowercase();
    let mut offloaded = None;
    let mut device = String::new();
    for line in log.lines() {
        let l = line.to_ascii_lowercase();
        if let Some(idx) = l.find("offloaded ") {
            let rest = &l[idx + 10..];
            let frac: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '/').collect();
            if let Some((a, b)) = frac.split_once('/') {
                if let (Ok(a), Ok(b)) = (a.parse(), b.parse()) {
                    offloaded = Some((a, b));
                }
            }
        }
        if device.is_empty()
            && (l.contains("ggml_vulkan: ") || l.contains("ggml_cuda_init") || l.contains("ggml_metal_init: ")
                || l.contains("using device") || l.contains("found 1 cuda") || l.contains("found 1 vulkan"))
        {
            device = line.trim().chars().take(160).collect();
        }
    }
    let gpu_kind = if low.contains("ggml_vulkan") {
        Some("vulkan")
    } else if low.contains("ggml_cuda_init") || low.contains("found 1 cuda") || low.contains("cuda devices") {
        Some("cuda")
    } else if low.contains("ggml_metal") {
        Some("metal")
    } else {
        None
    };
    // Device enumeration alone does not prove that layers were placed there.
    let kind = match offloaded {
        Some((0, _)) => "cpu",
        Some(_) => gpu_kind.unwrap_or("gpu"),
        None if requested_ngl == 0 => "cpu",
        None => "unknown",
    };
    ServerBackend {
        kind: kind.into(),
        offloaded_layers: offloaded,
        device,
        cpu_fallback: requested_ngl > 0 && kind == "cpu",
        image_max_tokens: image_max_tokens.into(),
    }
}

struct ForegroundBusyGuard(Arc<AtomicUsize>);

impl Drop for ForegroundBusyGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

/// Persistent warm loopback `llama-server` driver for `OmniJev/OneJev-0.8B`.
#[derive(Clone)]
pub struct OneJevClient {
    server: Arc<Mutex<Option<RunningOneJevServer>>>,
    attached: Arc<Mutex<Option<(u16, bool, String)>>>,
    http: reqwest::Client,
    foreground_busy: Arc<AtomicUsize>,
    background_busy: Arc<AtomicUsize>,
}

impl Default for OneJevClient {
    fn default() -> Self {
        Self::new()
    }
}

pub fn shared_onejev() -> &'static OneJevClient {
    static INSTANCE: OnceLock<OneJevClient> = OnceLock::new();
    INSTANCE.get_or_init(OneJevClient::new)
}

impl OneJevClient {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(12))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            server: Arc::new(Mutex::new(None)),
            attached: Arc::new(Mutex::new(None)),
            http,
            foreground_busy: Arc::new(AtomicUsize::new(0)),
            background_busy: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// True while a latency-critical foreground call (`infer_dom_ril`, `infer_vision_ril`,
    /// `infer_stream_ril`, or `decide`) is using the single-slot local `llama-server`.
    /// Background `[LIVE EYES]` polling checks this so it never starves foreground turns!
    pub fn is_foreground_busy(&self) -> bool {
        self.foreground_busy.load(Ordering::Acquire) > 0
    }

    /// True while a background `[LIVE EYES]` call is actively occupying the single-slot
    /// local `llama-server` — foreground `Local Reflex` checks this to bypass in 0 ms
    /// instead of queuing behind a 3s vision read and timing out!
    pub fn is_background_busy(&self) -> bool {
        self.background_busy.load(Ordering::Acquire) > 0
    }

    fn acquire_foreground(&self) -> ForegroundBusyGuard {
        self.foreground_busy.fetch_add(1, Ordering::AcqRel);
        ForegroundBusyGuard(Arc::clone(&self.foreground_busy))
    }

    fn acquire_background(&self) -> ForegroundBusyGuard {
        self.background_busy.fetch_add(1, Ordering::AcqRel);
        ForegroundBusyGuard(Arc::clone(&self.background_busy))
    }

    /// `BUADIVE_VISION_PORT` names a loopback server that something else keeps
    /// warm. It is used as is, with no model load and no process of our own.
    async fn attached(&self, port: u16) -> Result<(u16, bool, String)> {
        let mut cached = self.attached.lock().await;
        if let Some(found) = cached.as_ref().filter(|found| found.0 == port) {
            return Ok(found.clone());
        }
        let props: Value = self
            .http
            .get(format!("http://127.0.0.1:{port}/props"))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .with_context(|| format!("no llama-server on 127.0.0.1:{port} (BUADIVE_VISION_PORT)"))?
            .json()
            .await?;
        let marker = props["media_marker"].as_str().unwrap_or("<__media__>").to_string();
        let found = (port, props["modalities"]["vision"].as_bool().unwrap_or(true), marker);
        *cached = Some(found.clone());
        Ok(found)
    }

    async fn ensure_running(&self) -> Result<(u16, bool, String)> {
        if let Ok(raw) = std::env::var("BUADIVE_VISION_PORT") {
            let port = raw.trim().parse().context("BUADIVE_VISION_PORT is not a port number")?;
            return self.attached(port).await;
        }
        let status = discover_onejev();
        let model_path = status
            .model_path
            .ok_or_else(|| anyhow!("OneJev-0.8B GGUF not installed"))?;
        let exe = status
            .server_exe
            .ok_or_else(|| anyhow!("llama-server binary not found"))?;

        let mut guard = self.server.lock().await;
        if let Some(ref mut srv) = *guard {
            if srv.model_path == model_path && srv.child.try_wait().ok().flatten().is_none() {
                return Ok((srv.port, srv.has_vision, srv.media_marker.clone()));
            }
            let _ = srv.child.kill().await;
            *guard = None;
        }

        let port = pick_free_loopback_port()?;
        let threads = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(2, 8))
            .unwrap_or(4);
        let ngl = std::env::var("BUADIVE_LOCAL_NGL").unwrap_or_else(|_| "99".into());
        let max_img_tokens = vision_max_tokens_for(status.is_unified_vision);
        let max_img_tokens_log = max_img_tokens.clone();

        let mut args = vec![
            "-m".to_string(),
            model_path.to_string_lossy().into_owned(),
            "--host".into(),
            "127.0.0.1".into(),
            "--port".into(),
            port.to_string(),
            "--ctx-size".into(),
            "6144".into(),
            "--parallel".into(),
            "1".into(),
            "-fa".into(),
            "on".into(),
            "--threads".into(),
            threads.to_string(),
            "-ngl".into(),
            ngl,
            "-lv".into(),
            "4".into(),
            "--no-webui".into(),
        ];
        let has_vision = if let Some(ref mm) = status.mmproj_path {
            args.push("--mmproj".into());
            args.push(mm.to_string_lossy().into_owned());
            args.push("--image-min-tokens".into());
            args.push("64".into());
            args.push("--image-max-tokens".into());
            args.push(max_img_tokens.into());
            true
        } else {
            false
        };

        let mut cmd = Command::new(&exe);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);

        let mut child = cmd
            .spawn()
            .with_context(|| format!("failed to spawn {} for OneJev-0.8B", exe.display()))?;
        // This client lives in a static, so only the job object ends the server with us.
        buadive_core::process::kill_with_this_process(&child);
        // Drain continuously but only retain startup diagnostics in memory.
        let startup = Arc::new(Mutex::new(Some(String::new())));
        if let Some(stderr) = child.stderr.take() {
            let startup = startup.clone();
            tokio::spawn(async move {
                use tokio::io::{AsyncReadExt, BufReader};
                let mut pipe = BufReader::new(stderr);
                let mut buf = [0u8; 4096];
                while let Ok(n) = pipe.read(&mut buf).await {
                    if n == 0 { break; }
                    if let Some(log) = startup.lock().await.as_mut() {
                        if log.len() < 512 * 1024 {
                            log.push_str(&String::from_utf8_lossy(&buf[..n]));
                        }
                    }
                }
            });
        }
        *guard = Some(RunningOneJevServer {
            child,
            port,
            model_path,
            has_vision,
            media_marker: "<__media__>".into(),
            backend: None,
        });
        drop(guard);

        let props_url = format!("http://127.0.0.1:{port}/props");
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            if let Ok(r) = self.http.get(&props_url).send().await {
                if r.status().is_success() {
                    let props: Value = r.json().await.unwrap_or(Value::Null);
                    let marker = props
                        .get("media_marker")
                        .and_then(|v| v.as_str())
                        .unwrap_or("<__media__>")
                        .to_string();
                    // The startup log is flushed before /props answers; classify the real backend once.
                    let requested_ngl: u32 = std::env::var("BUADIVE_LOCAL_NGL")
                        .ok()
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(99);
                    let log = startup.lock().await.take().unwrap_or_default();
                    let backend = parse_backend_log(&log, requested_ngl, &max_img_tokens_log);
                    if backend.cpu_fallback {
                        tracing::warn!(?backend, "llama-server runs on CPU although GPU offload was requested; Live Eyes will be slow");
                    } else {
                        tracing::info!(?backend, "llama-server backend");
                    }
                    if let Some(ref mut srv) = *self.server.lock().await {
                        srv.media_marker = marker.clone();
                        srv.backend = Some(backend);
                    }
                    return Ok((port, has_vision, marker));
                }
            }
            tokio::time::sleep(Duration::from_millis(75)).await;
        }
        Err(anyhow!("local OneJev-0.8B llama-server did not become healthy in 12s"))
    }

    /// Evaluates a TypeSafe `/v1/systemone`-compatible `{state, questions}` payload locally
    /// using OneJev-0.8B's exact `qev-labels-v2` prompt + cached prefix + single-token logprobs.
    /// Returns the exact same `{"answers": {...}}` JSON structure expected by `jev.rs`.
    pub async fn decide(&self, request: &Value, png_base64: Option<&str>) -> Result<Value> {
        let _fg = self.acquire_foreground();
        let (port, has_vision, media_marker) = self.ensure_running().await?;
        if png_base64.is_some() && !has_vision {
            return Err(anyhow!("OneJev-0.8B vision projector (mmproj) not installed"));
        }

        let state_text = render_state(&request["state"], png_base64.is_some(), &media_marker);
        let questions_obj = request["questions"]
            .as_object()
            .ok_or_else(|| anyhow!("missing questions object"))?;
        let mut rendered = Vec::with_capacity(questions_obj.len());
        for (qid, qval) in questions_obj {
            rendered.push(render_question(qid, qval)?);
        }

        let prefix = build_prefix(&state_text);
        let url = format!("http://127.0.0.1:{port}/completion");

        // 1. Prefill shared `<state>` (and image if present) once into slot 0 KV cache!
        let prefill_prompt = make_prompt_field(&prefix, png_base64);
        let _ = self
            .http
            .post(&url)
            .json(&json!({
                "prompt": prefill_prompt,
                "n_predict": 0,
                "cache_prompt": true,
                "id_slot": 0
            }))
            .send()
            .await;

        // 2. Score each question branch reusing the cached state prefix (1 token, n_probs=64).
        let mut answers = serde_json::Map::new();
        for q in &rendered {
            let full_prompt_str = format!(
                "{prefix}{}<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n",
                q.suffix
            );
            let prompt_field = make_prompt_field(&full_prompt_str, png_base64);
            let resp = self
                .http
                .post(&url)
                .json(&json!({
                    "prompt": prompt_field,
                    "n_predict": 1,
                    "temperature": 0.0,
                    "cache_prompt": true,
                    "id_slot": 0,
                    "n_probs": 64
                }))
                .send()
                .await
                .context("OneJev /completion failed")?;
            if !resp.status().is_success() {
                let status = resp.status();
                let err_body = resp.text().await.unwrap_or_default();
                return Err(anyhow!("OneJev HTTP {status}: {err_body}"));
            }
            let payload: Value = resp.json().await?;
            let probs = extract_slot_probs(&payload, q.labels.len())
                .ok_or_else(|| anyhow!("OneJev missing completion_probabilities for {}", q.id))?;
            answers.insert(q.id.clone(), assemble_answer(&q.kind, &q.labels, &probs));
        }

        Ok(json!({ "answers": answers }))
    }

    /// Runs a 3-question visual post-action check on ONE screenshot in a single cached image pass:
    /// - `done`: did the user's requested action visibly succeed?
    /// - `loading`: is the app/page still loading or animating?
    /// - `blocker`: none | popup_modal | captcha | login_wall | error_dialog
    pub async fn verify_visual_outcome(
        &self,
        goal: &str,
        action_summary: &str,
        png_base64: &str,
    ) -> Result<VisualCheckResult> {
        let started = Instant::now();
        let req = json!({
            "state": {
                "goal": goal,
                "last_action": action_summary,
                "screen": "<image:1>"
            },
            "questions": {
                "done": {
                    "type": "noul",
                    "instructions": "Has the user's goal already visibly succeeded on this screen?"
                },
                "loading": {
                    "type": "noul",
                    "instructions": "Is the target page or app still visibly loading, buffering, or transitioning?"
                },
                "blocker": {
                    "type": "choice",
                    "instructions": "Is an unexpected obstacle blocking progress on this screen?",
                    "criteria": {
                        "none": "No unexpected obstacle; normal target UI is visible.",
                        "popup_modal": "A cookie banner, modal popup, permission dialog, or overlay blocks the target.",
                        "captcha": "A CAPTCHA, bot check, or human verification challenge is visible.",
                        "login_wall": "A sign-in, password, or 2FA wall blocks access.",
                        "error_dialog": "An error alert, crash dialog, or failure message is shown."
                    }
                }
            }
        });

        let out = self.decide(&req, Some(png_base64)).await?;
        let answers = &out["answers"];
        let done_prob = answers["done"]["noul"].as_f64().unwrap_or(0.0);
        let loading_prob = answers["loading"]["noul"].as_f64().unwrap_or(0.0);
        let blocker = answers["blocker"]["choice"]
            .as_str()
            .unwrap_or("none")
            .to_string();
        let blocker_confidence = answers["blocker"]["confidence"].as_f64().unwrap_or(0.0);
        Ok(VisualCheckResult {
            done_prob,
            loading_prob,
            blocker,
            blocker_confidence,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }

    /// Mode A (`Dive-Vision-0.8B`): zero-image UIA DOM -> RIL v2 desktop reflex on the shared server.
    pub async fn infer_dom_ril(
        &self,
        speech: &str,
        is_final: bool,
        hist: &[String],
        compact_dom: &str,
    ) -> Result<crate::local_reflex::LocalReflexReply> {
        let _fg = self.acquire_foreground();
        let (port, _, _) = self.ensure_running().await?;
        let started = Instant::now();
        let wc = speech.split_whitespace().count();
        let mode = if is_final {
            "final".to_string()
        } else {
            format!("partial,w={wc}")
        };
        let mut user = format!("SPEECH[{mode}]: \"{speech}\"\n");
        if !hist.is_empty() {
            let tail: Vec<&str> = hist.iter().rev().take(3).rev().map(String::as_str).collect();
            user.push_str(&format!("HIST: [{}]\n", tail.join("; ")));
        }
        user.push_str(compact_dom);
        let prompt = format!(
            "<|im_start|>system\n{}<|im_end|>\n\
             <|im_start|>user\n{user}<|im_end|>\n\
             <|im_start|>assistant\n<think>\n\n</think>\n«",
            crate::ril::DIVE_VISION_DOM_SYSTEM
        );
        let body = json!({
            "prompt": prompt,
            "n_predict": 48,
            "temperature": 0.0,
            "top_k": 1,
            "cache_prompt": true,
            "id_slot": 0,
            "grammar": crate::ril::REFLEX_RIL_GBNF.trim(),
            "stop": ["»", "<|im_end|>"]
        });
        self.post_ril_completion(port, body, started, None).await
    }

    /// Mode B (`Dive-Vision-0.8B`): single-frame visual pixel grounding (`click!x,y` / `annotate!x,y`)
    /// with automatic `0..1000` -> desktop pixel coordinate rescaling inside `target_rect`.
    pub async fn infer_vision_ril(
        &self,
        speech: &str,
        is_final: bool,
        img_base64: &str,
        target_rect: (i32, i32, i32, i32),
    ) -> Result<crate::local_reflex::LocalReflexReply> {
        let _fg = self.acquire_foreground();
        let (port, has_vision, media_marker) = self.ensure_running().await?;
        if !has_vision {
            return Err(anyhow!("Dive-Vision-0.8B mmproj not installed"));
        }
        let started = Instant::now();
        let wc = speech.split_whitespace().count();
        let mode = if is_final {
            "final".to_string()
        } else {
            format!("partial,w={wc}")
        };
        let prompt_str = format!(
            "<|im_start|>system\n{}<|im_end|>\n\
             <|im_start|>user\n{media_marker}\nSPEECH[{mode}]: \"{speech}\"<|im_end|>\n\
             <|im_start|>assistant\n<think>\n\n</think>\n«",
            crate::ril::DIVE_VISION_PIXEL_SYSTEM
        );
        let body = json!({
            "prompt": {
                "prompt_string": prompt_str,
                "multimodal_data": [img_base64]
            },
            "n_predict": 32,
            "temperature": 0.0,
            "top_k": 1,
            "cache_prompt": true,
            "id_slot": 0,
            "grammar": crate::ril::REFLEX_RIL_GBNF.trim(),
            "stop": ["»", "<|im_end|>"]
        });
        self.post_ril_completion(port, body, started, Some(target_rect)).await
    }

    /// Mode C (`Dive-Vision-0.8B`): 2-frame DXGI live motion/game stream control (`Frame 1 -> Frame 2`).
    pub async fn infer_stream_ril(
        &self,
        goal: &str,
        prev_img_base64: &str,
        curr_img_base64: &str,
        target_rect: (i32, i32, i32, i32),
    ) -> Result<crate::local_reflex::LocalReflexReply> {
        let _fg = self.acquire_foreground();
        let (port, has_vision, media_marker) = self.ensure_running().await?;
        if !has_vision {
            return Err(anyhow!("Dive-Vision-0.8B mmproj not installed"));
        }
        let started = Instant::now();
        let prompt_str = format!(
            "<|im_start|>system\n{}<|im_end|>\n\
             <|im_start|>user\n{media_marker}\n{media_marker}\nGOAL: \"{goal}\"<|im_end|>\n\
             <|im_start|>assistant\n<think>\n\n</think>\n«",
            crate::ril::DIVE_VISION_STREAM_SYSTEM
        );
        let body = json!({
            "prompt": {
                "prompt_string": prompt_str,
                "multimodal_data": [prev_img_base64, curr_img_base64]
            },
            "n_predict": 32,
            "temperature": 0.0,
            "top_k": 1,
            "cache_prompt": true,
            "id_slot": 0,
            "grammar": crate::ril::REFLEX_RIL_GBNF.trim(),
            "stop": ["»", "<|im_end|>"]
        });
        self.post_ril_completion(port, body, started, Some(target_rect)).await
    }

    /// Mode D (`Dive-Vision-0.8B` Continuous Eyes): one factual scene line (zero-think) from a
    /// live `480p` frame or changed region, offered to the main model as an untrusted hint.
    /// Full lines run about 45 tokens, so the model card's budget of 64 is used.
    pub async fn describe_screen_live(
        &self,
        win_title: &str,
        goal_hint: &str,
        img_base64: &str,
    ) -> Result<LiveVisualEyeSummary> {
        if self.is_foreground_busy() {
            return Err(anyhow!("background live eyes yielded to active foreground reflex"));
        }
        let _bg = self.acquire_background();
        let (port, has_vision, media_marker) = self.ensure_running().await?;
        if !has_vision {
            return Err(anyhow!("Dive-Vision-0.8B mmproj not installed"));
        }
        let started = Instant::now();
        let prompt_str = build_live_eyes_prompt(win_title, goal_hint, &media_marker);
        let body = json!({
            "prompt": {
                "prompt_string": prompt_str,
                "multimodal_data": [img_base64]
            },
            "n_predict": 64,
            "temperature": 0.0,
            "top_k": 1,
            "cache_prompt": true,
            "id_slot": 0,
            "stop": ["<|im_end|>", "\n\n"]
        });
        let resp = self
            .http
            .post(format!("http://127.0.0.1:{port}/completion"))
            .json(&body)
            .send()
            .await
            .context("Dive-Vision live eyes /completion failed")?;
        if !resp.status().is_success() {
            let status = resp.status();
            let err_body = resp.text().await.unwrap_or_default();
            return Err(anyhow!("Dive-Vision live eyes HTTP {status}: {err_body}"));
        }
        let val: Value = resp.json().await?;
        let raw = val
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let cut = val["stopped_limit"] == true || val["stop_type"] == "limit";
        let clean = sanitize_live_eye_summary(raw, goal_hint, cut);
        if clean.is_empty() {
            return Err(anyhow!("Dive-Vision live eyes returned empty summary"));
        }
        Ok(LiveVisualEyeSummary {
            summary: clean,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }

    /// Mode B Foveated Visual Hands helper: grounds a semantic visual target description to
    /// exact `(x, y)` coordinates strictly inside `target_rect`. Used both on coarse `480p`
    /// window frames and on Stage-2 1:1 native `448x448` zoom crops for sub-5px precision!
    pub async fn locate_visual_point(
        &self,
        target_desc: &str,
        img_base64: &str,
        target_rect: (i32, i32, i32, i32),
    ) -> Result<Option<((i32, i32), u64)>> {
        let query = format!("click {}", target_desc.trim());
        let reply = self
            .infer_vision_ril(&query, true, img_base64, target_rect)
            .await?;
        Ok(extract_located_point(&reply.decision, target_rect)
            .map(|pt| (pt, reply.elapsed_ms)))
    }

    /// Pre-warms the shared server and pins the DOM system prompt into KV cache slot 0
    /// so the very first voice/reflex turn avoids cold-load and system-prompt prefill latency.
    pub async fn warm_up(&self) -> Result<()> {
        let (port, _, _) = self.ensure_running().await?;
        let sys_prefix = format!(
            "<|im_start|>system\n{}<|im_end|>\n",
            crate::ril::DIVE_VISION_DOM_SYSTEM
        );
        let _ = self
            .http
            .post(format!("http://127.0.0.1:{port}/completion"))
            .json(&json!({
                "prompt": sys_prefix,
                "n_predict": 0,
                "cache_prompt": true,
                "id_slot": 0
            }))
            .send()
            .await;
        Ok(())
    }

    async fn post_ril_completion(
        &self,
        port: u16,
        body: Value,
        started: Instant,
        scale_rect: Option<(i32, i32, i32, i32)>,
    ) -> Result<crate::local_reflex::LocalReflexReply> {
        let resp = self
            .http
            .post(format!("http://127.0.0.1:{port}/completion"))
            .json(&body)
            .send()
            .await
            .context("Dive-Vision /completion failed")?;
        if !resp.status().is_success() {
            let status = resp.status();
            let err_body = resp.text().await.unwrap_or_default();
            return Err(anyhow!("Dive-Vision HTTP {status}: {err_body}"));
        }
        let val: Value = resp.json().await?;
        let content = val
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let raw_ril = if content.ends_with('»') {
            format!("«{content}")
        } else {
            format!("«{content}»")
        };
        let mut decision =
            crate::ril::parse_reflex_ril(&raw_ril).map_err(|e| anyhow!("invalid Dive-Vision RIL: {e}"))?;
        if let Some(rect) = scale_rect {
            crate::ril::scale_normalized_vision_decision(&mut decision, rect);
        }
        Ok(crate::local_reflex::LocalReflexReply {
            decision,
            raw_ril,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }

    /// Backend the running local server actually loaded onto (None before first start).
    pub async fn backend_info(&self) -> Option<ServerBackend> {
        self.server.lock().await.as_ref().and_then(|s| s.backend.clone())
    }

    pub async fn shutdown(&self) {
        if let Some(mut srv) = self.server.lock().await.take() {
            let _ = srv.child.kill().await;
        }
    }
}

fn pick_free_loopback_port() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

const LIVE_EYES_SYSTEM_PROMPT: &str = "You are BUA Dive's fast local visual observer. \
Describe the live desktop screen in ONE concise factual line (<=35 words, no markdown, no reasoning): \
VIEW: <active page/app/view> | VISIBLE: <key visual controls, overlays, modals, canvases, or badges> | STATE: <ready|loading|popup|blocked>.";

pub(crate) fn build_live_eyes_prompt(win_title: &str, goal_hint: &str, media_marker: &str) -> String {
    let short_win: String = win_title.trim().chars().take(64).collect();
    let short_goal: String = goal_hint.trim().chars().take(80).collect();
    format!(
        "<|im_start|>system\n{LIVE_EYES_SYSTEM_PROMPT}<|im_end|>\n\
         <|im_start|>user\n{media_marker}\nWIN: \"{short_win}\"\nGOAL: \"{short_goal}\"<|im_end|>\n\
         <|im_start|>assistant\n<think>\n\n</think>\n"
    )
}

fn lowercase_words(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Cleans a `VIEW | VISIBLE | STATE` line. When generation stopped at the token
/// limit the last field is unfinished and could invert a claim, so only the
/// `VISIBLE` items completed before the cut survive from it. Items that read the
/// goal back (five words or more of it) are dropped, as the planner would take
/// them for text on the screen.
fn sanitize_live_eye_summary(raw: &str, goal: &str, cut: bool) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.starts_with('«') {
        return String::new();
    }
    let goal = format!(" {}", lowercase_words(goal));
    let mut fields: Vec<&str> = collapsed.split('|').map(str::trim).collect();
    let unfinished = if cut { fields.pop() } else { None };
    let mut kept = Vec::new();
    for (field, partial) in fields
        .into_iter()
        .map(|field| (field, false))
        .chain(unfinished.map(|field| (field, true)))
    {
        let Some(list) = field.strip_prefix("VISIBLE:") else {
            if !partial && !field.is_empty() {
                kept.push(field.to_string());
            }
            continue;
        };
        let mut items: Vec<&str> = list.split(", ").collect();
        if partial {
            items.pop();
        }
        let mut seen = std::collections::HashSet::new();
        items.retain_mut(|item| {
            *item = item.trim().trim_end_matches(',');
            let words = lowercase_words(item);
            let echo = words.split(' ').count() >= 5 && goal.contains(&format!(" {words}"));
            !item.is_empty() && !echo && seen.insert(item.to_lowercase())
        });
        if !items.is_empty() {
            kept.push(format!("VISIBLE: {}", items.join(", ")));
        }
    }
    kept.join(" | ").chars().take(320).collect()
}

pub(crate) fn extract_located_point(
    decision: &crate::ril::ReflexDecision,
    rect: (i32, i32, i32, i32),
) -> Option<(i32, i32)> {
    let (l, t, r, b) = rect;
    let extract_xy = |args: &Value| -> Option<(i32, i32)> {
        let x = args.get("x").and_then(Value::as_i64)? as i32;
        let y = args.get("y").and_then(Value::as_i64)? as i32;
        (x >= l && x <= r && y >= t && y <= b).then_some((x, y))
    };
    match decision {
        crate::ril::ReflexDecision::Actions { steps, .. } => steps.iter().find_map(|s| {
            if matches!(s.step.tool.as_str(), "click" | "annotate_screen") {
                extract_xy(&s.step.args)
            } else {
                None
            }
        }),
        crate::ril::ReflexDecision::Confirm(sa) => extract_xy(&sa.step.args),
        _ => None,
    }
}

fn make_prompt_field(prompt_str: &str, png_base64: Option<&str>) -> Value {
    match png_base64 {
        Some(b64) => json!({
            "prompt_string": prompt_str,
            "multimodal_data": [b64]
        }),
        None => Value::String(prompt_str.to_string()),
    }
}

pub fn render_state(state: &Value, has_image: bool, media_marker: &str) -> String {
    let mut s = match state {
        Value::Null => String::new(),
        Value::String(txt) => txt.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    };
    if has_image {
        // llama-server replaces its per-process `media_marker` nonce with Qwen3.5 vision tokens via mmproj
        if s.contains("<image:1>") {
            s = s.replace("<image:1>", media_marker);
        } else {
            s = format!("{media_marker}\n{s}");
        }
    }
    s
}

pub fn build_prefix(state_text: &str) -> String {
    format!(
        "<|im_start|>system\n{SYSTEM_PROMPT}<|im_end|>\n\
         <|im_start|>user\n<state>\n{state_text}\n</state>\n\n"
    )
}

pub fn render_question(qid: &str, q: &Value) -> Result<RenderedQuestion> {
    let kind = q["type"].as_str().unwrap_or("choice").to_string();
    let mut labels = Vec::new();
    let mut lines = Vec::new();
    let (header, instructions) = match kind.as_str() {
        "noul" => {
            let instr = q["instructions"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Is the statement true, or is the answer to the question yes?");
            let t = q["criteria"]["true"]
                .as_str()
                .unwrap_or("the statement is true / the answer is yes");
            let f = q["criteria"]["false"]
                .as_str()
                .unwrap_or("the statement is false / the answer is no");
            labels.push("yes".to_string());
            labels.push("no".to_string());
            lines.push(format!("A. yes: {t}"));
            lines.push(format!("B. no: {f}"));
            ("Question:", instr)
        }
        "score" => {
            let instr = q["instructions"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Which level describes the state?");
            let arr = q["criteria"]
                .as_array()
                .ok_or_else(|| anyhow!("score question {qid} requires criteria array"))?;
            for (i, item) in arr.iter().take(LETTERS.len()).enumerate() {
                labels.push(i.to_string());
                let desc = item.as_str().map(str::to_string).unwrap_or_else(|| item.to_string());
                lines.push(format!("{}. level {i}: {desc}", LETTERS[i]));
            }
            ("Rate the state:", instr)
        }
        _ => {
            let instr = q["instructions"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Which option applies to the state?");
            let obj = q["criteria"]
                .as_object()
                .ok_or_else(|| anyhow!("choice question {qid} requires criteria object"))?;
            for (i, (k, v)) in obj.iter().take(LETTERS.len()).enumerate() {
                labels.push(k.clone());
                let desc = v.as_str().map(str::trim).unwrap_or("");
                if desc.is_empty() {
                    lines.push(format!("{}. {k}", LETTERS[i]));
                } else {
                    lines.push(format!("{}. {k}: {desc}", LETTERS[i]));
                }
            }
            ("Question:", instr)
        }
    };

    if labels.is_empty() {
        return Err(anyhow!("question {qid} has no options"));
    }
    let letters_list = LETTERS[..labels.len()].join(", ");
    let suffix = format!(
        "{header} {instructions}\n\nOptions:\n{}\n\nAnswer with one letter: {letters_list}.",
        lines.join("\n")
    );
    Ok(RenderedQuestion {
        id: qid.to_string(),
        kind,
        labels,
        suffix,
    })
}

/// Extracts normalized probabilities over slot letters `A, B, ...` from llama-server's
/// `completion_probabilities[0].top_logprobs` (matching TypeSafe / OneJev readout).
pub fn extract_slot_probs(payload: &Value, n_slots: usize) -> Option<Vec<f64>> {
    let first = payload.get("completion_probabilities")?.as_array()?.first()?;
    let top = first.get("top_logprobs")?.as_array()?;
    let mut best_lp: HashMap<&str, f64> = HashMap::new();
    for entry in top {
        let tok = entry.get("token").and_then(|v| v.as_str())?.trim();
        let lp = entry.get("logprob").and_then(|v| v.as_f64())?;
        for &letter in &LETTERS[..n_slots.min(LETTERS.len())] {
            if tok == letter {
                best_lp
                    .entry(letter)
                    .and_modify(|cur| {
                        if lp > *cur {
                            *cur = lp;
                        }
                    })
                    .or_insert(lp);
            }
        }
    }
    if best_lp.is_empty() {
        return None;
    }
    let min_seen = best_lp
        .values()
        .copied()
        .fold(f64::INFINITY, f64::min)
        .min(-20.0);
    let logprobs: Vec<f64> = LETTERS[..n_slots.min(LETTERS.len())]
        .iter()
        .map(|l| *best_lp.get(l).unwrap_or(&(min_seen - 12.0)))
        .collect();
    let max_lp = logprobs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let exps: Vec<f64> = logprobs.iter().map(|lp| (lp - max_lp).exp()).collect();
    let sum: f64 = exps.iter().sum();
    if sum <= 0.0 {
        return None;
    }
    Some(exps.into_iter().map(|e| e / sum).collect())
}

pub fn choice_confidence(probs: &[f64]) -> f64 {
    if probs.len() <= 1 {
        return 1.0;
    }
    let uniform = 1.0 / probs.len() as f64;
    let peak = probs.iter().copied().fold(0.0_f64, f64::max);
    ((peak - uniform) / (1.0 - uniform)).clamp(0.0, 1.0)
}

pub fn assemble_answer(kind: &str, labels: &[String], probs: &[f64]) -> Value {
    match kind {
        "noul" => {
            let p_yes = probs.first().copied().unwrap_or(0.0).clamp(0.0, 1.0);
            json!({
                "type": "noul",
                "noul": (p_yes * 1e6).round() / 1e6
            })
        }
        "score" => {
            let expected: f64 = probs
                .iter()
                .enumerate()
                .map(|(i, p)| i as f64 * p)
                .sum();
            let mut prob_map = serde_json::Map::new();
            for (l, p) in labels.iter().zip(probs) {
                prob_map.insert(l.clone(), json!((p * 1e6).round() / 1e6));
            }
            json!({
                "type": "score",
                "score": (expected * 1e6).round() / 1e6,
                "probabilities": prob_map,
                "confidence": (choice_confidence(probs) * 1e6).round() / 1e6
            })
        }
        _ => {
            let (best_idx, _) = probs
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap_or((0, &0.0));
            let choice = labels.get(best_idx).cloned().unwrap_or_default();
            let mut prob_map = serde_json::Map::new();
            for (l, p) in labels.iter().zip(probs) {
                prob_map.insert(l.clone(), json!((p * 1e6).round() / 1e6));
            }
            json!({
                "type": "choice",
                "choice": choice,
                "probabilities": prob_map,
                "confidence": (choice_confidence(probs) * 1e6).round() / 1e6
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_log_distinguishes_gpu_offload_from_cpu_fallback() {
        let vk = "ggml_vulkan: Found 1 Vulkan devices:\nggml_vulkan: 0 = AMD Radeon\nload_tensors: offloaded 25/25 layers to GPU";
        let b = parse_backend_log(vk, 99, "768");
        assert_eq!(b.kind, "vulkan");
        assert_eq!(b.offloaded_layers, Some((25, 25)));
        assert!(!b.cpu_fallback);
        assert!(b.device.contains("ggml_vulkan"));

        let cuda = "ggml_cuda_init: found 1 CUDA devices:\nload_tensors: offloaded 33/33 layers to GPU";
        assert_eq!(parse_backend_log(cuda, 99, "768").kind, "cuda");

        // Vulkan DLL loaded but zero layers offloaded is a CPU run.
        let zero = "ggml_vulkan: Found 1 Vulkan devices:\nload_tensors: offloaded 0/25 layers to GPU";
        let b = parse_backend_log(zero, 99, "768");
        assert_eq!(b.kind, "cpu");
        assert!(b.cpu_fallback);

        let cpu = "load_tensors: CPU_Mapped model buffer size = 500 MiB";
        let b = parse_backend_log(cpu, 99, "768");
        assert_eq!(b.kind, "unknown");
        assert!(!b.cpu_fallback);
        for log in ["", "ggml_vulkan: Found 1 Vulkan devices:"] {
            assert_eq!(parse_backend_log(log, 99, "384").kind, "unknown");
        }
        // Explicit -ngl 0 is not a fallback.
        assert!(!parse_backend_log(cpu, 0, "768").cpu_fallback);
    }

    #[test]
    fn renders_qev_v2_prompt_and_replaces_image_tag_for_llama_server() {
        let st = render_state(&json!({"goal": "click save", "screen": "<image:1>"}), true, "<__media_test__>");
        assert!(st.contains("<__media_test__>"));
        assert!(!st.contains("<image:1>"));

        let q = render_question(
            "done",
            &json!({"type": "noul", "instructions": "Did it succeed?"}),
        )
        .unwrap();
        assert_eq!(q.labels, vec!["yes", "no"]);
        assert!(q.suffix.contains("A. yes:"));
        assert!(q.suffix.contains("Answer with one letter: A, B."));
    }

    #[test]
    fn extracts_normalized_slot_probabilities_and_confidence() {
        let payload = json!({
            "completion_probabilities": [{
                "top_logprobs": [
                    {"token": "A", "logprob": -0.02},
                    {"token": "B", "logprob": -4.00},
                    {"token": "C", "logprob": -8.00}
                ]
            }]
        });
        let probs = extract_slot_probs(&payload, 2).expect("slot probs");
        assert_eq!(probs.len(), 2);
        assert!(probs[0] > 0.98);
        assert!((probs[0] + probs[1] - 1.0).abs() < 1e-6);

        let ans = assemble_answer("choice", &["aside".into(), "other".into()], &probs);
        assert_eq!(ans["choice"], "aside");
        assert!(ans["confidence"].as_f64().unwrap() > 0.95);
    }

    #[test]
    fn live_eyes_line_keeps_finished_items_and_drops_the_goal_read_back() {
        let goal = "Once each window shows Open, give it an automatic bypass for Night.";
        let cut = "VIEW: Alarm | VISIBLE: Siren, Open, Once each window shows Open, Garage Do";
        assert_eq!(
            sanitize_live_eye_summary(cut, goal, true),
            "VIEW: Alarm | VISIBLE: Siren, Open"
        );
        assert_eq!(
            sanitize_live_eye_summary("VIEW: Alarm | VISIBLE: Siren | STATE: read", goal, true),
            "VIEW: Alarm | VISIBLE: Siren"
        );
        // Short screen text that also appears in the goal stays.
        let rush = "If someone gives away the shortcut after the rail bridge, take down the reveal.";
        let line = "VIEW: Chat | VISIBLE: After the rail bridge, 72, If someone gives away the shortcut, , 72, | STATE: ready";
        assert_eq!(
            sanitize_live_eye_summary(line, rush, false),
            "VIEW: Chat | VISIBLE: After the rail bridge, 72 | STATE: ready"
        );
    }

    #[test]
    fn dive_vision_uses_high_res_token_budget_and_extracts_bounded_visual_points() {
        assert_eq!(vision_max_tokens_for(true), "768");
        assert_eq!(vision_max_tokens_for(false), "1024");
        let p = build_live_eyes_prompt("GitHub - BUADive", "highlight stars", "<__media__>");
        assert!(p.contains("<__media__>") && p.ends_with("<think>\n\n</think>\n"));
        let mut d = crate::ril::parse_reflex_ril("«click!500,250»").unwrap();
        crate::ril::scale_normalized_vision_decision(&mut d, (100, 200, 1100, 1200));
        assert_eq!(extract_located_point(&d, (100, 200, 1100, 1200)), Some((600, 450)));
        assert_eq!(extract_located_point(&d, (0, 0, 100, 100)), None);
    }

    #[test]
    fn foreground_busy_guard_sets_and_releases_cleanly() {
        let client = OneJevClient::new();
        assert!(!client.is_foreground_busy());
        {
            let _g1 = client.acquire_foreground();
            assert!(client.is_foreground_busy());
            {
                let _g2 = client.acquire_foreground();
                assert!(client.is_foreground_busy());
            }
            assert!(client.is_foreground_busy());
        }
        assert!(!client.is_foreground_busy());
        assert!(!client.is_background_busy());
        {
            let _bg = client.acquire_background();
            assert!(client.is_background_busy());
        }
        assert!(!client.is_background_busy());
    }

    #[test]
    fn discover_dive_vision_distinguishes_legacy_v1_from_current_v2_5() {
        let dir = std::env::temp_dir().join(format!("buadive-vision-ver-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Empty dir -> not installed, no update prompt.
        let empty = discover_dive_vision_in(Some(&dir), None, None);
        assert!(!empty.is_installed());
        assert!(!empty.needs_update);
        assert_eq!(empty.installed_version, None);

        // Legacy v1 files -> still works, but flags `needs_update = true` and `v1`!
        std::fs::write(dir.join(DIVE_VISION_LEGACY_MODEL_FILE), b"v1-model").unwrap();
        std::fs::write(dir.join(DIVE_VISION_LEGACY_MMPROJ_FILE), b"v1-mmproj").unwrap();
        let legacy = discover_dive_vision_in(Some(&dir), None, None);
        assert!(legacy.is_installed());
        assert!(legacy.needs_update);
        assert!(!legacy.is_current());
        assert_eq!(legacy.installed_version, Some("v1"));
        assert!(legacy.summary().contains("Update available") && legacy.summary().contains(DIVE_VISION_VERSION));

        // Versioned v2.5 files -> preferred over legacy and `needs_update = false`!
        std::fs::write(dir.join(DIVE_VISION_MODEL_FILE), b"v25-model").unwrap();
        std::fs::write(dir.join(DIVE_VISION_MMPROJ_FILE), b"v25-mmproj").unwrap();
        let current = discover_dive_vision_in(Some(&dir), None, None);
        assert!(current.is_installed());
        assert!(!current.needs_update);
        assert!(current.is_current());
        assert_eq!(current.installed_version, Some(DIVE_VISION_VERSION));
        assert!(current.model_path.as_ref().unwrap().ends_with(DIVE_VISION_MODEL_FILE));
        assert!(current.mmproj_path.as_ref().unwrap().ends_with(DIVE_VISION_MMPROJ_FILE));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
