//! Dive 5 Phase D5.3+ — Continuous Background Observation Ring & Real-Time `Dive-Vision` Eyes.
//!
//! Keeps BOTH the freshest event-driven UIA/AT-SPI snapshot AND a real-time local `Dive-Vision-0.8B`
//! visual scene summary cached in memory while an agent task is active (or mic is listening), so
//! post-action turns and ANY main cloud LLM see live visual context in `0 ms` with **zero idle
//! CPU/GPU spin** (pure `watch::Receiver::changed()` / `tokio::sync::Notify` wakeups).
//!
//! Freshness rules (general, not task specific):
//! * Eyes frames are captured at a reduced resolution (fewer vision tokens → faster prefill).
//! * An observation is only handed to the planner while younger than [`eyes_max_age`] and while
//!   the goal / focused window / page route are the same as when the frame was captured.
//! * The observer also fires on pixel deltas when the UIA tree is static (canvas-like scenes) and
//!   keeps working when the run is pinned to a specific window.

use crate::stream_shadow::{self, ShotFrame};
use buadive_uia::{UiSnapshot, UiaChangeSignal, UiaEngine};
use parking_lot::{Mutex, RwLock};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Eyes older than this are dropped instead of being injected into the planner prompt.
pub const DEFAULT_EYES_MAX_AGE_MS: u64 = 1500;
/// An older read is still used while the window looks exactly as it did.
const EYES_UNCHANGED_MAX_AGE: Duration = Duration::from_secs(10);

pub fn eyes_max_age() -> Duration {
    let ms = std::env::var("BUADIVE_LIVE_EYES_MAX_AGE_MS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_EYES_MAX_AGE_MS);
    Duration::from_millis(ms.clamp(200, 10_000))
}

/// Supply a near-training-width image (854 px at 16:9) for small UI details.
/// Lower capture sizes remain available on slower machines.
pub fn live_eyes_resolution() -> buadive_cursor::ScreenResolution {
    match std::env::var("BUADIVE_LIVE_EYES_RES").ok().as_deref().map(str::trim) {
        Some("240p") => buadive_cursor::ScreenResolution::P240,
        Some("360p") => buadive_cursor::ScreenResolution::P360,
        _ => buadive_cursor::ScreenResolution::P480,
    }
}

/// Focus the local reader on a compact visual change. Preserve a full window
/// for scene transitions, distant changes and two-frame shadow predictions.
fn detail_region(
    delta: &buadive_cursor::cv_watch::FrameDelta,
    bounds: (i32, i32, i32, i32),
) -> Option<(i32, i32, i32, i32)> {
    if delta.is_widespread() || delta.changed_tiles == 0 {
        return None;
    }
    let pad = (bounds.3 / 24).clamp(24, 96);
    let rect = delta.dirty_bbox_screen(bounds, pad, None)?;
    let area = |w: i32, h: i32| i64::from(w) * i64::from(h);
    (area(rect.2, rect.3) * 2 <= area(bounds.2, bounds.3)).then_some(rect)
}

#[derive(Debug, Clone)]
pub struct LiveVisualEyes {
    pub hwnd: isize,
    pub win_title: String,
    pub summary: String,
    pub infer_ms: u64,
    /// Instant the source frame was captured (age is measured from here).
    pub captured_at: Instant,
    /// Goal/focus epoch when the frame was captured.
    pub epoch: u64,
    /// Downscaled copy of the source frame, to tell whether the screen moved since.
    pub source: Option<buadive_cursor::cv_watch::LumaFrame>,
}

/// Why an observation was (not) handed to the planner.
#[derive(Debug, Clone)]
pub enum EyesVerdict {
    Fresh(LiveVisualEyes),
    None,
    Stale { age_ms: u64 },
    EpochChanged,
    WindowChanged,
}

/// Percentile snapshot of Live Eyes timing (for smoke tests and observability).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EyesStats {
    pub samples: usize,
    pub infer_p50_ms: u64,
    pub infer_p95_ms: u64,
    pub age_p50_ms: u64,
    pub age_p95_ms: u64,
    pub injected: u64,
    pub dropped_stale: u64,
    pub dropped_context: u64,
}

#[derive(Default)]
struct StatsInner {
    infer: Vec<u64>,
    age: Vec<u64>,
    injected: u64,
    dropped_stale: u64,
    dropped_context: u64,
}

