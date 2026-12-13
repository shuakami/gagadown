use crate::Page;
use gpui::{Bounds, ContentMask, PathBuilder, Pixels, Point, Rgba, Styled as _, Window, fill, point, px, rgba, size};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use uuid::Uuid;

const PAGE_TRANSITION_SECS: f32 = 0.26;
const PAGE_TRANSITION_OFFSET: f32 = 14.0;
const PAGE_ENTER_START: f32 = 0.12;
const NAV_INDICATOR_HEIGHT: f32 = 48.0;
const NAV_INDICATOR_SECS: f32 = 0.28;
const MODAL_FADE_SECS: f32 = 0.18;

/// Material's standard emphasized ease-in-out curve: cubic-bezier(0.4, 0, 0.2, 1).
fn cubic_bezier(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let component = |u: f32, p1: f32, p2: f32| {
        3.0 * (1.0 - u).powi(2) * u * p1 + 3.0 * (1.0 - u) * u.powi(2) * p2 + u.powi(3)
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..12 {
        let mid = (lo + hi) * 0.5;
        if component(mid, x1, x2) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    component((lo + hi) * 0.5, y1, y2)
}

fn page_ease(t: f32) -> f32 {
    cubic_bezier(t, 0.4, 0.0, 0.2, 1.0)
}

pub(crate) fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

pub(crate) fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

pub(crate) fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    let c1 = 1.70158;
    1.0 + (c1 + 1.0) * t * t * t + c1 * t * t
}

/// Linearly blend two 0xRRGGBB colors: `t = 1.0` gives `a`, `t = 0.0` gives `b`.
pub(crate) fn blend_rgb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |shift: u32| -> u32 {
        let ca = ((a >> shift) & 0xff) as f32;
        let cb = ((b >> shift) & 0xff) as f32;
        ((ca * t + cb * (1.0 - t)).round().clamp(0.0, 255.0)) as u32
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

/// Pack a 0xRRGGBB color with normalized opacity `[0.0, 1.0]` into GPUI `Rgba`.
pub(crate) fn with_alpha(color: u32, alpha: f32) -> Rgba {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    rgba((color << 8) | a)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum AnimKey {
    TaskFrac(Uuid),
    TaskSeg(Uuid, u64),
    TaskSpeed(Uuid),
    TaskDone(Uuid),
    GraphScale(Uuid),
    Toggle(&'static str),
    Menu(&'static str),
    GroupOpen(usize),
    DetailOpen,
    ExtTab(usize),
    UpdateFill,
    FooterFrac,
}

#[derive(Clone, Copy)]
struct SpringState {
    x: f32,
    v: f32,
    at: Instant,
}

#[derive(Clone, Copy)]
struct BoolState {
    target: bool,
    value: f32,
    at: Instant,
}

#[derive(Clone, Copy)]
struct PageTransition {
    started: Instant,
    direction: f32,
}

struct NavIndicator {
    page: Option<Page>,
    from_y: f32,
    to_y: f32,
    from_height: f32,
    started: Instant,
}

impl NavIndicator {
    fn new(now: Instant) -> Self {
        Self {
            page: None,
            from_y: 0.0,
            to_y: 0.0,
            from_height: NAV_INDICATOR_HEIGHT,
            started: now,
        }
    }

    fn position(&mut self, page: Page, target_y: f32, now: Instant) -> (f32, f32, bool) {
        if self.page != Some(page) {
            if self.page.is_some() {
                let (current_y, current_height, _) = self.sample(now);
                self.from_y = current_y;
                self.from_height = current_height;
                self.to_y = target_y;
                self.started = now;
            } else {
                self.from_y = target_y;
                self.to_y = target_y;
                self.from_height = NAV_INDICATOR_HEIGHT;
            }
            self.page = Some(page);
        } else if (self.to_y - target_y).abs() > 1.0 {
            // A window resize moves fixed sidebar items without implying navigation.
            self.from_y = target_y;
            self.to_y = target_y;
            self.from_height = NAV_INDICATOR_HEIGHT;
        }
        self.sample(now)
    }

    fn sample(&mut self, now: Instant) -> (f32, f32, bool) {
        let t = (now.saturating_duration_since(self.started).as_secs_f32() / NAV_INDICATOR_SECS)
            .clamp(0.0, 1.0);
        let direction = if self.to_y >= self.from_y { 1.0 } else { -1.0 };
        let start_top = self.from_y - self.from_height * 0.5;
        let start_bottom = self.from_y + self.from_height * 0.5;
        let target_top = self.to_y - NAV_INDICATOR_HEIGHT * 0.5;
        let target_bottom = self.to_y + NAV_INDICATOR_HEIGHT * 0.5;
        // Both edges travel toward the target at the same time. The leading edge
        // runs ahead (0.0-0.7) while the trailing edge follows offset (0.3-1.0),
        // so the bar stretches slightly mid-flight without pausing at one end.
        let lead = page_ease((t / 0.7).clamp(0.0, 1.0));
        let trail = page_ease(((t - 0.3) / 0.7).clamp(0.0, 1.0));
        let (top, bottom) = if direction > 0.0 {
            (
                start_top + (target_top - start_top) * trail,
                start_bottom + (target_bottom - start_bottom) * lead,
            )
        } else {
            (
                start_top + (target_top - start_top) * lead,
                start_bottom + (target_bottom - start_bottom) * trail,
            )
        };
        let y = (top + bottom) * 0.5;
        let height = (bottom - top).max(2.0);
        let moving = t < 1.0;
        if !moving {
            self.from_y = self.to_y;
            self.from_height = NAV_INDICATOR_HEIGHT;
        }
        (y, height, moving)
    }
}

#[derive(Default)]
struct Fade {
    started: Option<Instant>,
    closing: bool,
}

impl Fade {
    fn open(&mut self, now: Instant) {
        if self.started.is_none() || self.closing {
            self.started = Some(now);
            self.closing = false;
        }
    }

    fn close(&mut self, now: Instant) {
        if self.started.is_some() && !self.closing {
            self.closing = true;
            self.started = Some(now);
        }
    }

    /// Returns `(alpha, active_frame)`. Returns `None` once the close fade finishes.
    fn step(&mut self, now: Instant) -> Option<(f32, bool)> {
        let start = *self.started.get_or_insert(now);
        let k = (now.saturating_duration_since(start).as_secs_f32() / MODAL_FADE_SECS).clamp(0.0, 1.0);
        if !self.closing {
            return Some((ease_out_cubic(k), k < 1.0));
        }
        if k >= 1.0 {
            *self = Fade::default();
            return None;
        }
        Some((1.0 - ease_out_cubic(k), true))
    }
}

struct AnimInner {
    epoch: Instant,
    springs: HashMap<AnimKey, SpringState>,
    bools: HashMap<AnimKey, BoolState>,
    since: HashMap<AnimKey, (bool, Option<Instant>)>,
    page: Option<PageTransition>,
    welcome_pending: bool,
    nav: NavIndicator,
    modal_fade: Fade,
    graph_sample: Option<(Uuid, usize, u32, Instant)>,
    last_detail: Option<Uuid>,
    popup_pending: HashSet<Uuid>,
    popup_bound_at: HashMap<Uuid, Instant>,
    needs_frame: bool,
}

pub(crate) struct Animator(Mutex<AnimInner>);

impl Animator {
    pub(crate) fn new() -> Self {
        let now = Instant::now();
        Self(Mutex::new(AnimInner {
            epoch: now,
            springs: HashMap::new(),
            bools: HashMap::new(),
            since: HashMap::new(),
            page: None,
            welcome_pending: false,
            nav: NavIndicator::new(now),
            modal_fade: Fade::default(),
            graph_sample: None,
            last_detail: None,
            popup_pending: HashSet::new(),
            popup_bound_at: HashMap::new(),
            needs_frame: false,
        }))
    }

    /// Seconds elapsed since app start (monotonic animation clock).
    pub(crate) fn time(&self) -> f64 {
        self.0.lock().epoch.elapsed().as_secs_f64()
    }

    pub(crate) fn request_frame(&self) {
        self.0.lock().needs_frame = true;
    }

    pub(crate) fn take_frame(&self) -> bool {
        let mut inner = self.0.lock();
        let active = inner.needs_frame;
        inner.needs_frame = false;
        active
    }

    /// Critically damped spring toward `target` (stiffness `w` 1/s), frame-rate independent.
    /// Starts at `init` the first time `key` is seen; schedules frames until settled.
    pub(crate) fn spring(&self, key: AnimKey, target: f32, w: f32, init: f32) -> f32 {
        let now = Instant::now();
        let mut inner = self.0.lock();
        let s = inner.springs.entry(key).or_insert(SpringState {
            x: init,
            v: 0.0,
            at: now,
        });
        let raw_dt = now.saturating_duration_since(s.at).as_secs_f32();
        s.at = now;
        if !s.x.is_finite() {
            s.x = target;
            s.v = 0.0;
        } else {
            // GPUI is event-driven: after an idle gap, start springing from `now`
            // instead of snapping or taking a giant integration step.
            let dt = if raw_dt > 0.2 { 0.0 } else { raw_dt.min(0.05) };
            if dt > 0.0 {
                let d0 = s.x - target;
                let e = (-w * dt).exp();
                let k = (s.v + w * d0) * dt;
                s.x = target + (d0 + k) * e;
                s.v = (s.v - w * k) * e;
            }
        }
        let eps = (target.abs() * 1e-3).max(1e-4);
        if (s.x - target).abs() < eps && s.v.abs() < eps * w {
            s.x = target;
            s.v = 0.0;
        }
        let val = s.x;
        if val != target || s.v != 0.0 {
            inner.needs_frame = true;
        }
        val
    }

    /// Smooth linear `[0.0, 1.0]` progress toward `on` over `duration_secs` (equivalent to egui `animate_bool_with_time`).
    pub(crate) fn animate_bool(&self, key: AnimKey, on: bool, duration_secs: f32) -> f32 {
        let now = Instant::now();
        let mut inner = self.0.lock();
        let target_val = if on { 1.0 } else { 0.0 };
        let s = inner.bools.entry(key).or_insert(BoolState {
            target: on,
            value: target_val,
            at: now,
        });
        // Anchor `at = now` whenever the target flips after an idle gap so the
        // transition plays from frame 0 instead of jumping straight to the end.
        let dt = if s.target != on {
            s.target = on;
            s.at = now;
            0.0
        } else {
            let d = now.saturating_duration_since(s.at).as_secs_f32();
            s.at = now;
            d.min(0.05)
        };
        let step = if duration_secs > 0.0 { dt / duration_secs } else { 1.0 };
        if on {
            s.value = (s.value + step).min(1.0);
        } else {
            s.value = (s.value - step).max(0.0);
        }
        let active = (s.value - target_val).abs() > 1e-4;
        if !active {
            s.value = target_val;
        }
        let val = s.value;
        if active {
            inner.needs_frame = true;
        }
        val
    }

    /// Seconds since `on` transitioned from `false` to `true`; `None` while false or if already true when first observed.
    pub(crate) fn since_on(&self, key: AnimKey, on: bool) -> Option<f32> {
        let now = Instant::now();
        let mut inner = self.0.lock();
        let s = inner.since.entry(key).or_insert((on, None));
        if on && !s.0 {
            s.1 = Some(now);
        } else if !on {
            s.1 = None;
        }
        s.0 = on;
        s.1.map(|at| now.saturating_duration_since(at).as_secs_f32())
    }

    pub(crate) fn start_page_transition(&self, from: Page, to: Page) {
        if from == to {
            return;
        }
        let direction = if page_order(to) >= page_order(from) { 1.0 } else { -1.0 };
        let mut inner = self.0.lock();
        inner.page = Some(PageTransition {
            started: Instant::now(),
            direction,
        });
        inner.needs_frame = true;
    }

    pub(crate) fn mark_welcome_transition(&self) {
        self.0.lock().welcome_pending = true;
    }

    pub(crate) fn check_welcome_transition(&self, has_tasks: bool) {
        let mut inner = self.0.lock();
        if inner.welcome_pending {
            inner.welcome_pending = false;
            if has_tasks {
                inner.page = Some(PageTransition {
                    started: Instant::now(),
                    direction: 1.0,
                });
                inner.needs_frame = true;
            }
        }
    }

    /// Returns `(offset_y_px, opacity)` for the active page transition.
    pub(crate) fn page_enter(&self) -> (f32, f32) {
        let now = Instant::now();
        let mut inner = self.0.lock();
        let Some(tr) = inner.page else {
            return (0.0, 1.0);
        };
        let raw = (now.saturating_duration_since(tr.started).as_secs_f32() / PAGE_TRANSITION_SECS)
            .clamp(0.0, 1.0);
        let progress = page_ease(raw);
        let enter = page_ease(((progress - PAGE_ENTER_START) / (1.0 - PAGE_ENTER_START)).clamp(0.0, 1.0));
        if raw >= 1.0 {
            inner.page = None;
            return (0.0, 1.0);
        }
        inner.needs_frame = true;
        ((1.0 - enter) * PAGE_TRANSITION_OFFSET * tr.direction, enter)
    }

    /// Returns `(top_px, height_px)` for the stretching/gliding sidebar indicator.
    pub(crate) fn nav_indicator(&self, page: Page, target_center_y: f32) -> (f32, f32) {
        let now = Instant::now();
        let mut inner = self.0.lock();
        let (center_y, height, moving) = inner.nav.position(page, target_center_y, now);
        if moving {
            inner.needs_frame = true;
        }
        (center_y - height * 0.5, height)
    }

    pub(crate) fn modal_open(&self) {
        let mut inner = self.0.lock();
        inner.modal_fade.open(Instant::now());
        inner.needs_frame = true;
    }

    pub(crate) fn modal_close(&self) {
        let mut inner = self.0.lock();
        inner.modal_fade.close(Instant::now());
        inner.needs_frame = true;
    }

    pub(crate) fn modal_closing(&self) -> bool {
        self.0.lock().modal_fade.closing
    }

    pub(crate) fn modal_reset(&self) {
        self.0.lock().modal_fade = Fade::default();
    }

    /// Steps the active modal fade. Returns `Some(alpha)` while visible, `None` when close fade finished.
    pub(crate) fn modal_step(&self) -> Option<f32> {
        let mut inner = self.0.lock();
        let res = inner.modal_fade.step(Instant::now());
        if let Some((alpha, active)) = res {
            if active {
                inner.needs_frame = true;
            }
            Some(alpha)
        } else {
            None
        }
    }

    /// Computes `(slide, grow)` for the hero speed graph when a new sample arrives.
    pub(crate) fn graph_slide(&self, id: Uuid, len: usize, last_bits: u32, running: bool) -> (f32, f32) {
        let now = Instant::now();
        let mut inner = self.0.lock();
        let sig = (id, len, last_bits);
        if let Some((prev_id, prev_len, prev_last, at)) = inner.graph_sample
            && prev_id == id
            && prev_len > 0
            && running
        {
            let start = if sig != (prev_id, prev_len, prev_last) {
                now
            } else {
                at
            };
            inner.graph_sample = Some((sig.0, sig.1, sig.2, start));
            let t = (now.saturating_duration_since(start).as_secs_f32() / 0.7).clamp(0.0, 1.0);
            if t < 1.0 {
                inner.needs_frame = true;
                let grow = ease_out_cubic(t);
                return (1.0 - grow, grow);
            }
            return (0.0, 1.0);
        }
        inner.graph_sample = Some((sig.0, sig.1, sig.2, now - std::time::Duration::from_secs(1)));
        (0.0, 1.0)
    }

    pub(crate) fn mark_popup_pending(&self, key: Uuid) {
        self.0.lock().popup_pending.insert(key);
    }

    /// Returns remaining fade-out alpha (`0.0..=1.0`) for the pending indeterminate bar once bound.
    pub(crate) fn popup_pending_crossfade(&self, key: Uuid) -> f32 {
        let now = Instant::now();
        let mut inner = self.0.lock();
        if !inner.popup_pending.contains(&key) {
            return 0.0;
        }
        let start = *inner.popup_bound_at.entry(key).or_insert(now);
        let t = now.saturating_duration_since(start).as_secs_f32();
        if t >= 0.45 {
            inner.popup_pending.remove(&key);
            inner.popup_bound_at.remove(&key);
            return 0.0;
        }
        inner.needs_frame = true;
        1.0 - ease_out_cubic(t / 0.45)
    }

    pub(crate) fn detail_panel(&self, selected: Option<Uuid>) -> Option<(Uuid, f32)> {
        {
            let mut inner = self.0.lock();
            if let Some(id) = selected {
                inner.last_detail = Some(id);
            }
        }
        let t = self.animate_bool(AnimKey::DetailOpen, selected.is_some(), 0.20);
        let eased = ease_out_cubic(t);
        let mut inner = self.0.lock();
        if selected.is_none() && t <= 0.001 {
            inner.last_detail = None;
            return None;
        }
        inner.last_detail.map(|id| (id, eased))
    }

    pub(crate) fn drop_popup(&self, key: Uuid) {
        let mut inner = self.0.lock();
        inner.popup_pending.remove(&key);
        inner.popup_bound_at.remove(&key);
    }

    pub(crate) fn prune_tasks(&self, live_ids: &HashSet<Uuid>) {
        let mut inner = self.0.lock();
        inner.springs.retain(|k, _| match k {
            AnimKey::TaskFrac(id)
            | AnimKey::TaskSeg(id, _)
            | AnimKey::TaskSpeed(id)
            | AnimKey::GraphScale(id) => live_ids.contains(id),
            _ => true,
        });
        inner.since.retain(|k, _| match k {
            AnimKey::TaskDone(id) => live_ids.contains(id),
            _ => true,
        });
    }
}

fn page_order(page: Page) -> usize {
    match page {
        Page::Downloads => 0,
        Page::Trash => 1,
        Page::Cache => 2,
        Page::Extension => 3,
        Page::Settings => 4,
    }
}

/// Paint a soft white vertical glow band centered at `cx` (in window coordinates) clipped to `clip`.
pub(crate) fn paint_glow_band(w: &mut Window, clip: Bounds<Pixels>, cx: f32, half: f32, alpha: f32) {
    if alpha <= 0.005 || half <= 0.0 || f32::from(clip.size.width) <= 0.0 || f32::from(clip.size.height) <= 0.0 {
        return;
    }
    const STEPS: usize = 9;
    let slice_w = (2.0 * half) / STEPS as f32;
    w.with_content_mask(Some(ContentMask { bounds: clip }), |w| {
        for i in 0..STEPS {
            let u = ((i as f32 + 0.5) / STEPS as f32) * 2.0 - 1.0;
            let a = alpha * (1.0 - u * u).powi(2);
            if a <= 0.004 {
                continue;
            }
            let x = cx - half + i as f32 * slice_w;
            let rect = Bounds::new(
                point(px(x), clip.top()),
                size(px(slice_w + 0.5), clip.size.height),
            );
            w.paint_quad(fill(rect, with_alpha(0xffffff, a)));
        }
    });
}

/// Paint an indeterminate gliding highlight bar inside `bounds`.
pub(crate) fn paint_indeterminate(w: &mut Window, bounds: Bounds<Pixels>, time: f64, color: u32, alpha: f32) {
    let bw = f32::from(bounds.size.width);
    let bh = f32::from(bounds.size.height);
    if bw <= 0.0 || bh <= 0.0 || alpha <= 0.005 {
        return;
    }
    let ph = ease_in_out_cubic((time / 1.4).fract() as f32);
    let seg_w = bw * 0.32;
    let left = f32::from(bounds.left());
    let right = left + bw;
    let x = left - seg_w + ph * (bw + seg_w);
    let x0 = x.max(left);
    let x1 = (x + seg_w).min(right);
    if x1 > x0 {
        let cr = (bh * 0.5).min(3.0);
        w.paint_quad(
            fill(
                Bounds::new(point(px(x0), bounds.top()), size(px(x1 - x0), bounds.size.height)),
                with_alpha(color, alpha),
            )
            .corner_radii(px(cr)),
        );
    }
}

/// Filled triangle caret rotated `angle` radians clockwise around center (`0` points down).
pub(crate) fn caret_tri(angle: f32, color: u32) -> impl gpui::IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let cx = f32::from(bounds.left()) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.top()) + f32::from(bounds.size.height) * 0.5;
            let (si, co) = angle.sin_cos();
            let rp = |dx: f32, dy: f32| -> Point<Pixels> {
                point(px(cx + dx * co - dy * si), px(cy + dx * si + dy * co))
            };
            let mut pb = PathBuilder::fill();
            pb.move_to(rp(-4.5, -2.5));
            pb.line_to(rp(4.5, -2.5));
            pb.line_to(rp(0.0, 2.8));
            pb.close();
            if let Ok(path) = pb.build() {
                w.paint_path(path, gpui::rgb(color));
            }
        },
    )
    .size(px(14.))
    .flex_shrink_0()
}
