use crate::Page;
use gpui::{
    Bounds, ContentMask, PathBuilder, Pixels, Point, Rgba, Styled as _, Window, fill, point, px,
    rgba, size,
};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use uuid::Uuid;

pub(crate) const MENU_SECS: f32 = 0.15;
const PAGE_TRANSITION_SECS: f32 = 0.18;
const PAGE_TRANSITION_OFFSET: f32 = 5.0;
const NAV_INDICATOR_HEIGHT: f32 = 48.0;
const MODAL_ENTER: f32 = 0.16;
const MODAL_EXIT: f32 = 0.11;

fn cubic_bezier(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t == 0.0 || t == 1.0 {
        return t;
    }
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

pub(crate) fn enter(t: f32) -> f32 {
    cubic_bezier(t, 0.23, 1.0, 0.32, 1.0)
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
    RemoveChoice(usize),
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
struct Transition {
    from: f32,
    target: f32,
    started: Instant,
    duration: f32,
}

impl Transition {
    fn settled(value: f32, now: Instant) -> Self {
        Self {
            from: value,
            target: value,
            started: now,
            duration: 0.0,
        }
    }

    fn sample(&self, now: Instant) -> f32 {
        if self.duration == 0.0 {
            return self.target;
        }
        let elapsed = now.saturating_duration_since(self.started).as_secs_f32();
        if elapsed >= self.duration {
            return self.target;
        }
        self.from + (self.target - self.from) * enter(elapsed / self.duration)
    }

    // Retarget from the current visual value, including mid-flight reversals.
    fn retarget(&mut self, target: f32, duration: f32, now: Instant) {
        if self.target != target {
            self.from = self.sample(now);
            self.target = target;
            self.started = now;
            self.duration = duration * (target - self.from).abs().min(1.0).sqrt();
        }
    }
}

#[derive(Clone, Copy)]
struct PageTransition {
    started: Instant,
    direction: f32,
}

#[derive(Default)]
struct NavIndicator {
    page: Option<Page>,
    y: Option<Transition>,
}

impl NavIndicator {
    fn position(&mut self, page: Page, target: f32, now: Instant) -> f32 {
        let y = self
            .y
            .get_or_insert_with(|| Transition::settled(target, now));
        if self.page != Some(page) {
            y.retarget(target, PAGE_TRANSITION_SECS, now);
            self.page = Some(page);
        } else if target != y.target {
            // A resize should move the indicator with its button immediately.
            *y = Transition::settled(target, now);
        }
        y.sample(now)
    }
}

struct AnimInner {
    epoch: Instant,
    springs: HashMap<AnimKey, SpringState>,
    bools: HashMap<AnimKey, Transition>,
    since: HashMap<AnimKey, (bool, Option<Instant>)>,
    page: Option<PageTransition>,
    welcome_pending: bool,
    nav: NavIndicator,
    modal_fade: Option<Transition>,
    reduced: bool,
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
            nav: NavIndicator::default(),
            modal_fade: None,
            reduced: false,
            graph_sample: None,
            last_detail: None,
            popup_pending: HashSet::new(),
            popup_bound_at: HashMap::new(),
            needs_frame: false,
        }))
    }

    // Refresh with the app model, avoiding OS calls in the render loop.
    pub(crate) fn sync_preferences(&self, cx: &gpui::App) {
        let reduced = cx.reduce_motion();
        #[cfg(windows)]
        let reduced = reduced || {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
            };
            let mut enabled = 0i32;
            // The SPI query writes one Win32 BOOL.
            let ok = unsafe {
                SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
            };
            ok != 0 && enabled == 0
        };
        self.set_reduced_motion(reduced);
    }

    fn set_reduced_motion(&self, reduced: bool) {
        let mut inner = self.0.lock();
        if reduced && !inner.reduced {
            inner.page = None;
            inner.nav = NavIndicator::default();
            inner.graph_sample = None;
            inner.springs.clear();
            inner.bools.clear();
            inner.since.clear();
            inner.needs_frame = false;
        }
        inner.reduced = reduced;
    }

    pub(crate) fn reduced(&self) -> bool {
        self.0.lock().reduced
    }

    /// Freeze the indeterminate bar at its midpoint under reduced motion.
    pub(crate) fn time(&self) -> f64 {
        let inner = self.0.lock();
        if inner.reduced {
            0.7
        } else {
            inner.epoch.elapsed().as_secs_f64()
        }
    }

    pub(crate) fn request_frame(&self) {
        self.0.lock().needs_frame = true;
    }

    pub(crate) fn take_frame(&self) -> bool {
        let mut inner = self.0.lock();
        let active = inner.needs_frame;
        inner.needs_frame = false;
        active && !inner.reduced
    }

    /// Critically damped spring toward `target` (stiffness `w` 1/s), frame-rate independent.
    /// Starts at `init` the first time `key` is seen; schedules frames until settled.
    pub(crate) fn spring(&self, key: AnimKey, target: f32, w: f32, init: f32) -> f32 {
        let now = Instant::now();
        let mut inner = self.0.lock();
        if inner.reduced {
            return target;
        }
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

    pub(crate) fn animate_bool(&self, key: AnimKey, on: bool, duration: f32) -> f32 {
        let now = Instant::now();
        let mut inner = self.0.lock();
        let target = if on { 1.0 } else { 0.0 };
        if inner.reduced {
            return target;
        }
        let state = inner
            .bools
            .entry(key)
            .or_insert_with(|| Transition::settled(target, now));
        state.retarget(target, duration, now);
        let value = state.sample(now);
        inner.needs_frame |= value != target;
        value
    }

    /// Seconds since `on` transitioned from `false` to `true`; `None` while false or if already true when first observed.
    pub(crate) fn since_on(&self, key: AnimKey, on: bool) -> Option<f32> {
        let now = Instant::now();
        let mut inner = self.0.lock();
        if inner.reduced {
            return None;
        }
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
        if from == to || self.reduced() {
            return;
        }
        let direction = if page_order(to) >= page_order(from) {
            1.0
        } else {
            -1.0
        };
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
            if has_tasks && !inner.reduced {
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
        let enter = enter(raw);
        if raw >= 1.0 {
            inner.page = None;
            return (0.0, 1.0);
        }
        inner.needs_frame = true;
        (
            (1.0 - enter) * PAGE_TRANSITION_OFFSET * tr.direction,
            0.55 + 0.45 * enter,
        )
    }

    pub(crate) fn nav_indicator(&self, page: Page, target: f32) -> (f32, f32) {
        let mut inner = self.0.lock();
        let center = if inner.reduced {
            target
        } else {
            inner.nav.position(page, target, Instant::now())
        };
        inner.needs_frame |= center != target;
        (center - NAV_INDICATOR_HEIGHT * 0.5, NAV_INDICATOR_HEIGHT)
    }

    pub(crate) fn modal_open(&self) {
        let mut inner = self.0.lock();
        inner
            .bools
            .retain(|k, _| !matches!(k, AnimKey::RemoveChoice(_)));
        let now = Instant::now();
        let fade = inner
            .modal_fade
            .get_or_insert_with(|| Transition::settled(0.0, now));
        fade.retarget(1.0, MODAL_ENTER, now);
    }

    pub(crate) fn modal_close(&self) {
        if let Some(fade) = &mut self.0.lock().modal_fade {
            fade.retarget(0.0, MODAL_EXIT, Instant::now());
        }
    }

    pub(crate) fn modal_closing(&self) -> bool {
        self.0
            .lock()
            .modal_fade
            .is_some_and(|fade| fade.target == 0.0)
    }

    pub(crate) fn modal_reset(&self) {
        self.0.lock().modal_fade = None;
    }

    pub(crate) fn modal_step(&self) -> Option<f32> {
        let now = Instant::now();
        let mut inner = self.0.lock();
        let fade = *inner.modal_fade.get_or_insert_with(|| {
            let mut fade = Transition::settled(0.0, now);
            fade.retarget(1.0, MODAL_ENTER, now);
            fade
        });
        let alpha = if inner.reduced {
            fade.target
        } else {
            fade.sample(now)
        };
        if alpha == 0.0 && fade.target == 0.0 {
            inner.modal_fade = None;
            return None;
        }
        inner.needs_frame |= alpha != fade.target;
        Some(alpha)
    }

    /// Computes `(slide, grow)` for the hero speed graph when a new sample arrives.
    pub(crate) fn graph_slide(
        &self,
        id: Uuid,
        len: usize,
        last_bits: u32,
        running: bool,
    ) -> (f32, f32) {
        let now = Instant::now();
        let mut inner = self.0.lock();
        if inner.reduced {
            return (0.0, 1.0);
        }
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
            let t = (now.saturating_duration_since(start).as_secs_f32() / 0.32).clamp(0.0, 1.0);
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
        if inner.reduced || t >= 0.16 {
            inner.popup_pending.remove(&key);
            inner.popup_bound_at.remove(&key);
            return 0.0;
        }
        inner.needs_frame = true;
        1.0 - ease_out_cubic(t / 0.16)
    }

    pub(crate) fn detail_panel(&self, selected: Option<Uuid>) -> Option<(Uuid, f32)> {
        {
            let mut inner = self.0.lock();
            if let Some(id) = selected {
                inner.last_detail = Some(id);
            }
        }
        let t = self.animate_bool(AnimKey::DetailOpen, selected.is_some(), 0.18);
        let mut inner = self.0.lock();
        if selected.is_none() && t <= 0.001 {
            inner.last_detail = None;
            return None;
        }
        inner.last_detail.map(|id| (id, t))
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
pub(crate) fn paint_glow_band(
    w: &mut Window,
    clip: Bounds<Pixels>,
    cx: f32,
    half: f32,
    alpha: f32,
) {
    if alpha <= 0.005
        || half <= 0.0
        || f32::from(clip.size.width) <= 0.0
        || f32::from(clip.size.height) <= 0.0
        || cx + half <= f32::from(clip.left())
        || cx - half >= f32::from(clip.right())
    {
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
pub(crate) fn paint_indeterminate(
    w: &mut Window,
    bounds: Bounds<Pixels>,
    time: f64,
    color: u32,
    alpha: f32,
) {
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
                Bounds::new(
                    point(px(x0), bounds.top()),
                    size(px(x1 - x0), bounds.size.height),
                ),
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn transitions_reverse_without_jumping_and_stop_after_a_stall() {
        let start = Instant::now();
        let mut t = Transition::settled(0.0, start);
        t.retarget(1.0, 0.15, start);
        assert_eq!(t.sample(start), 0.0);
        let mid = start + Duration::from_millis(40);
        let before = t.sample(mid);
        assert!(before > 0.5 && before < 1.0);
        t.retarget(0.0, 0.15, mid);
        assert_eq!(t.sample(mid), before);
        assert!(t.sample(mid + Duration::from_millis(16)) < before);
        assert_eq!(t.sample(mid + Duration::from_secs(1)), 0.0);
    }

    #[test]
    fn navigation_is_continuous_and_resize_is_immediate() {
        let mut nav = NavIndicator::default();
        let start = Instant::now();
        assert_eq!(nav.position(Page::Downloads, 28., start), 28.);
        assert_eq!(nav.position(Page::Settings, 670., start), 28.);
        let mid = start + Duration::from_millis(45);
        let y = nav.position(Page::Settings, 670., mid);
        assert!(y > 28. && y < 670.);
        assert_eq!(nav.position(Page::Downloads, 28., mid), y);
        assert_eq!(nav.position(Page::Downloads, 36., mid), 36.);
    }

    #[test]
    fn reduced_motion_settles_controls_progress_and_modals_without_extra_frames() {
        let a = Animator::new();
        a.start_page_transition(Page::Downloads, Page::Settings);
        a.modal_open();
        a.set_reduced_motion(true);
        assert_eq!(a.page_enter(), (0., 1.));
        assert_eq!(a.modal_step(), Some(1.));
        a.modal_close();
        assert_eq!(a.modal_step(), None);
        assert_eq!(a.animate_bool(AnimKey::DetailOpen, true, 0.18), 1.);
        assert_eq!(a.animate_bool(AnimKey::DetailOpen, false, 0.18), 0.);
        assert_eq!(a.spring(AnimKey::FooterFrac, 0.65, 24., 0.), 0.65);
        assert_eq!(a.graph_slide(Uuid::nil(), 1, 0, true), (0., 1.));
        assert!(!a.take_frame());
    }
}