fn stats() -> &'static Mutex<StatsInner> {
    static S: OnceLock<Mutex<StatsInner>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(StatsInner::default()))
}

pub fn percentile(values: &[u64], p: f64) -> u64 {
    if values.is_empty() {
        return 0;
    }
    let mut v = values.to_vec();
    v.sort_unstable();
    let rank = ((p / 100.0) * v.len() as f64).ceil() as usize;
    v[rank.clamp(1, v.len()) - 1]
}

pub fn eyes_stats() -> EyesStats {
    let s = stats().lock();
    EyesStats {
        samples: s.infer.len(),
        infer_p50_ms: percentile(&s.infer, 50.0),
        infer_p95_ms: percentile(&s.infer, 95.0),
        age_p50_ms: percentile(&s.age, 50.0),
        age_p95_ms: percentile(&s.age, 95.0),
        injected: s.injected,
        dropped_stale: s.dropped_stale,
        dropped_context: s.dropped_context,
    }
}

pub fn reset_eyes_stats() {
    *stats().lock() = StatsInner::default();
}

fn note_ready(eyes: &LiveVisualEyes) {
    tracing::info!(
        infer_ms = eyes.infer_ms,
        ready_age_ms = eyes.captured_at.elapsed().as_millis() as u64,
        "Live Eyes inference completed"
    );
    let mut s = stats().lock();
    s.infer.push(eyes.infer_ms);
    s.age.push(eyes.captured_at.elapsed().as_millis() as u64);
    if s.infer.len() > 512 {
        s.infer.remove(0);
        s.age.remove(0);
    }
}

#[derive(Clone)]
pub struct ObservationRing {
    /// Latest bound snapshot (its `eN` element IDs are valid in `UiaEngine`).
    latest: Arc<RwLock<Option<(Instant, UiSnapshot)>>>,
    /// Latest read-only event-driven snapshot (never overwrites `UiaEngine`'s `eN` map).
    latest_observed: Arc<RwLock<Option<(Instant, UiSnapshot)>>>,
    /// Latest continuous local `Dive-Vision-0.8B` visual observation for the foreground window.
    latest_eyes: Arc<RwLock<Option<LiveVisualEyes>>>,
    active: Arc<AtomicBool>,
    visual_enabled: Arc<AtomicBool>,
    visual_spawned: Arc<AtomicBool>,
    goal_hint: Arc<RwLock<String>>,
    wake_visual: Arc<tokio::sync::Notify>,
    /// Bumped whenever the goal, focused window or page route changes: older frames are void.
    epoch: Arc<AtomicU64>,
    /// Window the run is pinned to (`-1` = follow the foreground window).
    target_hwnd: Arc<AtomicI64>,
}

impl Default for ObservationRing {
    fn default() -> Self {
        Self {
            latest: Arc::new(RwLock::new(None)),
            latest_observed: Arc::new(RwLock::new(None)),
            latest_eyes: Arc::new(RwLock::new(None)),
            active: Arc::new(AtomicBool::new(false)),
            visual_enabled: Arc::new(AtomicBool::new(false)),
            visual_spawned: Arc::new(AtomicBool::new(false)),
            goal_hint: Arc::new(RwLock::new(String::new())),
            wake_visual: Arc::new(tokio::sync::Notify::new()),
            epoch: Arc::new(AtomicU64::new(1)),
            target_hwnd: Arc::new(AtomicI64::new(-1)),
        }
    }
}

fn screen_unchanged(eyes: &LiveVisualEyes) -> bool {
    eyes.source.as_ref().is_some_and(|then| {
        buadive_cursor::cv_watch::capture_cv_frame(Some(eyes.hwnd))
            .is_ok_and(|now| now.bounds == then.bounds && !then.diff(&now).is_visual_change())
    })
}

fn identity(snap: &UiSnapshot) -> (isize, &str) {
    (snap.window.hwnd, snap.window.title.as_str())
}

impl ObservationRing {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// Invalidates every earlier visual observation (goal, focus or route changed).
    pub fn bump_epoch(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }

    fn note_identity_change(&self, snap: &UiSnapshot) {
        let prev = self.latest_observed.read();
        if let Some((_, old)) = prev.as_ref() {
            if identity(old) != identity(snap) {
                self.bump_epoch();
            }
        }
    }

