use super::*;

mod menu;
pub(super) use menu::MenuStyle;
mod task_menu;
mod remove_dialog;
pub(super) use task_menu::TaskMenu;

#[derive(Clone, Copy)]
pub(super) struct Pal {
    pub dark: bool,
    pub chrome: u32,
    pub input: u32,
    pub track: u32,
    pub green: u32,
    pub text: u32,
    pub weak: u32,
    pub red: u32,
    pub orange: u32,
    pub bg: u32,
    pub panel: u32,
    pub line: u32,
    pub accent: u32,
    pub tint: u32,
}

impl Pal {
    pub(super) fn new(window: &Window, accent: u32) -> Self {
        Self::for_appearance(window.appearance(), accent)
    }

    fn for_appearance(appearance: WindowAppearance, accent: u32) -> Self {
        let dark = matches!(appearance, WindowAppearance::Dark | WindowAppearance::VibrantDark);
        if dark {
            Self {
                dark,
                chrome: 0x181818,
                input: 0x2b2b2b,
                track: 0x3a3a3c,
                green: 0x57be7a,
                text: 0xd4d4d4,
                weak: 0x919191,
                red: 0xf14c4c,
                orange: 0xe0a54b,
                bg: 0x1f1f1f,
                panel: 0x252526,
                line: 0x2b2b2b,
                accent,
                tint: 0x2a2d2e,
            }
        } else {
            Self {
                dark,
                chrome: 0xf8f8f8,
                input: 0xf0f0f0,
                track: 0xe2e2e2,
                green: 0x269658,
                text: 0x1f1f1f,
                weak: 0x6e6e6e,
                red: 0xcd3131,
                orange: 0xbe7814,
                bg: 0xffffff,
                panel: 0xfafafa,
                line: 0xe5e5e5,
                accent,
                tint: 0xe1efff,
            }
        }
    }
    pub fn card(self) -> Div {
        col()
            .gap_3()
            .p_4()
            .bg(rgb(self.panel))
            .border_1()
            .border_color(rgb(self.line))
            .rounded_lg()
            .flex_shrink_0()
    }
    pub fn sub(self, label: impl Into<SharedString>) -> Div {
        div()
            .min_w_0()
            .text_size(px(13.))
            .text_color(rgb(self.weak))
            .child(label.into())
    }
}

pub(super) fn col() -> Div {
    div().flex().flex_col().min_w_0()
}
pub(super) fn row() -> Div {
    div().flex().items_center().min_w_0().gap_2()
}
pub(super) fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(16.))
        .child(text.into())
}

struct Tip(&'static str);
impl Render for Tip {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::new(w, 0x007acc);
        div()
            .font_family("Inter")
            .text_size(px(12.))
            .text_color(rgb(p.text))
            .bg(rgb(p.panel))
            .rounded_md()
            .border_1()
            .border_color(rgb(p.line))
            .px_2()
            .py_1()
            .child(tr(self.0))
    }
}
fn hint(label: &'static str) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView {
    move |_, cx| cx.new(|_| Tip(label)).into()
}
type Cx<'a> = Context<'a, Desktop>;
pub(super) fn button(
    cx: &Cx,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    action: impl Fn(&mut Desktop, &mut Window, &mut Cx) + 'static,
) -> Stateful<Div> {
    row()
        .id(id)
        .cursor_pointer()
        .justify_center()
        .flex_shrink_0()
        .rounded_md()
        .h(px(28.))
        .px_3()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .bg(rgba(0x8194ad18))
        .hover(|s| s.opacity(0.8))
        .active(|s| s.opacity(0.6))
        .child(label.into())
        .on_click(cx.listener(move |app, _, window, cx| {
            cx.stop_propagation();
            action(app, window, cx);
            cx.notify();
        }))
}

pub(super) fn primary(button: Stateful<Div>) -> Stateful<Div> {
    button.bg(rgb(0x1165c5)).text_color(rgb(0xffffff))
}

fn progress_bar_ext(
    v: &TaskView,
    p: Pal,
    anim: &anim::Animator,
    height: f32,
    pending_alpha: f32,
) -> (Div, f32) {
    let time = anim.time();
    let done = v.status == Status::Completed;
    let f = anim
        .spring(
            anim::AnimKey::TaskFrac(v.id),
            if done { 1.0 } else { frac(v) },
            26.0,
            0.0,
        )
        .clamp(0.0, 1.0);
    let done_since = anim.since_on(anim::AnimKey::TaskDone(v.id), done && !v.file_missing);
    let col = match v.status {
        Status::Failed => p.red,
        Status::Paused => p.weak,
        Status::Completed if v.file_missing => p.orange,
        Status::Completed => p.green,
        _ => p.accent,
    };
    let running = v.status == Status::Running;
    let size_bytes = v.size.unwrap_or(0);
    let mut segs: Vec<(f32, f32, bool)> = Vec::new();
    if done_since.is_none() && !done && size_bytes > 0 && v.segments.len() > 1 {
        for s in &v.segments {
            if s.done <= s.start {
                continue;
            }
            let a = (s.start as f32 / size_bytes as f32).clamp(0.0, 1.0);
            let target_b = (s.done as f32 / size_bytes as f32).clamp(a, 1.0);
            let b = anim
                .spring(anim::AnimKey::TaskSeg(v.id, s.start), target_b, 26.0, a)
                .clamp(a, 1.0);
            segs.push((a, b, s.active));
        }
    }
    if (running && size_bytes == 0) || done_since.is_some_and(|t| t < 0.46) || pending_alpha > 0.005 {
        anim.request_frame();
    }
    let single_seg = v.segments.len() <= 1;
    let track_col = p.track;
    let accent = p.accent;
    let green = p.green;
    let bar = gpui::canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let bw = f32::from(bounds.size.width);
            let bh = f32::from(bounds.size.height);
            if bw <= 0.0 || bh <= 0.0 {
                return;
            }
            let cr = (bh * 0.5).min(3.0);
            w.paint_quad(gpui::fill(bounds, rgb(track_col)).corner_radii(px(cr)));
            if let Some(t) = done_since {
                let fw = (bw * f).max(0.0);
                if fw > 0.5 {
                    let fill_rect = Bounds::new(bounds.origin, size(px(fw), bounds.size.height));
                    let c = anim::blend_rgb(
                        green,
                        accent,
                        anim::ease_out_cubic(t / 0.2),
                    );
                    w.paint_quad(gpui::fill(fill_rect, rgb(c)).corner_radii(px(cr)));
                    let g = t / 0.46;
                    if (0.0..1.0).contains(&g) {
                        let cx = f32::from(bounds.left()) - 40.0
                            + anim::ease_in_out_cubic(g) * (bw + 80.0);
                        anim::paint_glow_band(w, fill_rect, cx, 40.0, 0.32 * (1.0 - g));
                    }
                }
            } else if done {
                w.paint_quad(gpui::fill(bounds, rgb(col)).corner_radii(px(cr)));
            } else if size_bytes == 0 {
                if running {
                    anim::paint_indeterminate(w, bounds, time, col, 1.0);
                }
            } else if single_seg {
                let fw = bw * f;
                if fw > 0.5 {
                    let rect = Bounds::new(bounds.origin, size(px(fw), bounds.size.height));
                    w.paint_quad(gpui::fill(rect, rgb(col)).corner_radii(px(cr)));
                }
            } else {
                let left = f32::from(bounds.left());
                w.with_content_mask(Some(gpui::ContentMask { bounds }), |w| {
                    for &(a, b, active) in &segs {
                        let x0 = left + a * bw;
                        let x1 = (left + b * bw).max(x0 + 1.0);
                        let rect = Bounds::new(
                            gpui::point(px(x0), bounds.top()),
                            size(px(x1 - x0), bounds.size.height),
                        );
                        let color = if active {
                            anim::with_alpha(col, 1.0)
                        } else {
                            anim::with_alpha(col, 0.8)
                        };
                        w.paint_quad(gpui::fill(rect, color));
                    }
                });
            }
            if pending_alpha > 0.005 {
                anim::paint_indeterminate(w, bounds, time, accent, pending_alpha);
            }
        },
    )
    .size_full();
    (div().w_full().h(px(height)).flex_shrink_0().child(bar), f)
}

fn progress_bar(v: &TaskView, p: Pal, anim: &anim::Animator, height: f32) -> (Div, f32) {
    progress_bar_ext(v, p, anim, height, 0.0)
}

fn indeterminate_bar(p: Pal, anim: &anim::Animator, height: f32) -> Div {
    let time = anim.time();
    let track = p.track;
    let accent = p.accent;
    anim.request_frame();
    div().w_full().h(px(height)).flex_shrink_0().child(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                let bh = f32::from(bounds.size.height);
                let cr = (bh * 0.5).min(3.0);
                w.paint_quad(gpui::fill(bounds, rgb(track)).corner_radii(px(cr)));
                anim::paint_indeterminate(w, bounds, time, accent, 1.0);
            },
        )
        .size_full(),
    )
}

#[allow(dead_code)]
pub(super) mod ic {
    pub const ARROW_SQUARE_OUT: &str = "\u{E5DE}";
    pub const COPY: &str = "\u{E1CA}";
    pub const ARROWS_HORIZONTAL: &str = "\u{EB06}";
    pub const APP_WINDOW: &str = "\u{E5DA}";
    pub const ARROW_CLOCKWISE: &str = "\u{E036}";
    pub const ARROW_DOWN: &str = "\u{E03E}";
    pub const CARET_DOWN: &str = "\u{E136}";
    pub const CARET_RIGHT: &str = "\u{E13A}";
    pub const DISC: &str = "\u{E564}";
    pub const DOWNLOAD_SIMPLE: &str = "\u{E20C}";
    pub const FILE: &str = "\u{E230}";
    pub const FILE_AUDIO: &str = "\u{EA20}";
    pub const FILE_CODE: &str = "\u{E914}";
    pub const FILE_IMAGE: &str = "\u{EA24}";
    pub const FILE_PDF: &str = "\u{E702}";
    pub const FILE_TEXT: &str = "\u{E23A}";
    pub const FILE_VIDEO: &str = "\u{EA22}";
    pub const FILE_X: &str = "\u{E23C}";
    pub const FILE_ZIP: &str = "\u{E958}";
    pub const FOLDER_OPEN: &str = "\u{E256}";
    pub const GEAR_SIX: &str = "\u{E272}";

    pub const HARD_DRIVES: &str = "\u{E2A0}";
    pub const INFO: &str = "\u{E2CE}";
    pub const LINK: &str = "\u{E2E2}";
    pub const MINUS: &str = "\u{E32A}";
    pub const PAUSE: &str = "\u{E39E}";
    pub const PLAY: &str = "\u{E3D0}";
    pub const PUZZLE_PIECE: &str = "\u{E596}";
    pub const SQUARE: &str = "\u{E45E}";
    pub const TRASH: &str = "\u{E4A6}";
    pub const X: &str = "\u{E4F6}";
}
const TASK_HEIGHT: f32 = 46.;

fn visible_rows(count: usize, top: f32, height: f32, stride: f32) -> std::ops::Range<usize> {
    const BUFFER: f32 = 3.;
    let first = ((top / stride).floor() - BUFFER) as usize;
    let end = (((top + height) / stride).ceil() + BUFFER) as usize;
    // Leave the final viewport populated while GPUI clamps offsets after a filter change.
    let last_page = count.saturating_sub((height / stride).ceil() as usize + 1);
    first.min(last_page)..end.min(count)
}