    /// Records a newly captured bound snapshot from an execution or foreground scan.
    pub fn record(&self, snap: UiSnapshot) {
        let now = Instant::now();
        self.note_identity_change(&snap);
        *self.latest_observed.write() = Some((now, snap.clone()));
        *self.latest.write() = Some((now, snap));
    }

    /// Records a read-only background observation without replacing bound `eN` snapshots.
    pub fn record_observed(&self, snap: UiSnapshot) {
        self.note_identity_change(&snap);
        *self.latest_observed.write() = Some((Instant::now(), snap));
    }

    /// Records a fresh local `Dive-Vision-0.8B` continuous visual scene summary.
    pub fn record_visual_eyes(&self, eyes: LiveVisualEyes) {
        note_ready(&eyes);
        *self.latest_eyes.write() = Some(eyes);
    }

    /// Returns a cached bound snapshot if it is strictly newer than `max_age` (`0 ms` fast path!).
    pub fn fresh(&self, max_age: Duration) -> Option<UiSnapshot> {
        let guard = self.latest.read();
        let (ts, snap) = guard.as_ref()?;
        if ts.elapsed() <= max_age {
            Some(snap.clone())
        } else {
            None
        }
    }

    /// Returns the newest read-only observed snapshot within `max_age`.
    pub fn fresh_observed(&self, max_age: Duration) -> Option<UiSnapshot> {
        let guard = self.latest_observed.read();
        let (ts, snap) = guard.as_ref()?;
        if ts.elapsed() <= max_age {
            Some(snap.clone())
        } else {
            None
        }
    }

    /// Classifies the cached observation for `hwnd` without touching counters.
    pub fn eyes_verdict(&self, hwnd: isize, max_age: Duration) -> EyesVerdict {
        let guard = self.latest_eyes.read();
        let Some(eyes) = guard.as_ref() else {
            return EyesVerdict::None;
        };
        if eyes.epoch != self.epoch() {
            return EyesVerdict::EpochChanged;
        }
        if hwnd != 0 && eyes.hwnd != 0 && eyes.hwnd != hwnd {
            return EyesVerdict::WindowChanged;
        }
        let age = eyes.captured_at.elapsed();
        if age > max_age {
            return EyesVerdict::Stale { age_ms: age.as_millis() as u64 };
        }
        EyesVerdict::Fresh(eyes.clone())
    }

    /// Returns the latest local `Dive-Vision` scene summary if fresh, same-context and matching `hwnd`.
    pub fn fresh_visual_eyes(&self, hwnd: isize, max_age: Duration) -> Option<LiveVisualEyes> {
        match self.eyes_verdict(hwnd, max_age) {
            EyesVerdict::Fresh(e) => Some(e),
            _ => None,
        }
    }

    /// Prompt-injection entry point: applies the freshness threshold, counts the outcome and
    /// explains drops so the trace shows *why* nothing was injected.
    pub fn eyes_for_prompt(&self, hwnd: isize) -> EyesVerdict {
        let mut verdict = self.eyes_verdict(hwnd, eyes_max_age());
        // A slow GPU reads frames slower than the age limit; keep a read the screen still matches.
        if matches!(verdict, EyesVerdict::Stale { .. }) {
            if let Some(eyes) = self.fresh_visual_eyes(hwnd, EYES_UNCHANGED_MAX_AGE).filter(screen_unchanged) {
                verdict = EyesVerdict::Fresh(eyes);
            }
        }
        let verdict = match verdict {
            EyesVerdict::Fresh(e) if hwnd == 0 || e.hwnd == 0 => EyesVerdict::WindowChanged,
            other => other,
        };
        let mut s = stats().lock();
        match &verdict {
            EyesVerdict::Fresh(_) => s.injected += 1,
            EyesVerdict::Stale { .. } => s.dropped_stale += 1,
            EyesVerdict::EpochChanged | EyesVerdict::WindowChanged => s.dropped_context += 1,
            EyesVerdict::None => {}
        }
        verdict
    }

    /// Marks whether an active desktop task is running (pauses background captures when idle = 0% CPU).
    pub fn set_active(&self, on: bool) {
        self.active.store(on, Ordering::SeqCst);
        if on {
            self.wake_visual.notify_one();
        } else {
            self.visual_enabled.store(false, Ordering::SeqCst);
        }
    }