fn file_glyph(name: &str, p: &Pal) -> (&'static str, u32) {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst" | "cab" => {
            (ic::FILE_ZIP, 0xd6a03c)
        }
        "exe" | "msi" | "msix" | "appx" | "apk" | "dmg" | "pkg" | "deb" | "rpm" | "appimage" => {
            (ic::APP_WINDOW, p.accent)
        }
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "flv" | "wmv" | "m4v" | "ts" => {
            (ic::FILE_VIDEO, 0xa078e6)
        }
        "mp3" | "flac" | "wav" | "aac" | "ogg" | "m4a" | "opus" | "ape" => {
            (ic::FILE_AUDIO, 0xe1699b)
        }
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "avif" | "heic" | "ico" => {
            (ic::FILE_IMAGE, 0x46af73)
        }
        "pdf" => (ic::FILE_PDF, 0xde5050),
        "iso" | "img" | "vhd" | "vhdx" | "esd" | "wim" => (ic::DISC, 0x3ca5be),
        "txt" | "md" | "log" | "csv" | "json" | "xml" | "doc" | "docx" | "xls" | "xlsx" | "ppt"
        | "pptx" => (ic::FILE_TEXT, p.weak),
        "js" | "py" | "rs" | "go" | "c" | "cpp" | "h" | "java" | "sh" | "ps1" | "bat" => {
            (ic::FILE_CODE, p.weak)
        }
        _ => (ic::FILE, p.weak),
    }
}

pub(super) fn icon(glyph: &'static str, sz: f32) -> Div {
    div()
        .font_family("Phosphor")
        .font_weight(FontWeight::NORMAL)
        .text_size(px(sz))
        .line_height(px(sz))
        .child(glyph)
}
impl Desktop {
    fn file_icon(&self, id: Uuid, name: &str, p: Pal, sz: f32) -> Div {
        let slot = row().size(px(sz)).flex_shrink_0().justify_center();
        #[cfg(windows)]
        if let Some(image) = self.file_icons.get(id) {
            return slot.child(gpui::img(image).size_full());
        }
        #[cfg(not(windows))]
        let _ = id;
        let (glyph, color) = file_glyph(name, &p);
        slot.child(icon(glyph, sz).text_color(rgb(color)))
    }
}

fn browser_logo(browser: &Browser, sz: f32) -> impl IntoElement {
    static CHROME: std::sync::OnceLock<Arc<gpui::Image>> = std::sync::OnceLock::new();
    static EDGE: std::sync::OnceLock<Arc<gpui::Image>> = std::sync::OnceLock::new();
    let (cache, data) = if browser.key == "edge" {
        (
            &EDGE,
            include_bytes!("../../../assets/msedge.png").as_slice(),
        )
    } else {
        (
            &CHROME,
            include_bytes!("../../../assets/chrome.png").as_slice(),
        )
    };
    gpui::img(
        cache
            .get_or_init(|| {
                Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    data.to_vec(),
                ))
            })
            .clone(),
    )
    .size(px(sz))
}
pub(super) fn logo(sz: f32) -> impl IntoElement {
    static LOGO: std::sync::OnceLock<Arc<gpui::Image>> = std::sync::OnceLock::new();
    gpui::img(
        LOGO.get_or_init(|| {
            Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                include_bytes!("../../../assets/icon.png").to_vec(),
            ))
        })
        .clone(),
    )
    .size(px(sz))
}
fn tool(
    cx: &Cx,
    id: impl Into<ElementId>,
    g: &'static str,
    action: impl Fn(&mut Desktop, &mut Window, &mut Cx) + 'static,
) -> Stateful<Div> {
    button(cx, id, g, action)
        .font_family("Phosphor")
        .font_weight(FontWeight::NORMAL)
        .text_size(px(16.))
        .size(px(26.))
        .p_0()
        .bg(rgba(0))
}
// Only changes to list membership, metadata or the search text require a
// new index. Progress and animation frames reuse these immutable row lists.
pub(super) struct DownloadRows {
    query: String,
    indices: [Vec<usize>; 3],
    ids: [Arc<[Uuid]>; 3],
}

impl DownloadRows {
    fn build(views: &[Arc<TaskView>], query: &str) -> Self {
        let mut indices: [Vec<usize>; 3] = Default::default();
        let needle = query.to_lowercase();
        let filter = !needle.is_empty() && !needle.contains("://");
        for (i, v) in views.iter().enumerate() {
            if filter && !v.filename.to_lowercase().contains(&needle) && !v.host.to_lowercase().contains(&needle) {
                continue;
            }
            let group = match v.status {
                Status::Failed => 1,
                Status::Completed => 2,
                _ => 0,
            };
            indices[group].push(i);
        }
        // Completed tasks already follow snapshot order (newest finish first).
        for rows in &mut indices[..2] {
            rows.sort_by_key(|&i| std::cmp::Reverse(views[i].created_at));
        }
        let ids = std::array::from_fn(|g| {
            if g == 0 { Arc::default() } else { indices[g].iter().map(|&i| views[i].id).collect() }
        });
        Self { query: query.to_owned(), indices, ids }
    }
}

#[derive(Clone)]
enum RemoveTarget {
    Group(Arc<[Uuid]>),
    Trash,
}

pub(super) struct RemoveMenu {
    target: RemoveTarget,
    position: gpui::Point<gpui::Pixels>,
    focus: gpui::FocusHandle,
    confirming: bool,
    opened: Option<Instant>,
}

fn remove_button(
    cx: &Cx,
    id: impl Into<ElementId>,
    label: &'static str,
    target: RemoveTarget,
) -> Stateful<Div> {
    row()
        .id(id)
        .cursor_pointer()
        .size(px(26.))
        .justify_center()
        .rounded_md()
        .hover(|d| d.bg(rgba(0x88888826)))
        .child(icon(ic::TRASH, 16.))
        .tooltip(hint(label))
        .on_click(cx.listener(move |a, e: &gpui::ClickEvent, w, cx| {
            cx.stop_propagation();
            let focus = cx.focus_handle();
            w.focus(&focus, cx);
            a.remove_menu = Some(RemoveMenu {
                target: target.clone(),
                position: e.position() + gpui::point(px(10.), px(13.)),
                focus,
                confirming: false,
                opened: menu::menu_motion(cx).then(Instant::now),
            });
            cx.notify();
        }))
}

impl Desktop {
    fn removal_menu(&self, menu: &RemoveMenu, p: Pal, window: &Window, cx: &Cx) -> impl IntoElement + use<> {
        let style = MenuStyle::new(p);
        let t = MenuStyle::progress(menu.opened, window);
        let labels = match &menu.target {
            RemoveTarget::Group(_) => [
                "清除全部，保留文件",
                "清除全部，文件移到回收站",
                "清除全部并彻底删除文件",
            ],
            RemoveTarget::Trash => ["只清空记录，保留文件", "文件移到系统回收站", "彻底删除文件"],
        };
        let width = if tr(labels[0]).is_ascii() { 298. } else { 212. };
        let mut list = style.panel("remove-menu", width, t, Some(menu.position))
            .track_focus(&menu.focus)
            .on_mouse_down_out(cx.listener(|a, _, _, cx| {
                a.remove_menu = None;
                cx.notify();
            }))
            .on_key_down(cx.listener(|a, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    a.remove_menu = None;
                    cx.notify();
                }
            }));
        if menu.confirming {
            list = list.child(p.sub(tr(labels[2])).px_2().py_1()).child(
                row()
                    .justify_end()
                    .child(button(cx, "cancel", tr("取消"), |a, _, _| {
                        a.remove_menu = None
                    }))
                    .child(
                        button(cx, "delete-confirm", tr("彻底删除"), |a, _, cx| {
                            a.apply_removal(RemoveMode::DeleteFiles, cx)
                        })
                        .text_color(rgb(p.red)),
                    ),
            );
        } else {
            for (i, (label, mode)) in labels
                .into_iter()
                .zip([
                    RemoveMode::KeepFiles,
                    RemoveMode::TrashFiles,
                    RemoveMode::DeleteFiles,
                ])
                .enumerate()
            {
                let danger = mode == RemoveMode::DeleteFiles;
                if danger {
                    list = list.child(style.divider());
                }
                let glyph = match mode {
                    RemoveMode::KeepFiles => ic::FOLDER_OPEN,
                    RemoveMode::TrashFiles => ic::TRASH,
                    RemoveMode::DeleteFiles => ic::FILE_X,
                };
                list = list.child(
                    style.item(("remove-mode", i), danger, None)
                        .child(icon(glyph, 16.).text_color(rgb(if danger { style.danger } else { style.glyph })))
                        .child(tr(label))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            cx.stop_propagation();
                            if mode == RemoveMode::DeleteFiles {
                                if let Some(menu) = a.remove_menu.as_mut() {
                                    menu.confirming = true;
                                }
                                cx.notify();
                            } else {
                                a.apply_removal(mode, cx);
                            }
                        })),
                );
            }
        }
        gpui::deferred(
            gpui::anchored()
                .anchor(gpui::Anchor::TopRight)
                .position(menu.position)
                .snap_to_window_with_margin(px(8.))
                .child(list),
        )
        .priority(3)
    }

    fn apply_removal(&mut self, mode: RemoveMode, cx: &mut Cx) {
        let Some(menu) = self.remove_menu.take() else {
            return;
        };
        match menu.target {
            RemoveTarget::Group(ids) => {
                if self.page == Page::Downloads
                    && ids.len() == self.views.len()
                    && self.handoff_fails.is_empty()
                {
                    self.anim.mark_welcome_transition();
                }
                if self.selected.is_some_and(|id| ids.contains(&id)) {
                    self.selected = None;
                }
                let engine = self.engine.clone();
                let tx = self.tx.clone();
                self.rt.spawn(async move {
                    engine.remove_many(&ids, mode).await;
                    let _ = tx.try_send(Signal::Refresh);
                });
            }
            RemoveTarget::Trash => {
                let engine = self.engine.clone();
                let tx = self.tx.clone();
                self.rt.spawn_blocking(move || {
                    engine.clear_deleted(mode);
                    let _ = tx.try_send(Signal::Refresh);
                });
            }
        }
        self.refresh(cx);
        cx.notify();
    }

    pub(super) fn render(&mut self, popup: Option<Uuid>, window: &mut Window, cx: &mut Cx) -> Div {
        let mut p = Pal::new(window, self.accent);
        if popup.is_none() && self.page == Page::Settings {
            p = settings::palette(p);
        }
        tracing::trace!(target:"gagadown_ui",popup=popup.is_some(),tasks=self.views.len(),"render");
        let mut font = gpui::font("Inter");
        #[cfg(windows)]
        {
            font.fallbacks = Some(gpui::FontFallbacks::from_fonts(vec![
                "Microsoft YaHei UI".into(),
                "Microsoft YaHei".into(),
            ]));
        }
        #[cfg(not(windows))]
        {
            font.fallbacks = Some(gpui::FontFallbacks::from_fonts(vec![
                "Noto Sans CJK SC".into(),
            ]));
        }
        let root = div()
            .relative()
            .flex()
            .size_full()
            .bg(rgb(p.bg))
            .text_color(rgb(p.text))
            .text_size(px(14.))
            .line_height(px(21.))
            .font(font);
        let root = root.flex_col();
        let title = self.title(p, popup, cx);
        if let Some(key) = popup {
            let out = root.child(title).child(self.popup(key, p, cx));
            if self.anim.take_frame() {
                window.request_animation_frame();
            }
            return out;
        }
        let has_modal = self.dev_warning || self.report.is_some() || self.removing.is_some();
        let modal_alpha = if has_modal {
            match self.anim.modal_step() {
                Some(a) => Some(a),
                None => {
                    self.dev_warning = false;
                    self.report = None;
                    self.removing = None;
                    None
                }
            }
        } else {
            self.anim.modal_reset();
            None
        };
        let modal = modal_alpha.is_some();
        if modal || self.page != Page::Downloads {
            self.task_menu = None;
        }
        let page = match self.page {
            Page::Downloads => self.downloads(p, window, cx),
            Page::Settings => self.settings(p, cx),
            Page::Cache => self.cache_page(p, window, cx),
            Page::Extension => self.extension(p, cx),
            Page::Trash => self.trash(p, window, cx),
        };
        let (page_dy, page_alpha) = self.anim.page_enter();
        let welcome = self.page == Page::Downloads
            && self.views.is_empty()
            && self.handoff_fails.is_empty();
        let mut main = col().flex_1().h_full();
        if self.page == Page::Downloads {
            if let Some(v) = self
                .views
                .iter()
                .find(|v| {
                    Some(v.id) == self.selected
                        && matches!(v.status, Status::Running | Status::Paused)
                })
                .or_else(|| {
                    self.views
                        .iter()
                        .filter(|v| v.status == Status::Running)
                        .max_by_key(|v| v.created_at)
                })
                .or_else(|| {
                    self.views
                        .iter()
                        .filter(|v| v.status == Status::Paused && !v.history.is_empty())
                        .max_by_key(|v| v.created_at)
                })
            {
                let last_bits = v.history.last().copied().unwrap_or_default().to_bits();
                let (slide, grow) = self.anim.graph_slide(
                    v.id,
                    v.history.len(),
                    last_bits,
                    v.status == Status::Running,
                );
                main = main.child(self.hero(v, p, cx, slide, grow));
            }
        }
        main = main.child(
            col()
                .id(("page", self.page as usize))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .when(self.page == Page::Downloads, |d| {
                    d.track_scroll(&self.downloads_scroll)
                })
                .when(self.page == Page::Trash, |d| d.track_scroll(&self.trash_scroll))
                .when(self.page == Page::Cache, |d| d.track_scroll(&self.cache_scroll))
                .when(self.page == Page::Settings, |d| d.px(px(24.)))
                .when(
                    !matches!(self.page, Page::Downloads | Page::Settings | Page::Cache),
                    |d| d.p(px(17.)),
                )
                .when(welcome, |d| d.justify_center())
                .child(
                    div()
                        .relative()
                        .w_full()
                        .when(welcome, |d| d.flex().flex_col().flex_1())
                        .top(px(page_dy))
                        .opacity(page_alpha)
                        .child(page),
                ),
        );
        let mut content = row()
            .gap_0()
            .flex_1()
            .min_h_0()
            .child(self.sidebar(p, window, cx, modal))
            .child(main);
        let detail_active = if self.page == Page::Downloads {
            self.selected
        } else {
            None
        };
        if let Some((detail_id, detail_t)) = self.anim.detail_panel(detail_active)
            && let Some(v) = self.views.iter().find(|v| v.id == detail_id)
        {
            let full_w = self.detail_width.min(
                (f32::from(window.viewport_size().width) - 480.).max(260.),
            );
            let cur_w = (full_w * detail_t).max(0.0);
            content = content.child(
                div()
                    .w(px(cur_w))
                    .flex_shrink_0()
                    .h_full()
                    .overflow_hidden()
                    .opacity(detail_t)
                    .child(
                        col()
                            .w(px(full_w))
                            .flex_shrink_0()
                            .h_full()
                            .border_l_1()
                            .border_color(rgb(p.line))
                            .relative()
                            .child(
                                row()
                                    .h(px(35.))
                                    .px_3()
                                    .justify_between()
                                    .child(tr("详情"))
                                    .child(tool(cx, "close-detail", ic::X, |a, _, _| {
                                        a.selected = None
                                    })),
                            )
                            .child(
                                col()
                                    .id(format!("detail-{}", v.id))
                                    .flex_1()
                                    .overflow_y_scroll()
                                    .child(self.detail(v, p, cx)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .w(px(5.))
                                    .h_full()
                                    .cursor(gpui::CursorStyle::ResizeLeftRight)
                                    .on_mouse_down(
                                        gpui::MouseButton::Left,
                                        cx.listener(|a, _, _, _| a.resizing = true),
                                    ),
                            ),
                    ),
            );
        }
        let mut root = root
            .child(title)
            .child(content)
            .child(self.footer(p))
            .when_some(self.task_menu.as_ref(), |d, menu| {
                d.child(self.task_menu(menu, p, window, cx))
            })
            .when_some(self.remove_menu.as_ref(), |d, menu| {
                d.child(self.removal_menu(menu, p, window, cx))
            })
            .on_scroll(cx.listener(|a, _, _, cx| {
                if a.remove_menu.take().is_some() || a.task_menu.take().is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|a, e: &gpui::MouseMoveEvent, w, cx| {
                a.drag_setting(e, cx);
                if a.resizing {
                    if e.pressed_button == Some(gpui::MouseButton::Left) {
                        a.detail_width =
                            f32::from(w.viewport_size().width - e.position.x).clamp(260., 560.);
                        cx.notify();
                    } else {
                        a.resizing = false;
                    }
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|a, _, _, _| a.resizing = false),
            );
        self.toasts
            .retain(|(_, at, _, _)| at.elapsed().as_secs_f32() < 4.0);
        if !self.toasts.is_empty() {
            // Wake once for the exit instead of repainting throughout the toast lifetime.
            for &(seq, at, _, _) in &self.toasts {
                if seq <= self.toast_scheduled {
                    continue;
                }
                self.toast_scheduled = seq;
                let delay = Duration::from_millis(3860).saturating_sub(at.elapsed());
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(delay).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                }).detach();
            }
            root = root.child(self.toasts_overlay(p));
        }
        if let Some(alpha) = modal_alpha {
            let dismissable = !self.dev_warning;
            let removal = self.removing.is_some() && self.report.is_none() && !self.dev_warning;
            let dim = if removal { 0.43 } else { 0.40 };
            let modal_w = if self.dev_warning {
                460.
            } else if self.report.is_some() {
                560.
            } else {
                408.
            };
            root = root.child(
                div()
                    .id("modal-backdrop")
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(anim::with_alpha(0x000000, dim * alpha))
                    .occlude()
                    .when(dismissable, |d| {
                        d.on_click(cx.listener(|a, _, _, cx| {
                            a.anim.modal_close();
                            cx.notify();
                        }))
                    })
                    .child(
                        div()
                            .id("modal-card")
                            .w(px(modal_w))
                            .max_w(relative(0.9))
                            .opacity(alpha)
                            .relative().top(px((1.0 - alpha) * 4.0))
                            .when(removal, |d| {
                                d.track_focus(&self.remove_focus)
                                    .on_key_down(cx.listener(|a, e: &gpui::KeyDownEvent, _, cx| {
                                        a.remove_key(e, cx);
                                    }))
                            })
                            .on_click(|_, _, cx| cx.stop_propagation())
                            .child(self.dialog(p, cx)),
                    ),
            );
        }
        #[cfg(target_os = "linux")]
        let root = root.child(
            div()
                .absolute()
                .bottom_0()
                .right_0()
                .size(px(10.))
                .on_mouse_down(gpui::MouseButton::Left, |_, w, _| {
                    w.start_window_resize(gpui::ResizeEdge::BottomRight)
                }),
        );
        if self.anim.take_frame() {
            window.request_animation_frame();
        }
        root
    }
    fn search(&self, p: Pal, cx: &Cx, big: bool) -> Div {
        row()
            .bg(rgb(p.input))
            .rounded(px(if big { 9. } else { 6. }))
            .h(px(if big { 46. } else { 24. }))
            .pl(px(if big { 14. } else { 8. }))
            .pr_1()
            .gap_2()
            .child(icon(ic::LINK, 14.).text_color(rgb(p.weak)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(self.input.clone())
                    .on_key_down(cx.listener(|a, e: &gpui::KeyDownEvent, w, cx| {
                        match e.keystroke.key.as_str() {
                            "enter" => {
                                a.add_input(w, cx);
                                a.refresh(cx);
                            }
                            "escape" => a.input.update(cx, |f, cx| f.reset(w, cx)),
                            _ => {}
                        }
                    })),
            )
            .child(
                tool(cx, "add", ic::ARROW_DOWN, |a, w, cx| {
                    a.add_input(w, cx);
                    a.refresh(cx);
                })
                .size(px(if big { 34. } else { 22. })),
            )
    }
    fn title(&self, p: Pal, key: Option<Uuid>, cx: &Cx) -> Div {
        let small = key.is_some();
        let drag = || {
            div()
                .flex_1()
                .h_full()
                .window_control_area(gpui::WindowControlArea::Drag)
                .on_mouse_down(gpui::MouseButton::Left, move |e, w, _| {
                    if !small && e.click_count == 2 {
                        w.zoom_window()
                    } else {
                        w.start_window_move()
                    }
                })
        };
        let mut title = row()
            .gap_0()
            .h(px(if small { 32. } else { 36. }))
            .flex_shrink_0()
            .bg(rgb(if small { p.bg } else { p.chrome }))
            .text_color(rgb(p.text))
            .when(!small, |d| d.border_b_1().border_color(rgb(p.line)))
            .child(
                drag()
                    .flex()
                    .items_center()
                    .pl(px(if small { 10. } else { 16. }))
                    .gap_3()
                    .text_size(px(12.5))
                    .text_color(rgb(p.weak))
                    .child(logo(if small { 14. } else { 16. }))
                    .child("GaGaDown"),
            );
        if !small {
            if self.page == Page::Downloads
                && (!self.views.is_empty() || !self.handoff_fails.is_empty())
                && !self.dev_warning
                && self.report.is_none()
                && self.removing.is_none()
            {
                title = title.child(self.search(p, cx, false).w(relative(0.42)).max_w(px(560.)));
            }
            let mut right = row().flex_1().gap_0().h_full().child(drag());
            let stage = self.update.lock().clone();
            if matches!(
                stage,
                update::Stage::Found(..)
                    | update::Stage::Downloading(_)
                    | update::Stage::Installing
                    | update::Stage::Installed
            ) {
                let ulabel = self.update_label();
                let (fill_frac, installing) = match &stage {
                    update::Stage::Found(..) => (0.0f32, false),
                    update::Stage::Downloading(pct) => (
                        self.anim
                            .spring(anim::AnimKey::UpdateFill, *pct as f32 / 100.0, 20.0, 0.0)
                            .clamp(0.0, 1.0),
                        false,
                    ),
                    update::Stage::Installing => {
                        self.anim.request_frame();
                        (1.0, !self.anim.reduced())
                    }
                    update::Stage::Installed => (1.0, false),
                    _ => (0.0, false),
                };
                let time = self.anim.time();
                let accent = p.accent;
                let pill_bg = anim::with_alpha(p.input, 0.45);
                let label_for_paint = ulabel.clone();
                right = right.child(
                    row()
                        .id("update")
                        .relative()
                        .cursor_pointer()
                        .flex_shrink_0()
                        .h(px(22.))
                        .mr_2()
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(accent))
                        .bg(pill_bg)
                        .overflow_hidden()
                        .hover(|s| s.opacity(0.88))
                        .active(|s| s.opacity(0.72))
                        .child(
                            div()
                                .opacity(0.)
                                .px(px(10.))
                                .text_size(px(11.5))
                                .line_height(px(20.))
                                .child(ulabel),
                        )
                        .child(
                            gpui::canvas(
                                |_, _, _| (),
                                move |bounds, _, w, cx| {
                                    let bw = f32::from(bounds.size.width);
                                    let bh = f32::from(bounds.size.height);
                                    if bw <= 0.0 || bh <= 0.0 {
                                        return;
                                    }
                                    let cr = bh * 0.5;
                                    let font = w.text_style().font();
                                    let text: SharedString = label_for_paint.clone().into();
                                    let fg_run = gpui::TextRun {
                                        len: text.len(),
                                        font: font.clone(),
                                        color: gpui::Hsla::from(rgb(accent)),
                                        background_color: None,
                                        underline: None,
                                        strikethrough: None,
                                    };
                                    let fg_line = w.text_system().shape_line(
                                        text.clone(),
                                        px(11.5),
                                        &[fg_run],
                                        None,
                                    );
                                    let text_origin = gpui::point(
                                        bounds.left() + (bounds.size.width - fg_line.width) * 0.5,
                                        bounds.top() + px((bh - 15.0) * 0.5),
                                    );
                                    let cut_w = (bw * fill_frac).clamp(0.0, bw);
                                    if cut_w > 0.5 {
                                        let cut = Bounds::new(
                                            bounds.origin,
                                            size(px(cut_w), bounds.size.height),
                                        );
                                        w.with_content_mask(
                                            Some(gpui::ContentMask { bounds: cut }),
                                            |w| {
                                                w.paint_quad(
                                                    gpui::fill(bounds, rgb(accent))
                                                        .corner_radii(px(cr)),
                                                );
                                                if installing {
                                                    let ph = ((time % 1.6) / 1.35) as f32;
                                                    if ph < 1.0 {
                                                        let half = (bw * 0.25).clamp(18.0, 44.0);
                                                        let cx_pos = f32::from(bounds.left()) - half
                                                            + anim::ease_in_out_cubic(ph)
                                                                * (bw + 2.0 * half);
                                                        anim::paint_glow_band(
                                                            w, bounds, cx_pos, half, 0.22,
                                                        );
                                                    }
                                                }
                                                let inv_run = gpui::TextRun {
                                                    len: text.len(),
                                                    font: font.clone(),
                                                    color: gpui::Hsla::from(rgb(0xffffff)),
                                                    background_color: None,
                                                    underline: None,
                                                    strikethrough: None,
                                                };
                                                let inv_line = w.text_system().shape_line(
                                                    text.clone(),
                                                    px(11.5),
                                                    &[inv_run],
                                                    None,
                                                );
                                                let _ = inv_line.paint(
                                                    text_origin,
                                                    px(15.),
                                                    gpui::TextAlign::Left,
                                                    None,
                                                    w,
                                                    cx,
                                                );
                                            },
                                        );
                                    }
                                    if cut_w < bw - 0.5 {
                                        let rest = Bounds::new(
                                            gpui::point(
                                                bounds.left() + px(cut_w),
                                                bounds.top(),
                                            ),
                                            size(px(bw - cut_w), bounds.size.height),
                                        );
                                        w.with_content_mask(
                                            Some(gpui::ContentMask { bounds: rest }),
                                            |w| {
                                                let _ = fg_line.paint(
                                                    text_origin,
                                                    px(15.),
                                                    gpui::TextAlign::Left,
                                                    None,
                                                    w,
                                                    cx,
                                                );
                                            },
                                        );
                                    }
                                },
                            )
                            .absolute()
                            .inset_0(),
                        )
                        .on_click(cx.listener(|a, _, _, cx| {
                            cx.stop_propagation();
                            a.start_update();
                            cx.notify();
                        })),
                );
            }
            title = title.child(
                right
                    .child(
                        tool(cx, "min", ic::MINUS, |_, w, _| w.minimize_window())
                            .w(px(46.))
                            .h_full()
                            .rounded_none(),
                    )
                    .child(
                        tool(cx, "zoom", ic::SQUARE, |_, w, _| w.zoom_window())
                            .w(px(46.))
                            .h_full()
                            .rounded_none(),
                    )
                    .child(self.close_button(key, cx)),
            );
            return title;
        }
        title.child(self.close_button(key, cx))
    }
    fn close_button(&self, key: Option<Uuid>, cx: &Cx) -> Stateful<Div> {
        row()
            .id("close-window")
            .justify_center()
            .cursor_pointer()
            .child(icon(ic::X, 16.))
            .on_click(cx.listener(move |a, _, w, cx| {
                a.closing(key, w, cx);
                w.remove_window();
                cx.notify();
            }))
            .w(px(46.))
            .h_full()
            .rounded_none()
            .hover(|s| s.bg(rgb(0xc42b1c)).text_color(rgb(0xffffff)))
    }
    fn footer(&self, p: Pal) -> Div {
        let ProgressStats { running, queued, done, total, .. } = self.stats;
        let busy = running > 0;
        let mut bar = row()
            .flex_shrink_0()
            .h(px(22.))
            .px(px(10.))
            .text_size(px(12.))
            .bg(rgb(if busy { p.accent } else { p.chrome }))
            .text_color(rgb(if busy { 0xffffff } else { p.weak }))
            .child(icon(ic::ARROW_DOWN, 12.))
            .child(speed(self.stats.speed));
        if busy {
            bar = bar.child(trf("{} 个下载中", &[&running]));
        }
        if queued > 0 {
            bar = bar.child(trf("{} 个排队", &[&queued]));
        }
        if total > 0 {
            let target = (done as f32 / total as f32).min(1.);
            let f = self
                .anim
                .spring(anim::AnimKey::FooterFrac, target, 24.0, target)
                .clamp(0.0, 1.0);
            bar = bar
                .child(div().flex_1())
                .child(format!("{:.0}%", f * 100.))
                .child(
                    div()
                        .w(px(120.))
                        .h(px(4.))
                        .rounded_full()
                        .bg(rgba(0xffffff55))
                        .child(
                            div()
                                .h_full()
                                .w(relative(f))
                                .rounded_full()
                                .bg(rgb(0xffffff)),
                        ),
                );
        }
        bar
    }
    fn sidebar(&self, p: Pal, window: &Window, cx: &Cx, modal: bool) -> Div {
        let sidebar_h = (f32::from(window.viewport_size().height) - 36. - 22.).max(248.);
        let target_y = match self.page {
            Page::Downloads => 4. + 24.,
            Page::Trash => 4. + 72.,
            Page::Cache => 4. + 120.,
            Page::Extension => 4. + 168.,
            Page::Settings => sidebar_h - 4. - 24.,
        };
        let (ind_top, ind_h) = self.anim.nav_indicator(self.page, target_y);
        let mut bar = col()
            .relative()
            .w(px(48.))
            .flex_shrink_0()
            .h_full()
            .py_1()
            .border_r_1()
            .border_color(rgb(p.line));
        for (page, label, g) in [
            (Page::Downloads, "下载", ic::DOWNLOAD_SIMPLE),
            (Page::Trash, "回收站", ic::TRASH),
            (Page::Cache, "缓存", ic::HARD_DRIVES),
            (Page::Extension, "浏览器插件", ic::PUZZLE_PIECE),
            (Page::Settings, "设置", ic::GEAR_SIX),
        ] {
            if page == Page::Settings {
                bar = bar.child(div().flex_1());
            }
            let mut item = tool(cx, label, g, move |a, w, cx| {
                if modal {
                    return;
                }
                a.finish_number(true, cx);
                if a.dirty.is_some() {
                    a.save_settings(cx);
                }
                if a.page == Page::Settings && page != Page::Settings {
                    a.controls = Default::default();
                    a.fields.clear();
                }
                a.language_menu = false;
                a.remove_menu = None;
                a.anim.start_page_transition(a.page, page);
                a.page = page;
                if page == Page::Cache {
                    a.load_cache(None);
                }
                if page == Page::Downloads {
                    w.focus(&a.input.focus_handle(cx), cx);
                } else {
                    w.blur(cx);
                }
                a.refresh(cx);
            })
            .relative()
            .w_full()
            .h(px(48.))
            .tooltip(hint(label))
            .text_size(px(22.))
            .rounded_none()
            .text_color(rgb(p.weak));
            if self.page == page {
                item = item.text_color(rgb(p.text));
            }
            let n = self.stats.running;
            if page == Page::Downloads && n > 0 {
                item = item.child(
                    div()
                        .absolute()
                        .bottom_2()
                        .right_2()
                        .rounded_full()
                        .bg(rgb(p.accent))
                        .text_color(rgb(0xffffff))
                        .font(gpui::font("Inter"))
                        .line_height(px(15.))
                        .text_size(px(10.))
                        .px_1()
                        .child(n.to_string()),
                );
            }
            bar = bar.child(item);
        }
        bar.child(
            div()
                .absolute()
                .left_0()
                .top(px(ind_top))
                .h(px(ind_h))
                .w(px(2.))
                .bg(rgb(p.accent)),
        )
    }
    pub(super) fn update_label(&self) -> String {
        use update::Stage::*;
        match self.update.lock().clone() {
            Idle => tr("检查更新").into(),
            Checking => tr("正在检查…").into(),
            Found(tag, _) => trf("发现新版本 {}", &[&tag]),
            Downloading(n) => trf("正在下载… {}%", &[&n]),
            Installing => tr("正在安装…").into(),
            Installed => tr("重启完成更新").into(),
            UpToDate => tr("已是最新").into(),
            Failed(_) => tr("更新失败").into(),
        }
    }

    fn hero(&self, v: &TaskView, p: Pal, cx: &Cx, slide: f32, grow: f32) -> Div {
        let peak = v.history.iter().copied().fold(0f32, f32::max);
        let net = self
            .anim
            .spring(anim::AnimKey::TaskSpeed(v.id), v.speed as f32, 20.0, 0.0)
            .max(0.0) as f64;
        let transferring = matches!(v.phase, Some(Phase::Downloading) | None);
        let mut stats = row().gap_0().mt(px(12.));
        for (name, value) in [
            ("网络", if transferring { speed(net) } else { "—".into() }),
            ("峰值", speed(v.speed.max(peak as f64))),
            ("连接", format!("{} / {}", v.connections, v.target)),
        ] {
            stats = stats.child(
                col()
                    .flex_1()
                    .max_w(px(118.))
                    .child(p.sub(tr(name)).text_size(px(11.5)))
                    .child(value),
            );
        }
        let paused = v.status == Status::Paused;
        let id = v.id;
        let status = match (paused, v.phase) {
            (true, _) => tr("已暂停").to_owned(),
            (_, Some(Phase::Downloading) | None) => tr("正在下载").to_owned(),
            _ => meta_line(v, &p).0,
        };
        let eta = v
            .eta_secs
            .filter(|_| transferring)
            .map(|n| trf("剩余时间 {}", &[&dur(n)]))
            .unwrap_or_default();
        let (bar, f) = progress_bar(v, p, &self.anim, 5.);
        let amount = if v.size.is_some() {
            format!("{}   {:.0}%", of(v), f * 100.)
        } else {
            bytes(v.downloaded)
        };
        let left = col()
            .w(relative(0.46))
            .max_w(px(520.))
            .min_w(px(300.))
            .h_full()
            .child(
                row()
                    .child(self.file_icon(v.id, &v.filename, p, 16.))
                    .child(heading(v.filename.clone()).truncate().text_size(px(15.))),
            )
            .child(stats)
            .child(
                row()
                    .mt_2()
                    .justify_between()
                    .text_size(px(12.))
                    .child(status)
                    .child(p.sub(amount).text_size(px(12.))),
            )
            .child(bar)
            .child(
                row()
                    .mt_auto()
                    .justify_between()
                    .child(p.sub(eta))
                    .child(tool(
                        cx,
                        "hero-toggle",
                        if paused { ic::PLAY } else { ic::PAUSE },
                        move |a, _, cx| {
                            if let Some(v) = a.views.iter().find(|v| v.id == id).cloned() {
                                a.act(cx, &v, if paused { Act::Resume } else { Act::Pause });
                                a.refresh(cx);
                            }
                        },
                    )),
            );
        let samples = v.history[v.history.len().saturating_sub(60)..].to_vec();
        let raw_peak = samples.iter().copied().fold(1f32, f32::max);
        let max_scale = self
            .anim
            .spring(
                anim::AnimKey::GraphScale(v.id),
                raw_peak * 1.15,
                6.0,
                raw_peak * 1.15,
            )
            .max(1.0);
        let chart = gpui::canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                let bw = f32::from(bounds.size.width);
                let bh = f32::from(bounds.size.height);
                if bw <= 0.0 || bh <= 0.0 || samples.is_empty() {
                    return;
                }
                let step = bounds.size.width / 60.;
                let step_f = bw / 60.0;
                let off = 60 - samples.len();
                let mut path = gpui::PathBuilder::stroke(px(1.6));
                let mut area = gpui::PathBuilder::fill();
                let mut avg = 0.;
                let mut prev = bounds.origin;
                w.with_content_mask(Some(gpui::ContentMask { bounds }), |w| {
                    for (i, &value) in samples.iter().enumerate() {
                        let x = bounds.left() + step * ((off + i) as f32 + slide);
                        let height = px((value / max_scale * bh).min(bh));
                        let last = i + 1 == samples.len();
                        w.paint_quad(
                            gpui::fill(
                                Bounds::new(
                                    gpui::point(x + px(1.), bounds.bottom() - height),
                                    size((step - px(2.)).max(px(1.)), height),
                                ),
                                rgba((p.accent << 8) | if last { 0xcc } else { 0x80 }),
                            )
                            .corner_radii(px(1.)),
                        );
                        avg = if i == 0 {
                            value
                        } else {
                            avg * 0.7 + value * 0.3
                        };
                        let mut pt = gpui::point(
                            x + step * 0.5,
                            bounds.bottom() - px((avg / max_scale * bh).min(bh)),
                        );
                        if i == 0 {
                            path.move_to(pt);
                            area.move_to(gpui::point(pt.x, bounds.bottom()));
                        } else {
                            if last {
                                pt = prev + (pt - prev) * grow;
                            }
                            path.line_to(pt);
                        }
                        area.line_to(pt);
                        prev = pt;
                    }
                    if samples.len() > 1 {
                        area.line_to(gpui::point(prev.x, bounds.bottom()));
                        area.close();
                        if let Ok(shape) = area.build() {
                            w.paint_path(
                                shape,
                                gpui::linear_gradient(
                                    180.,
                                    gpui::linear_color_stop(rgba((p.green << 8) | 0x38), 0.),
                                    gpui::linear_color_stop(rgba(p.green << 8), 1.),
                                ),
                            );
                        }
                        if let Ok(line) = path.build() {
                            w.paint_path(line, rgb(p.green));
                        }
                    }
                    // Steam-style hover: highlight the bar under the pointer and show speed/age.
                    let pos = w.mouse_position();
                    if bounds.contains(&pos) {
                        let idx = ((f32::from(pos.x - bounds.left()) / step_f)
                            - slide
                            - off as f32)
                            .floor();
                        if idx >= 0.0 && (idx as usize) < samples.len() {
                            let idx = idx as usize;
                            let bx = bounds.left() + step * ((off + idx) as f32 + slide);
                            w.paint_quad(gpui::fill(
                                Bounds::new(
                                    gpui::point(bx, bounds.top()),
                                    size(step, bounds.size.height),
                                ),
                                anim::with_alpha(p.accent, 0.16),
                            ));
                            let ago = samples.len() - 1 - idx;
                            let tip: SharedString = if ago == 0 {
                                speed(samples[idx] as f64)
                            } else {
                                trf("{} · {} 秒前", &[&speed(samples[idx] as f64), &ago])
                            }
                            .into();
                            let run = gpui::TextRun {
                                len: tip.len(),
                                font: w.text_style().font(),
                                color: gpui::Hsla::from(rgb(p.text)),
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            };
                            let line = w.text_system().shape_line(tip, px(11.5), &[run], None);
                            let tw = f32::from(line.width) + 16.0;
                            let th = 22.0;
                            let left = f32::from(bounds.left());
                            let right = left + bw;
                            let top = f32::from(bounds.top());
                            let bottom = top + bh;
                            let px_x = f32::from(pos.x);
                            let px_y = f32::from(pos.y);
                            // Follow the mouse pointer in X and Y, flipping side near chart edges.
                            let tx = if px_x + 12.0 + tw <= right {
                                px_x + 12.0
                            } else {
                                (px_x - 12.0 - tw).clamp(left, (right - tw).max(left))
                            };
                            let ty = if px_y - th - 10.0 >= top {
                                px_y - th - 10.0
                            } else {
                                (px_y + 14.0).clamp(top, (bottom - th).max(top))
                            };
                            let outer = Bounds::new(gpui::point(px(tx), px(ty)), size(px(tw), px(th)));
                            let inner = Bounds::new(
                                gpui::point(px(tx + 1.0), px(ty + 1.0)),
                                size(px((tw - 2.0).max(0.0)), px((th - 2.0).max(0.0))),
                            );
                            w.paint_quad(gpui::fill(outer, rgb(p.line)).corner_radii(px(5.)));
                            w.paint_quad(gpui::fill(inner, rgb(p.chrome)).corner_radii(px(4.)));
                            let _ = line.paint(
                                gpui::point(px(tx + 8.0), px(ty + 3.5)),
                                px(15.),
                                gpui::TextAlign::Left,
                                None,
                                w,
                                cx,
                            );
                        }
                    }
                });
            },
        )
        .size_full();
        row()
            .h(px(156.))
            .flex_shrink_0()
            .px(px(20.))
            .pt(px(18.))
            .pb(px(6.))
            .gap(px(28.))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(left)
            .child(
                div()
                    .id("hero-chart")
                    .relative()
                    .flex_1()
                    .h_full()
                    .pb_3()
                    .overflow_hidden()
                    .on_hover(cx.listener(|_, _, _, cx| cx.notify()))
                    .on_mouse_move(cx.listener(|_, _, _, cx| cx.notify()))
                    .child(
                        p.sub(speed((max_scale / 1.15) as f64))
                            .absolute()
                            .top_0()
                            .right_0()
                            .text_size(px(11.)),
                    )
                    .child(chart),
            )
    }
    fn downloads(&self, p: Pal, window: &Window, cx: &Cx) -> Div {
        let input = self.input.read(cx).content.trim();
        let mut page = col().flex_shrink_0();
        if self.views.is_empty() && self.handoff_fails.is_empty() {
            let options = lang_options();
            let lang = options
                .iter()
                .find(|(v, _)| *v == self.draft.language)
                .map_or("", |(_, l)| *l);
            let open = self.language_menu;
            let style = MenuStyle::new(p);
            let eased = self.anim.animate_bool(anim::AnimKey::Menu("welcome-lang"), open, anim::MENU_SECS);
            let rot = std::f32::consts::PI * eased;
            let header = |expanded: bool| {
                row()
                    .id(("welcome-lang-hdr", expanded as usize))
                    .h(px(28.))
                    .flex_shrink_0()
                    .w_full()
                    .px_3()
                    .justify_between()
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .child(div().flex_1().truncate().child(lang))
                    .child(anim::caret_tri(rot, p.weak))
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.language_menu = !open;
                        cx.notify();
                    }))
            };
            let mut picker = div()
                .absolute()
                .top(px(16.))
                .right(px(16.))
                .w(px(140.))
                .h(px(30.))
                .child(
                    col()
                        .size_full()
                        .bg(rgb(p.input))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(rgb(p.line))
                        .child(header(false)),
                );
            if open {
                let mut menu = style.panel("welcome-lang-menu", 140., eased, None)
                    .on_mouse_down_out(cx.listener(|a, _, _, cx| {
                        a.language_menu = false;
                        cx.notify();
                    }))
                    .child(header(true))
                    .child(style.divider());
                for (i, (value, label)) in options.into_iter().enumerate() {
                    menu = menu.child(
                        style.item(("welcome-lang-opt", i), false, None)
                            .child(div().flex_1().truncate().child(label))
                            .when(self.draft.language == value, |d| d.child("✓"))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.language_menu = false;
                                app.draft.language = value;
                                app.save_settings(cx);
                                cx.notify();
                            })),
                    );
                }
                picker = picker.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .child(gpui::deferred(gpui::anchored().snap_to_window().child(menu)).priority(2)),
                );
            }
            return page
                .relative()
                .h_full()
                .min_h(px(355.))
                .items_center()
                .justify_center()
                .pb(px(75.))
                .child(logo(88.))
                .child(
                    heading(tr("欢迎使用 GaGaDown"))
                        .mt_5()
                        .line_height(px(30.))
                        .text_size(px(24.)),
                )
                .child(
                    p.sub(tr("粘贴下载链接，开始你的第一次下载"))
                        .mt_2()
                        .text_size(px(14.)),
                )
                .child(self.search(p, cx, true).mt_4().w(px(480.)))
                .child(
                    p.sub(tr("支持直接粘贴链接并按 Enter 开始"))
                        .mt_3()
                        .text_size(px(11.5)),
                )
                .child(picker);
        }
        let mut cache = self.rows.borrow_mut();
        if cache.as_ref().is_some_and(|rows| rows.query != input) {
            cache.take();
        }
        let groups = cache.get_or_insert_with(|| DownloadRows::build(&self.views, input));

        // Keep off-screen rows out of layout and hit testing during menu animations.
        // The two spacers preserve the scroll extent, including animated group heights.
        let scroll_top = -f32::from(self.downloads_scroll.offset().y);
        let viewport = f32::from(window.viewport_size().height);
        let mut y = 0.;
        for (group, label) in ["下载中", "失败", "已完成"].into_iter().enumerate() {
            let rows = &groups.indices[group];
            if rows.is_empty() && group == 1 {
                continue;
            }
            let group_open = !self.collapsed[group];
            let group_t = self
                .anim
                .animate_bool(anim::AnimKey::GroupOpen(group), group_open, 0.17);
            let caret_rot = -std::f32::consts::FRAC_PI_2 * (1.0 - group_t);
            let mut header = row().h(px(46.)).px(px(14.)).gap_1().child(
                row()
                    .id(("group", group))
                    .flex_1()
                    .h_full()
                    .cursor_pointer()
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.collapsed[group] = !a.collapsed[group];
                        cx.notify();
                    }))
                    .child(anim::caret_tri(caret_rot, p.weak))
                    .child(tr(label))
                    .child(
                        p.sub(rows.len().to_string())
                            .px_2()
                            .rounded_full()
                            .bg(rgb(p.track)),
                    ),
            );
            if !rows.is_empty() {
                if group == 0 {
                    header = header
                        .child(tool(cx, "resume-all", ic::PLAY, |a, _, cx| {
                            a.engine.resume_all();
                            a.refresh(cx);
                        }))
                        .child(tool(cx, "pause-all", ic::PAUSE, |a, _, cx| {
                            a.engine.pause_all();
                            a.refresh(cx);
                        }));
                } else {
                    if group == 1 {
                        header =
                            header.child(tool(cx, "retry-all", ic::ARROW_CLOCKWISE, |a, _, cx| {
                                a.engine.retry_failed();
                                a.refresh(cx);
                            }));
                    }
                    let ids = groups.ids[group].clone();
                    header = header.child(remove_button(
                        cx,
                        ("clear", group),
                        "清除全部",
                        RemoveTarget::Group(ids),
                    ));
                }
            }
            page = page.child(header);
            y += 46.;
            if !group_open && group_t <= 0.001 {
                continue;
            }
            let full_h = if rows.is_empty() {
                32.0
            } else {
                rows.len() as f32 * TASK_HEIGHT
            };
            let mut body = col().w_full().flex_shrink_0();
            if rows.is_empty() {
                body = body.child(
                    row()
                        .h(px(32.))
                        .pl(px(52.))
                        .child(p.sub(tr("暂无"))),
                );
            }
            let visible = visible_rows(rows.len(), scroll_top - y, viewport, TASK_HEIGHT);
            // Limit the reveal to one screen even for very long histories.
            let group_height = if group_t >= 0.999 { full_h } else { full_h.min(viewport) * group_t };
            y += group_height;
            let spacer = |n: usize| div().h(px(TASK_HEIGHT * n as f32)).flex_shrink_0();
            if visible.start > 0 {
                body = body.child(spacer(visible.start));
            }
            let (selected, hover) = if p.dark {
                (0x313131, 0x292929)
            } else {
                (0xebebeb, 0xf4f4f4)
            };
            for &index in &rows[visible.clone()] {
                let v = &self.views[index];
                let id = v.id;
                let mut actions = row().gap_1().justify_end();
                for (label, action) in task_menu::quick_actions(v) {
                    actions = actions.child(
                        tool(
                            cx,
                            format!("{label}-{id}"),
                            match action {
                                Act::Pause => ic::PAUSE,
                                Act::Resume | Act::Open => ic::PLAY,
                                Act::Reveal => ic::FOLDER_OPEN,
                                Act::Redownload => ic::ARROW_CLOCKWISE,

                                _ => ic::INFO,
                            },
                            move |a, _, cx| {
                                if let Some(v) = a.views.iter().find(|v| v.id == id).cloned() {
                                    a.act(cx, &v, action);
                                    a.refresh(cx);
                                }
                            },
                        )
                        .tooltip(hint(label)),
                    );
                }
                actions = actions.child(
                    tool(cx, format!("remove-{id}"), ic::TRASH, move |a, w, cx| {
                        a.confirm_remove(id, w, cx);
                    })
                    .tooltip(hint("删除")),
                );
                let (meta, color) = meta_line(v, &p);
                let info = col()
                    .line_height(px(17.))
                    .text_size(px(13.5))
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(v.filename.clone()),
                    )
                    .child(
                        p.sub(meta)
                            .text_size(px(12.))
                            .text_color(rgb(color))
                            .truncate(),
                    );
                let mut line = row()
                    .id(format!("task-{id}"))
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |app, e: &gpui::MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            app.open_task_menu(id, e.position, w, cx);
                        }),
                    )
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app.selected == Some(id) {
                            app.selected = None;
                        } else {
                            app.select(id);
                        }
                        cx.notify();
                    }))
                    .when(self.task_menu.as_ref().map(|m| m.id).or(self.selected) == Some(id), |d| {
                        d.bg(rgb(selected))
                    })
                    .group("task")
                    .relative()
                    .h(px(TASK_HEIGHT))
                    .flex_shrink_0()
                    .px(px(14.))
                    .when(self.task_menu.is_none(), |d| d.hover(move |d| d.bg(rgb(hover))))
                    .gap(px(12.))
                    .child(self.file_icon(v.id, &v.filename, p, 24.))
                    .child(info);
                let done_since = self.anim.since_on(
                    anim::AnimKey::TaskDone(v.id),
                    v.status == Status::Completed && !v.file_missing,
                );
                let active_bar = matches!(v.status, Status::Paused | Status::Queued | Status::Running)
                    && (v.size.is_some() || v.status == Status::Running);
                let finishing = v.status == Status::Completed
                    && done_since.is_some_and(|t| t < 1.0);
                if active_bar || finishing {
                    let (bar, f) = progress_bar(v, p, &self.anim, 4.);
                    if finishing {
                        let t = done_since.unwrap_or(0.0);
                        self.anim.request_frame();
                        let label_a = anim::enter(t / 0.16);
                        let fade_out = 1.0 - anim::ease_out_cubic((t - 0.84) / 0.16);
                        line = line.child(
                            col()
                                .w(px(160.))
                                .gap_1()
                                .opacity(fade_out)
                                .group_hover("task", |d| d.opacity(0.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_right()
                                        .text_color(anim::with_alpha(p.green, label_a))
                                        .child(tr("完成")),
                                )
                                .child(bar),
                        );
                    } else {
                        let pct_label = if v.size.is_some() {
                            format!("{:.0}%", f * 100.)
                        } else {
                            String::new()
                        };
                        line = line.child(
                            col()
                                .w(px(160.))
                                .gap_1()
                                .group_hover("task", |d| d.opacity(0.))
                                .child(p.sub(pct_label).text_right())
                                .child(bar),
                        );
                    }
                }
                body = body.child(
                    line.child(
                        actions
                            .absolute()
                            .right_3()
                            .opacity(0.)
                            .when(self.task_menu.is_none(), |d| {
                                d.group_hover("task", |d| d.opacity(1.))
                            }),
                    ),
                );
            }
            if visible.end < rows.len() {
                body = body.child(spacer(rows.len() - visible.end));
            }
            if group_t < 0.999 {
                page = page.child(
                    div()
                        .w_full()
                        .h(px(group_height))
                        .opacity(group_t)
                        .overflow_hidden()
                        .flex_shrink_0()
                        .child(body),
                );
            } else {
                page = page.child(body);
            }
        }
        if !self.handoff_fails.is_empty() {
            page = page.child(
                row()
                    .justify_between()
                    .child(heading(tr("未接管")))
                    .child(button(
                        cx,
                        "clear-handoff",
                        tr("清除记录"),
                        |a, _, _| a.handoff_fails.clear(),
                    )),
            );
            for h in &self.handoff_fails {
                page = page.child(p.card().child(h.name.clone()).child(p.sub(format!(
                    "{}   {}",
                    ago(h.at),
                    h.reason
                ))));
            }
        }
        page
    }

    fn action_button(&self, cx: &Cx, id: Uuid, label: &'static str, action: Act) -> Stateful<Div> {
        button(cx, format!("{label}-{id}"), tr(label), move |app, _, cx| {
            if let Some(v) = app.views.iter().find(|v| v.id == id).cloned() {
                app.act(cx, &v, action);
                app.refresh(cx);
            }
        })
    }

    fn detail(&self, v: &TaskView, p: Pal, cx: &Cx) -> Div {
        let mut card = col()
            .px_4()
            .pb_4()
            .gap_2()
            .flex_shrink_0()
            .child(v.filename.clone())
            .child(p.sub(meta_line(v, &p).0));
        let mut host = v.host.clone();
        if let Some(Some((ip, cc))) = self.geo.get(&host) {
            host.push_str(&format!("   {ip}   {}", cc.to_uppercase()));
        }
        let mut route = v.route.clone().unwrap_or_default();
        if let Some(ms) = v.route_latency_ms {
            route.push_str(&format!("   {ms} ms"));
        }
        for (label, value) in [
            ("下载服务器", host),
            ("线路", route),
            (
                "分段",
                if v.ranges {
                    trf("支持，切分 {} 次", &[&v.splits])
                } else {
                    tr("不支持").into()
                },
            ),
            ("添加于", when(v.created_at)),
            ("保存到", v.dir.display().to_string()),
            ("链接", v.url.clone()),
        ] {
            card = card.child(
                row()
                    .child(p.sub(tr(label)).w(px(80.)))
                    .child(div().flex_1().truncate().child(value)),
            );
        }
        let mut actions = row()
            .flex_wrap()
            .child(self.action_button(cx, v.id, "复制链接", Act::CopyLink))
            .child(self.action_button(cx, v.id, "重新下载", Act::Redownload));
        if v.error.is_some() {
            actions = actions.child(self.action_button(cx, v.id, "查看错误报告", Act::ErrorInfo));
        }
        card.child(actions)
    }

    fn popup(&self, key: Uuid, p: Pal, cx: &Cx) -> Div {
        let Some(pop) = self.popups.iter().find(|pop| pop.key == key) else {
            return div();
        };
        let mut body = col().flex_1().min_h_0().px_5().pt_3().pb_4().gap_2();
        let mut actions = row().flex_shrink_0();
        if let Some(v) = self.views.iter().find(|v| Some(v.id) == pop.task) {
            let id = v.id;
            let ok = v.status == Status::Completed && !v.file_missing;
            let done_since = self.anim.since_on(anim::AnimKey::TaskDone(v.id), ok);
            let pending_fade = self.anim.popup_pending_crossfade(key);
            let (bar, f) = progress_bar_ext(v, p, &self.anim, 4., pending_fade);
            let badge_scale = match done_since {
                Some(t) => anim::enter(t / 0.2),
                None if ok => 1.0,
                None => 0.0,
            };
            let bg_col = p.bg;
            let green = p.green;
            let file_icon = div()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .size(px(34.))
                .flex_shrink_0()
                .child(self.file_icon(v.id, &v.filename, p, 26.))
                .when(badge_scale > 0.01, |d| {
                    d.child(
                        gpui::canvas(
                            |_, _, _| (),
                            move |bounds, _, w, _| {
                                let cx_pos = f32::from(bounds.right()) - 6.0;
                                let cy_pos = f32::from(bounds.bottom()) - 6.0;
                                let s = badge_scale.max(0.0);
                                let outer_r = 9.0 * s;
                                let inner_r = 7.2 * s;
                                w.paint_quad(
                                    gpui::fill(
                                        Bounds::new(
                                            gpui::point(px(cx_pos - outer_r), px(cy_pos - outer_r)),
                                            size(px(outer_r * 2.0), px(outer_r * 2.0)),
                                        ),
                                        rgb(bg_col),
                                    )
                                    .corner_radii(px(outer_r)),
                                );
                                w.paint_quad(
                                    gpui::fill(
                                        Bounds::new(
                                            gpui::point(px(cx_pos - inner_r), px(cy_pos - inner_r)),
                                            size(px(inner_r * 2.0), px(inner_r * 2.0)),
                                        ),
                                        rgb(green),
                                    )
                                    .corner_radii(px(inner_r)),
                                );
                                let mut pb = gpui::PathBuilder::stroke(px(1.6 * s.min(1.0)));
                                let pt = |dx: f32, dy: f32| {
                                    gpui::point(px(cx_pos + dx * s), px(cy_pos + dy * s))
                                };
                                pb.move_to(pt(-3.2, 0.2));
                                pb.line_to(pt(-1.0, 2.3));
                                pb.line_to(pt(3.3, -2.1));
                                if let Ok(check) = pb.build() {
                                    w.paint_path(check, rgb(0xffffff));
                                }
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                });
            let status_row = if ok {
                let a = done_since.map_or(1.0, |t| anim::enter(t / 0.18));
                let mut extra = Vec::new();
                if let Some(fin) = v.finished_at {
                    extra.push(trf("用时 {}", &[&dur(fin.saturating_sub(v.created_at).max(1))]));
                }
                if v.avg_speed > 0.0 {
                    extra.push(trf("平均 {}", &[&speed(v.avg_speed)]));
                }
                row()
                    .relative()
                    .top(px((1.0 - a) * 3.0))
                    .opacity(a)
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(rgb(p.green))
                            .child(tr("下载完成")),
                    )
                    .child(p.sub(extra.join("   ")).flex_1().truncate().text_size(px(12.)))
            } else {
                let sp = speed(
                    self.anim
                        .spring(anim::AnimKey::TaskSpeed(v.id), v.speed as f32, 20.0, 0.0)
                        .max(0.0) as f64,
                );
                let meta = match v.status {
                    Status::Running if matches!(v.phase, Some(Phase::Downloading) | None) => match v.eta_secs {
                        Some(e) => trf("{}   剩余 {}   {} 连接", &[&sp, &dur(e), &v.connections]),
                        None => trf("{}   {} 连接", &[&sp, &v.connections]),
                    },
                    _ => meta_line(v, &p).0,
                };
                row()
                    .justify_between()
                    .child(p.sub(meta).flex_1().truncate().text_size(px(12.)))
                    .child(p.sub(format!("{:.0}%", f * 100.)))
            };
            body = body
                .child(
                    row().gap_3().child(file_icon).child(
                        col()
                            .flex_1()
                            .line_height(px(18.))
                            .child(div().truncate().child(v.filename.clone()))
                            .child(
                                p.sub(format!(
                                    "{}   {}",
                                    v.size.map(bytes).unwrap_or_else(|| tr("大小未知").into()),
                                    v.host
                                ))
                                .text_size(px(12.))
                                .truncate(),
                            ),
                    ),
                )
                .child(bar.mt_2())
                .child(status_row);
            actions = actions
                .child(
                    button(cx, "show", tr("在主界面中显示"), move |a, w, cx| {
                        a.finish_number(true, cx);
                        if a.dirty.is_some() {
                            a.save_settings(cx);
                        }
                        a.report = None;
                        a.removing = None;
                        a.remove_menu = None;
                        a.anim.modal_reset();
                        a.anim.start_page_transition(a.page, Page::Downloads);
                        a.page = Page::Downloads;
                        a.select(id);
                        a.dismiss_popup(key);
                        w.remove_window();
                        a.show_main(cx);
                    })
                    .text_color(rgb(p.text)),
                )
                .child(div().flex_1());
            if v.status == Status::Completed && !v.file_missing {
                for (label, act) in [("打开所在文件夹", Act::Reveal), ("打开", Act::Open)]
                {
                    actions = actions.child(button(cx, label, tr(label), move |a, w, cx| {
                        if let Some(v) = a.views.iter().find(|v| v.id == id).cloned() {
                            a.act(cx, &v, act);
                        }
                        a.dismiss_popup(key);
                        w.remove_window();
                    }));
                }
            } else {
                let (label, act) = match v.status {
                    Status::Running | Status::Queued => ("暂停", Act::Pause),
                    Status::Paused => ("继续", Act::Resume),
                    Status::Completed => ("重新下载", Act::Redownload),
                    Status::Failed => ("重试", Act::Resume),
                };
                let can_cancel = !pop.existed && v.status != Status::Completed;
                let cancel_label = if can_cancel {
                    tr("取消")
                } else {
                    tr("关闭")
                };
                actions = actions
                    .child(button(cx, "cancel", cancel_label, move |a, w, _| {
                        if can_cancel {
                            a.cancel_popup(key);
                        } else {
                            a.dismiss_popup(key);
                        }
                        w.remove_window();
                    }))
                    .child(
                        primary(self.action_button(cx, id, label, act))
                            .min_w(px(76.))
                            .bg(rgb(p.accent)),
                    );
            }
        } else {
            body = body.child(heading(pop.name.clone()).truncate()).child(
                p.sub(format!(
                    "{}   {}",
                    pop.host,
                    pop.size.map(bytes).unwrap_or_else(|| tr("大小未知").into())
                ))
                .truncate(),
            );
            let label = if let Some(e) = &pop.error {
                body = body
                    .child(
                        p.sub(trf("无法接管：{}", &[e]))
                            .text_color(rgb(p.red))
                            .truncate(),
                    )
                    .child(p.sub(tr("已交给浏览器继续下载")));
                tr("关闭")
            } else {
                body = body
                    .child(indeterminate_bar(p, &self.anim, 4.).mt_2())
                    .child(p.sub(tr("正在连接…")).text_size(px(12.)));
                if pop.task.is_none() {
                    tr("取消")
                } else {
                    tr("关闭")
                }
            };
            let pending = pop.error.is_none() && pop.task.is_none();
            actions = actions
                .justify_end()
                .child(button(cx, "close", label, move |a, w, _| {
                    if pending {
                        a.cancel_popup(key);
                    } else {
                        a.dismiss_popup(key);
                    }
                    w.remove_window();
                }));
        }
        body.child(div().flex_1()).child(actions)
    }

    fn toasts_overlay(&self, p: Pal) -> Div {
        const LIFE: f32 = 4.0;
        let fill = if !p.dark { 0xffffff } else { 0x2c2c2e };
        let mut stack = col()
            .absolute()
            .right(px(14.))
            .bottom(px(30.))
            .gap(px(8.))
            .max_w(px(300.))
            .items_end();
        for &(seq, at, ref msg, bad) in self.toasts.iter().rev() {
            let age = at.elapsed().as_secs_f32();
            if age >= LIFE {
                continue;
            }
            let a = if self.anim.reduced() {
                1.0
            } else if age < 0.16 {
                self.anim.request_frame();
                anim::enter(age / 0.16)
            } else if age >= LIFE - 0.14 {
                self.anim.request_frame();
                anim::ease_out_cubic((LIFE - age) / 0.14)
            } else {
                1.0
            };
            let slide = (1.0 - a) * 4.0;
            let icon_col = if bad { p.red } else { p.accent };
            let badge = gpui::canvas(
                |_, _, _| (),
                move |bounds, _, w, _| {
                    let cx_pos = f32::from(bounds.left()) + f32::from(bounds.size.width) * 0.5;
                    let cy_pos = f32::from(bounds.top()) + f32::from(bounds.size.height) * 0.5;
                    let r = 6.5;
                    w.paint_quad(
                        gpui::fill(
                            Bounds::new(
                                gpui::point(px(cx_pos - r), px(cy_pos - r)),
                                size(px(r * 2.0), px(r * 2.0)),
                            ),
                            rgb(icon_col),
                        )
                        .corner_radii(px(r)),
                    );
                    if bad {
                        w.paint_quad(
                            gpui::fill(
                                Bounds::new(
                                    gpui::point(px(cx_pos - 0.8), px(cy_pos - 3.6)),
                                    size(px(1.6), px(4.4)),
                                ),
                                rgb(0xffffff),
                            )
                            .corner_radii(px(0.8)),
                        );
                        w.paint_quad(
                            gpui::fill(
                                Bounds::new(
                                    gpui::point(px(cx_pos - 0.9), px(cy_pos + 2.0)),
                                    size(px(1.8), px(1.8)),
                                ),
                                rgb(0xffffff),
                            )
                            .corner_radii(px(0.9)),
                        );
                    } else {
                        let mut pb = gpui::PathBuilder::stroke(px(1.5));
                        pb.move_to(gpui::point(px(cx_pos - 2.8), px(cy_pos + 0.1)));
                        pb.line_to(gpui::point(px(cx_pos - 0.8), px(cy_pos + 2.1)));
                        pb.line_to(gpui::point(px(cx_pos + 3.0), px(cy_pos - 2.0)));
                        if let Ok(check) = pb.build() {
                            w.paint_path(check, rgb(0xffffff));
                        }
                    }
                },
            )
            .size(px(14.))
            .flex_shrink_0();
            stack = stack.child(
                row()
                    .id(("toast", seq))
                    .relative()
                    .top(px(slide))
                    .opacity(a)
                    .gap(px(7.))
                    .px(px(11.))
                    .py(px(7.))
                    .rounded(px(8.))
                    .bg(rgb(fill))
                    .border_1()
                    .border_color(rgb(p.line))
                    .shadow_md()
                    .child(badge)
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(12.5))
                            .line_height(px(17.))
                            .text_color(rgb(p.text))
                            .child(msg.clone()),
                    ),
            );
        }
        stack
    }

    fn dialog(&self, p: Pal, cx: &Cx) -> Div {
        let modal_fill = if !p.dark { 0xffffff } else { 0x252525 };
        let frame = || {
            col()
                .p(px(20.))
                .rounded(px(10.))
                .bg(rgb(modal_fill))
                .border_1()
                .border_color(rgba(if p.dark { 0xffffff04 } else { 0x00000004 }))
                .shadow_md()
        };
        if self.dev_warning {
            return frame()
                .child(heading(tr("开发者模式已启用")).text_size(px(15.)))
                .child(
                    div()
                        .mt_2()
                        .text_size(px(13.))
                        .child(tr("检测到 GAGADOWN_DEV=1，本实例显示的内容可能为模拟数据：")),
                )
                .child(
                    col()
                        .mt_1()
                        .gap(px(2.))
                        .text_size(px(12.5))
                        .text_color(rgb(p.weak))
                        .child(tr("· 更新提示会循环演示假流程"))
                        .child(tr("· 输入任意文本会生成假下载任务"))
                        .child(tr("· 详细日志写入 ui-debug.log 并输出到终端")),
                )
                .child(
                    div()
                        .mt_2()
                        .text_size(px(12.5))
                        .text_color(rgb(p.red))
                        .child(tr("如果你不清楚这个模式的用途，请以普通模式运行。")),
                )
                .child(
                    row()
                        .mt_4()
                        .justify_end()
                        .gap_2()
                        .child(
                            primary(button(
                                cx,
                                "normal",
                                tr("以普通模式运行"),
                                |app, _, cx| {
                                    if app.anim.modal_closing() {
                                        return;
                                    }
                                    if let Ok(exe) = std::env::current_exe() {
                                        let result = std::process::Command::new(exe)
                                            .env_remove("GAGADOWN_DEV")
                                            .arg("--restart-after")
                                            .arg(std::process::id().to_string())
                                            .spawn();
                                        match result {
                                            Ok(_) => cx.quit(),
                                            Err(e) => app.toast(e.to_string(), true),
                                        }
                                    }
                                },
                            ))
                            .h(px(30.))
                            .px(px(14.))
                            .bg(rgb(p.accent)),
                        )
                        .child(
                            button(cx, "dev", tr("继续开发者模式"), |app, _, _| {
                                if !app.anim.modal_closing() {
                                    app.anim.modal_close();
                                }
                            })
                            .h(px(30.))
                            .px(px(14.)),
                        ),
                );
        }
        if let Some(report) = &self.report {
            return frame()
                .child(heading(tr("错误报告")).text_size(px(15.)))
                .child(
                    p.sub(report.name.clone())
                        .mt(px(2.))
                        .text_size(px(12.))
                        .truncate(),
                )
                .child(
                    div()
                        .mt_3()
                        .text_size(px(13.5))
                        .text_color(rgb(p.red))
                        .child(report.summary.clone()),
                )
                .child(
                    div()
                        .id("error-report-scroll")
                        .mt_2()
                        .p_3()
                        .max_h(px(280.))
                        .overflow_y_scroll()
                        .rounded(px(6.))
                        .bg(anim::with_alpha(p.text, 0.04))
                        .text_size(px(11.5))
                        .line_height(px(16.))
                        .child(report.text.clone()),
                )
                .child(
                    row()
                        .mt_4()
                        .justify_end()
                        .gap_2()
                        .child(
                            button(cx, "close", tr("关闭"), |a, _, _| {
                                if !a.anim.modal_closing() {
                                    a.anim.modal_close();
                                }
                            })
                            .h(px(30.))
                            .min_w(px(76.)),
                        )
                        .child(
                            primary(button(cx, "copy", tr("复制报告"), |a, _, cx| {
                                if a.anim.modal_closing() {
                                    return;
                                }
                                if let Some(report) = &a.report {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        report.text.clone(),
                                    ));
                                    a.toast(tr("复制报告"), false);
                                }
                            }))
                            .h(px(30.))
                            .min_w(px(88.))
                            .bg(rgb(p.accent)),
                        ),
                );
        }
        if let Some(id) = self.removing {
            return self.remove_dialog(id, p, cx);
        }
        div()
    }

    fn trash(&self, p: Pal, window: &Window, cx: &Cx) -> Div {
        const ROW: f32 = 48.;
        const GAP: f32 = 12.;
        const STRIDE: f32 = ROW + GAP;
        let mut page = col().gap(px(GAP)).flex_shrink_0().child(
            row()
                .child(heading(tr("回收站")))
                .child(p.sub(self.deleted.len().to_string()))
                .child(div().flex_1())
                .when(!self.deleted.is_empty(), |d| {
                    d.child(remove_button(
                        cx,
                        "empty",
                        "清空回收站",
                        RemoveTarget::Trash,
                    ))
                }),
        );
        if self.deleted.is_empty() {
            return page.child(p.sub(tr("回收站是空的")));
        }
        let top = -f32::from(self.trash_scroll.offset().y) - STRIDE;
        let visible = visible_rows(self.deleted.len(), top, window.viewport_size().height.into(), STRIDE);
        let spacer = |n: usize| div().h(px(n as f32 * STRIDE - GAP)).flex_shrink_0();
        if visible.start > 0 {
            page = page.child(spacer(visible.start));
        }
        for d in &self.deleted[visible.clone()] {
            let id = d.rec.id;
            let state = match d.mode {
                RemoveMode::KeepFiles => "保留文件",
                RemoveMode::TrashFiles => "文件在系统回收站",
                RemoveMode::DeleteFiles => "文件已删除",
            };
            page = page.child(
                row()
                    .h(px(ROW))
                    .flex_shrink_0()
                    .hover(|d| d.bg(rgb(p.tint)))
                    .child(self.file_icon(d.rec.id, &d.rec.filename, p, 20.))
                    .child(
                        row()
                            .flex_1()
                            .child(
                                col()
                                    .flex_1()
                                    .child(div().truncate().child(d.rec.filename.clone()))
                                    .child(p.sub(format!(
                                        "{}   {}",
                                        tr(state),
                                        when(d.deleted_at)
                                    ))),
                            )
                            .child(button(
                                cx,
                                format!("restore-{id}"),
                                tr("恢复"),
                                move |a, _, _| {
                                    let engine = a.engine.clone();
                                    let tx = a.tx.clone();
                                    a.rt.spawn_blocking(move || {
                                        let signal = if engine.restore(id) { Signal::Refresh } else { Signal::RestoreFailed };
                                        let _ = tx.try_send(signal);
                                    });
                                },
                            ))
                            .child(
                                button(
                                    cx,
                                    format!("purge-{id}"),
                                    tr("彻底删除"),
                                    move |a, _, _| {
                                        let engine = a.engine.clone();
                                        let tx = a.tx.clone();
                                        a.rt.spawn_blocking(move || {
                                            engine.purge_deleted(Some(id));
                                            let _ = tx.try_send(Signal::Refresh);
                                        });
                                    },
                                )
                                .text_color(rgb(p.red)),
                            ),
                    ),
            );
        }
        if visible.end < self.deleted.len() {
            page = page.child(spacer(self.deleted.len() - visible.end));
        }
        page
    }

    fn cache_page(&self, p: Pal, window: &Window, cx: &Cx) -> Div {
        let mut page = col().flex_shrink_0().child(
            row()
                .h(px(46.))
                .px(px(20.))
                .justify_between()
                .child(heading(tr("缓存")).text_size(px(14.)))
                .child(
                    tool(cx, "refresh", ic::ARROW_CLOCKWISE, |app, _, _| {
                        app.load_cache(None)
                    })
                    .tooltip(hint("刷新")),
                ),
        );
        if self.loading_cache && self.cache.is_none() {
            return page.child(p.sub(tr("正在检查…")).px(px(20.)).py_2());
        }
        if let Some(c) = &self.cache {
            let stat = |label: &'static str, value: String| {
                col()
                    .min_w(px(120.))
                    .gap(px(2.))
                    .child(p.sub(tr(label)).text_size(px(11.5)))
                    .child(heading(value).text_size(px(16.)))
            };
            let mut stats = row()
                .px(px(20.))
                .py(px(10.))
                .gap(px(16.))
                .flex_wrap()
                .child(stat("下载中", bytes(c.active_bytes)))
                .child(stat("回收站", bytes(c.deleted_bytes)))
                .child(stat("孤儿文件", bytes(c.orphan_bytes)));
            if let Some(n) = c.free_space {
                stats = stats.child(stat("磁盘剩余", bytes(n)));
            }
            page = page.child(stats);
            let mut actions = row().px(px(20.)).pb(px(12.)).gap_2().flex_wrap();
            let mut has_action = false;
            if c.orphan_bytes > 0 {
                has_action = true;
                actions = actions.child(
                    primary(button(cx, "orphan", tr("清理孤儿文件"), |a, _, _| {
                        a.load_cache(Some(CacheKind::Orphan))
                    }))
                    .bg(rgb(p.accent)),
                );
            }
            if c.deleted_bytes > 0 {
                has_action = true;
                actions = actions.child(button(
                    cx,
                    "trash",
                    tr("清理回收站缓存"),
                    |a, _, _| a.load_cache(Some(CacheKind::Deleted)),
                ));
            }
            if c.missing_files > 0 {
                has_action = true;
                actions = actions.child(button(
                    cx,
                    "missing",
                    trf("移除文件丢失的任务 ({})", &[&c.missing_files]),
                    |a, _, _| a.load_cache(Some(CacheKind::Active)),
                ));
            }
            if has_action {
                page = page.child(actions);
            }
            const ROW: f32 = 26.;
            // Allow for wrapping statistics and actions above the rows.
            let top = -f32::from(self.cache_scroll.offset().y);
            let viewport = f32::from(window.viewport_size().height);
            let visible = visible_rows(c.items.len(), top - 320., viewport + 320., ROW);
            let spacer = |n: usize| div().h(px(n as f32 * ROW)).flex_shrink_0();
            if visible.start > 0 {
                page = page.child(spacer(visible.start));
            }
            for i in visible.clone() {
                let item = &c.items[i];
                let path = item.path.clone();
                let (label, color) = match item.kind {
                    CacheKind::Active => ("下载中", p.accent),
                    CacheKind::Deleted => ("回收站", p.orange),
                    CacheKind::Orphan => ("孤儿", p.red),
                };
                page = page.child(
                    row()
                        .id(("cache-item", i))
                        .h(px(ROW))
                        .flex_shrink_0()
                        .px(px(20.))
                        .gap_0()
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(p.tint)))
                        .text_size(px(12.))
                        .child(div().w(px(60.)).flex_shrink_0().text_color(rgb(color)).child(tr(label)))
                        .child(div().w(px(90.)).flex_shrink_0().text_color(rgb(p.text)).child(bytes(item.bytes)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(rgb(p.weak))
                                .child(item.path.display().to_string()),
                        )
                        .on_click(cx.listener(move |a, _, _, _| a.reveal(&path))),
                );
            }
            if visible.end < c.items.len() {
                page = page.child(spacer(c.items.len() - visible.end));
            }
        }
        page
    }

    fn extension(&self, p: Pal, cx: &Cx) -> Div {
        let mut page = col()
            .gap_3()
            .flex_shrink_0()
            .max_w(px(680.))
            .child(heading(tr("浏览器插件")).text_size(px(14.)))
            .child(p.sub(tr("安装插件之后，下载就放心交给 GaGaDown 吧！")));
        let mut tabs = row().border_b_1().border_color(rgb(p.line));
        for (i, b) in self.browsers.iter().enumerate() {
            let t = self
                .anim
                .animate_bool(anim::AnimKey::ExtTab(i), i == self.browser_tab, 0.14);
            let fg = anim::blend_rgb(p.text, p.weak, t);
            tabs = tabs.child(
                row()
                    .id(("tab", i))
                    .relative()
                    .cursor_pointer()
                    .px_2()
                    .h(px(38.))
                    .rounded_md()
                    .hover(|d| d.bg(rgb(p.tint)))
                    .text_color(rgb(fg))
                    .child(browser_logo(b, 16.))
                    .child(b.name)
                    .when(t > 0.01, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .right_0()
                                .flex()
                                .justify_center()
                                .child(
                                    div()
                                        .h(px(2.))
                                        .w(relative(t))
                                        .opacity(t)
                                        .bg(rgb(p.text)),
                                ),
                        )
                    })
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.browser_tab = i;
                        cx.notify();
                    })),
            );
        }
        let selected = self.browsers.get(self.browser_tab);
        if let Some(b) = selected {
            let i = self.browser_tab;
            let linked = self.ext_connected(b.key);
            page = page.child(tabs).child(
                p.card().child(
                    row()
                        .gap_4()
                        .child(browser_logo(b, 32.))
                        .child(
                            col().flex_1().child(b.name).child(
                                p.sub(tr(if linked { "已连接" } else { "未连接" }))
                                    .when(linked, |d| d.text_color(rgb(p.green))),
                            ),
                        )
                        .child(button(
                            cx,
                            "install",
                            tr(if b.store_url.is_some() {
                                "打开商店"
                            } else {
                                "安装插件"
                            }),
                            move |a, _, cx| a.install_extension(cx, i),
                        )),
                ),
            );
        } else {
            page = page.child(p.sub(tr("没有找到 Chrome 或 Edge")));
        }
        page = page.child(
            row()
                .child(p.sub(tr("本机 API 配对码")))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_size(px(11.))
                        .bg(rgb(p.panel))
                        .rounded_md()
                        .px_2()
                        .py_1()
                        .child(self.engine.extension_api_token().to_string()),
                )
                .child(button(cx, "pair", tr("复制"), |a, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        a.engine.extension_api_token().to_string(),
                    ));
                    a.toast(tr("配对码已复制"), false);
                })),
        );
        let Some(b) = selected else {
            return page;
        };
        let url = b.store_url.unwrap_or(b.page);
        page = page.child(
            row()
                .mt_3()
                .justify_between()
                .child(tr("安装步骤"))
                .child(button(
                    cx,
                    "copy-url",
                    tr("复制地址"),
                    move |a, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(url.to_string()));
                        a.toast(tr("地址已复制"), false);
                    },
                )),
        );
        if let Some(g) = &self.ext_guide
            && g.browser == self.browser_tab
        {
            let linked = self
                .engine
                .browser_last_seen(b.key)
                .is_some_and(|t| t >= g.since);
            page = page.child(p.sub(tr(if linked {
                "安装成功，插件已连接"
            } else {
                "等待插件连接…"
            })));
        }
        let mut steps = if b.store_url.is_some() {
            vec![
                tr("在商店页面点击“添加至 Chrome”，并确认添加扩展程序").to_string(),
                tr("在浏览器工具栏的扩展菜单中打开 GaGaDown").to_string(),
            ]
        } else {
            vec![
                trf("在浏览器地址栏粘贴 {} 并回车", &[&b.page]),
                trf("在扩展页打开“{}”开关", &[&tr("开发人员模式")]),
                trf("点击“{}”", &[&tr("加载解压缩的扩展")]),
                tr("复制下面的插件路径，粘贴到弹出窗口的地址栏，回车后点“选择文件夹”").to_string(),
            ]
        };
        steps.extend([
            tr("将上方配对码粘贴到扩展弹窗，点击“保存配对码”").to_string(),
            tr("阅读数据处理说明，勾选同意并点击“同意并启用”，确认权限").to_string(),
        ]);
        for (i, step) in steps.into_iter().enumerate() {
            page = page.child(
                row()
                    .child(
                        div()
                            .size(px(20.))
                            .rounded_full()
                            .text_center()
                            .bg(rgb(p.tint))
                            .text_color(rgb(p.accent))
                            .child((i + 1).to_string()),
                    )
                    .child(div().flex_1().child(step)),
            );
        }
        page.when(b.store_url.is_none(), |d| {
            d.child(button(
                cx,
                "folder",
                tr("打开插件文件夹"),
                |a, _, cx| a.install_extension(cx, usize::MAX),
            ))
        })
    }
}