    /// Pins the observer to one window (`None` follows the foreground window again).
    pub fn set_target_hwnd(&self, hwnd: Option<isize>) {
        self.target_hwnd.store(hwnd.map_or(-1, |h| h as i64), Ordering::SeqCst);
    }

    fn target(&self) -> Option<isize> {
        let v = self.target_hwnd.load(Ordering::Acquire);
        (v >= 0).then_some(v as isize)
    }

    /// Enables or disables the continuous background `Dive-Vision` Eyes stream for the active task.
    pub fn set_visual_eyes_active(&self, enabled: bool, goal: &str) {
        self.update_visual_goal(goal);
        self.visual_enabled.store(enabled, Ordering::SeqCst);
        if enabled {
            self.ensure_visual_eyes_stream();
            self.wake_visual.notify_one();
        }
    }

    pub fn update_visual_goal(&self, goal: &str) {
        if !goal.trim().is_empty() {
            let new_goal = goal.trim().to_owned();
            let mut slot = self.goal_hint.write();
            if *slot != new_goal {
                *slot = new_goal;
                drop(slot);
                self.bump_epoch();
            }
        }
    }

    /// Spawns a single zero-idle-spin background visual stream that watches Luma tile diffs while
    /// a task is active and feeds frames to local `Dive-Vision-0.8B` only when pixels meaningfully
    /// change, even when the UIA tree is static (Skydive-style concurrent perception).
    pub fn ensure_visual_eyes_stream(&self) {
        if self.visual_spawned.swap(true, Ordering::SeqCst) {
            return;
        }
        let ring = self.clone();
        tokio::spawn(async move {
            let mut last_luma: Option<buadive_cursor::cv_watch::LumaFrame> = None;
            let mut last_infer_at: Option<Instant> = None;
            let mut last_epoch = None;
            let mut prev_frame: Option<ShotFrame> = None;
            let mut pending_effect: Option<(stream_shadow::ShadowRecord, buadive_cursor::cv_watch::LumaFrame, Instant)> =
                None;
            loop {
                if !ring.active.load(Ordering::Acquire) || !ring.visual_enabled.load(Ordering::Acquire) {
                    last_luma = None;
                    prev_frame = None;
                    if let Some((rec, _, _)) = pending_effect.take() {
                        stream_shadow::commit(rec);
                    }
                    ring.wake_visual.notified().await;
                    continue;
                }
                if !buadive_providers::discover_dive_vision().has_vision() {
                    ring.visual_enabled.store(false, Ordering::SeqCst);
                    continue;
                }
                let target = ring.target();
                let luma_res = tokio::task::spawn_blocking(move || {
                    buadive_cursor::cv_watch::capture_cv_frame(target)
                })
                .await
                .ok()
                .and_then(Result::ok);

                if let Some(curr) = luma_res.filter(|f| f.hwnd != 0 && target.is_none_or(|w| w == f.hwnd)) {
                    // Close the loop on the previous shadow prediction: what changed on screen?
                    if let Some((_, base, at)) = pending_effect.as_ref() {
                        if at.elapsed() >= Duration::from_millis(250) {
                            let effect = stream_shadow::describe_effect(&base.diff(&curr));
                            if let Some((mut rec, _, _)) = pending_effect.take() {
                                rec.visible_effect = Some(effect);
                                stream_shadow::commit(rec);
                            }
                        }
                    }
                    let epoch = ring.epoch();
                    let delta = last_luma.as_ref()
                        .filter(|prev| prev.bounds == curr.bounds && last_epoch == Some(epoch))
                        .map(|prev| prev.diff(&curr));
                    let detail = delta.as_ref()
                        .filter(|_| !stream_shadow::shadow_enabled())
                        .and_then(|d| detail_region(d, curr.bounds));
                    let changed = detail.is_some() || delta.is_none_or(|d| d.is_visual_change());
                    // Inference is serial on the single-slot server, so these gaps are floors.
                    let min_gap_elapsed =
                        last_infer_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(700));
                    let stale = last_infer_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(2500));
                    let fg_busy = buadive_providers::shared_onejev().is_foreground_busy();
                    if !fg_busy
                        && ((changed && min_gap_elapsed) || stale)
                        && ring.active.load(Ordering::Acquire)
                        && ring.visual_enabled.load(Ordering::Acquire)
                    {
                        let fg_info = ring.fresh_observed(Duration::from_secs(3))
                            .filter(|s| s.window.hwnd == curr.hwnd);
                        let is_self = fg_info
                            .as_ref()
                            .is_some_and(|s| buadive_uia::is_self_window(&s.window));
                        if !is_self {
                            let win_title = fg_info
                                .as_ref()
                                .map(|s| s.window.title.clone())
                                .unwrap_or_default();
                            let goal: String = ring.goal_hint.read().chars().take(96).collect();
                            // Age is measured from the moment the frame is grabbed.
                            let captured_at = Instant::now();
                            let expected = (curr.hwnd, curr.bounds);
                            let shot = tokio::task::spawn_blocking(move || {
                                use buadive_cursor::{ScreenResolution, ScreenshotScope};
                                let res = live_eyes_resolution();
                                let (res, scope) = match detail {
                                    Some((left, top, width, height)) => {
                                        // More pixels per UI element, fewer tokens than a full-window read.
                                        let limited = if res.max_dims().1 > 360 { ScreenResolution::P360 } else { res };
                                        (limited, ScreenshotScope::Region { left, top, width, height })
                                    }
                                    None => (res, ScreenshotScope::Window),
                                };
                                let shot = buadive_cursor::capture_screenshot(res, scope, &[]).ok()?;
                                let check = buadive_cursor::cv_watch::capture_cv_frame(None).ok()?;
                                (expected == (check.hwnd, check.bounds)).then_some(shot)
                            }).await.ok().flatten();
                            // Attempt counts even on failure so a dead server cannot cause a hot retry loop.
                            last_epoch = Some(epoch);
                            last_luma = Some(curr.clone());
                            last_infer_at = Some(Instant::now());

                            if let Some(shot) = shot.filter(|_| epoch == ring.epoch()) {
                                let frame = ShotFrame {
                                    b64: shot.base64_data.clone(),
                                    captured_at,
                                    hwnd: curr.hwnd,
                                    title: win_title.clone(),
                                    epoch,
                                    rect: (
                                        shot.orig_left,
                                        shot.orig_top,
                                        shot.orig_left + shot.orig_width,
                                        shot.orig_top + shot.orig_height,
                                    ),
                                };
                                // Shadow mode: log what the two-frame stream model would do, never act.
                                if stream_shadow::shadow_enabled() {
                                    if let Some(prev) = prev_frame.as_ref() {
                                        let rec =
                                            stream_shadow::run_pair(prev, &frame, &goal, ring.epoch(), frame.hwnd).await;
                                        if let Some((old, _, _)) = pending_effect.take() {
                                            stream_shadow::commit(old);
                                        }
                                        pending_effect = Some((rec, curr.clone(), Instant::now()));
                                    }
                                }
                                prev_frame = Some(frame);
                                if !buadive_providers::shared_onejev().is_foreground_busy() {
                                    if let Ok(Ok(eye)) = tokio::time::timeout(
                                        Duration::from_millis(4500),
                                        buadive_providers::shared_onejev().describe_screen_live(
                                            &win_title,
                                            &goal,
                                            &shot.base64_data,
                                        ),
                                    )
                                    .await
                                    {
                                        let summary = match detail {
                                            Some((x, y, w, h)) => format!(
                                                "Changed region only ({x},{y} {w}x{h}): {}", eye.summary
                                            ),
                                            None => eye.summary,
                                        };
                                        tracing::info!(detail = detail.is_some(), width = shot.img_width,
                                            height = shot.img_height, "Live Eyes input");
                                        ring.record_visual_eyes(LiveVisualEyes {
                                            hwnd: curr.hwnd,
                                            win_title,
                                            summary,
                                            infer_ms: eye.elapsed_ms,
                                            captured_at,
                                            epoch,
                                            source: Some(curr.clone()),
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        });
    }

    /// Triggers one fast non-blocking `Dive-Vision` scene read on mic activation so `[LIVE EYES]`
    /// is already warm before the user finishes speaking!
    pub fn prewarm_visual_eyes_once(&self, snap: Option<&UiSnapshot>) {
        if !buadive_providers::discover_dive_vision().has_vision() {
            return;
        }
        if snap.is_some_and(|s| buadive_uia::is_self_window(&s.window)) {
            return;
        }
        let ring = self.clone();
        let hwnd = snap.map_or(0, |s| s.window.hwnd);
        let win_title = snap.map(|s| s.window.title.clone()).unwrap_or_default();
        let epoch = self.epoch();
        tokio::spawn(async move {
            let captured_at = Instant::now();
            let res = live_eyes_resolution();
            let shot = tokio::task::spawn_blocking(move || {
                buadive_cursor::capture_screenshot(res, buadive_cursor::ScreenshotScope::Window, &[])
            })
            .await
            .ok()
            .and_then(Result::ok);
            let Some(shot) = shot else { return };
            if let Ok(Ok(eye)) = tokio::time::timeout(
                Duration::from_millis(4500),
                buadive_providers::shared_onejev().describe_screen_live(&win_title, "", &shot.base64_data),
            )
            .await
            {
                ring.record_visual_eyes(LiveVisualEyes {
                    hwnd,
                    win_title,
                    summary: eye.summary,
                    infer_ms: eye.elapsed_ms,
                    captured_at,
                    epoch,
                    source: None,
                });
            }
        });
    }

    /// Spawns a pure event-driven background listener (`watch::Receiver::changed`) that refreshes
    /// `latest_observed` on UIA change events ONLY while `active` is true (zero idle CPU!).
    pub fn spawn_event_refresher(&self, uia: UiaEngine, signal: UiaChangeSignal) {
        let ring = self.clone();
        tokio::spawn(async move {
            let mut rx = signal.subscribe();
            while rx.changed().await.is_ok() {
                if !ring.active.load(Ordering::Acquire) {
                    continue;
                }
                // Brief coalesce so rapid focus bursts collapse into one lightweight capture.
                tokio::time::sleep(Duration::from_millis(45)).await;
                if !ring.active.load(Ordering::Acquire) {
                    continue;
                }
                if let Ok(snap) = uia.observe_foreground(60).await {
                    ring.record_observed(snap);
                    ring.wake_visual.notify_one();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eyes(ring: &ObservationRing, hwnd: isize, age: Duration) -> LiveVisualEyes {
        LiveVisualEyes {
            hwnd,
            win_title: "GitHub".into(),
            summary: "VIEW: GitHub repo | VISIBLE: 120 stars badge | STATE: ready".into(),
            infer_ms: 145,
            captured_at: Instant::now() - age,
            epoch: ring.epoch(),
            source: None,
        }
    }

    #[test]
    fn returns_fresh_snapshot_within_budget_and_expires_stale_one() {
        let ring = ObservationRing::new();
        assert!(ring.fresh(Duration::from_millis(200)).is_none());
        let mut snap = UiSnapshot::default();
        snap.window.title = "YouTube".into();
        ring.record(snap);
        let got = ring.fresh(Duration::from_secs(5)).expect("fresh snapshot");
        assert_eq!(got.window.title, "YouTube");
        assert_eq!(
            ring.fresh_observed(Duration::from_secs(5)).unwrap().window.title,
            "YouTube"
        );
        assert!(ring.fresh(Duration::ZERO).is_none());
    }

    #[test]
    fn observed_update_never_clobbers_bound_snapshot() {
        let ring = ObservationRing::new();
        let mut bound = UiSnapshot::default();
        bound.window.title = "Bound Tab".into();
        ring.record(bound);

        let mut obs = UiSnapshot::default();
        obs.window.title = "Observed Popup".into();
        ring.record_observed(obs);

        assert_eq!(ring.fresh(Duration::from_secs(5)).unwrap().window.title, "Bound Tab");
        assert_eq!(
            ring.fresh_observed(Duration::from_secs(5)).unwrap().window.title,
            "Observed Popup"
        );
    }

    #[test]
    fn visual_eyes_match_active_window_and_expire_cleanly() {
        let ring = ObservationRing::new();
        ring.record_visual_eyes(eyes(&ring, 42, Duration::ZERO));
        assert!(ring.fresh_visual_eyes(42, Duration::from_secs(4)).is_some());
        assert!(ring.fresh_visual_eyes(0, Duration::from_secs(4)).is_some());
        assert!(ring.fresh_visual_eyes(99, Duration::from_secs(4)).is_none());
        assert!(ring.fresh_visual_eyes(42, Duration::ZERO).is_none());
    }

    #[test]
    fn local_reader_zooms_only_on_contained_changes() {
        use buadive_cursor::cv_watch::FrameDelta;
        let bounds = (-1600, -900, 1600, 900);
        let mut d = FrameDelta { changed_tiles: 1, dirty_mask: 1, ..Default::default() };
        let (x, y, w, h) = detail_region(&d, bounds).unwrap();
        assert_eq!((x, y), (-1600, -900));
        assert!(w >= 200 && h >= 150 && w < 640 && h < 360);
        d.window_switched = true;
        assert!(detail_region(&d, bounds).is_none());
        d.window_switched = false;
        d.dirty_mask |= 1 << 47;
        d.changed_tiles = 2;
        assert!(detail_region(&d, bounds).is_none());
        assert!(detail_region(&FrameDelta::default(), bounds).is_none());
    }

    #[test]
    fn prompt_requires_bound_window_and_full_goal_match() {
        let ring = ObservationRing::new();
        let prefix = "a".repeat(96);
        ring.update_visual_goal(&format!("{prefix} left"));
        ring.record_visual_eyes(eyes(&ring, 7, Duration::ZERO));
        assert!(matches!(ring.eyes_for_prompt(0), EyesVerdict::WindowChanged));
        assert!(matches!(ring.eyes_for_prompt(7), EyesVerdict::Fresh(_)));
        ring.update_visual_goal(&format!("{prefix} right"));
        assert!(matches!(ring.eyes_for_prompt(7), EyesVerdict::EpochChanged));
        ring.record_visual_eyes(eyes(&ring, 0, Duration::ZERO));
        assert!(matches!(ring.eyes_for_prompt(7), EyesVerdict::WindowChanged));
    }

    #[test]
    fn stale_eyes_are_dropped_instead_of_injected() {
        let ring = ObservationRing::new();
        ring.record_visual_eyes(eyes(&ring, 7, Duration::from_millis(3600)));
        match ring.eyes_verdict(7, eyes_max_age()) {
            EyesVerdict::Stale { age_ms } => assert!(age_ms >= 3600),
            other => panic!("expected stale, got {other:?}"),
        }
        ring.record_visual_eyes(eyes(&ring, 7, Duration::from_millis(200)));
        assert!(matches!(ring.eyes_verdict(7, eyes_max_age()), EyesVerdict::Fresh(_)));
    }

    #[test]
    fn goal_or_focus_or_route_change_voids_earlier_observation() {
        let ring = ObservationRing::new();
        let mut a = UiSnapshot::default();
        a.window.hwnd = 7;
        a.window.title = "Form - step 1".into();
        ring.record_observed(a.clone());
        ring.record_visual_eyes(eyes(&ring, 7, Duration::from_millis(100)));
        assert!(matches!(ring.eyes_verdict(7, eyes_max_age()), EyesVerdict::Fresh(_)));

        // Same window, same title: still valid.
        ring.record_observed(a.clone());
        assert!(matches!(ring.eyes_verdict(7, eyes_max_age()), EyesVerdict::Fresh(_)));

        // Route (title) change.
        let mut b = a.clone();
        b.window.title = "Form - step 2".into();
        ring.record_observed(b.clone());
        assert!(matches!(ring.eyes_verdict(7, eyes_max_age()), EyesVerdict::EpochChanged));

        // Focus change.
        ring.record_visual_eyes(eyes(&ring, 7, Duration::from_millis(100)));
        let mut c = b.clone();
        c.window.hwnd = 8;
        ring.record_observed(c);
        assert!(matches!(ring.eyes_verdict(8, eyes_max_age()), EyesVerdict::EpochChanged));

        // Goal change.
        ring.record_visual_eyes(eyes(&ring, 8, Duration::from_millis(100)));
        assert!(matches!(ring.eyes_verdict(8, eyes_max_age()), EyesVerdict::Fresh(_)));
        ring.set_visual_eyes_active(false, "a different goal");
        assert!(matches!(ring.eyes_verdict(8, eyes_max_age()), EyesVerdict::EpochChanged));
    }

    #[test]
    fn percentiles_use_nearest_rank() {
        let v = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
        assert_eq!(percentile(&v, 50.0), 50);
        assert_eq!(percentile(&v, 95.0), 100);
        assert_eq!(percentile(&[], 50.0), 0);
        assert_eq!(percentile(&[7], 95.0), 7);
    }
}
