use super::*;

#[derive(Clone, Copy)]
pub(super) struct Pal {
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
        if matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ) {
            Self {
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

fn progress(v: &TaskView, p: Pal) -> Div {
    let color = match v.status {
        Status::Failed => p.red,
        Status::Paused => p.weak,
        Status::Completed => p.green,
        _ => p.accent,
    };
    let track = div().w_full().overflow_hidden().h(px(5.)).bg(rgb(p.track));
    if v.segments.len() > 1
        && v.status == Status::Running
        && let Some(total) = v.size.filter(|t| *t > 0)
    {
        track.relative().children(v.segments.iter().map(|s| {
            div()
                .absolute()
                .h_full()
                .left(relative(s.start as f32 / total as f32))
                .w(relative(
                    s.done.saturating_sub(s.start) as f32 / total as f32,
                ))
                .bg(rgb(color))
        }))
    } else {
        track.child(div().h_full().w(relative(frac(v))).bg(rgb(color)))
    }
}

mod ic {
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

fn icon(glyph: &'static str, sz: f32) -> Div {
    div()
        .font_family("Phosphor")
        .font_weight(FontWeight::NORMAL)
        .text_size(px(sz))
        .line_height(px(sz))
        .child(glyph)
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
#[derive(Clone)]
enum RemoveTarget {
    Task(Uuid),
    Group(Vec<Uuid>),
    Trash,
}

pub(super) struct RemoveMenu {
    target: RemoveTarget,
    position: gpui::Point<gpui::Pixels>,
    focus: gpui::FocusHandle,
    confirming: bool,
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
            });
            cx.notify();
        }))
}

impl Desktop {
    fn removal_menu(&self, menu: &RemoveMenu, p: Pal, cx: &Cx) -> impl IntoElement + use<> {
        let labels = match &menu.target {
            RemoveTarget::Task(id) if self.mock_preview.as_ref().is_some_and(|m| m.id == *id) => {
                ["移除模拟任务", "", ""]
            }
            RemoveTarget::Task(_) => ["只删除任务，保留文件", "文件移到系统回收站", "彻底删除文件"],
            RemoveTarget::Group(_) => [
                "清除全部，保留文件",
                "清除全部，文件移到回收站",
                "清除全部并彻底删除文件",
            ],
            RemoveTarget::Trash => ["只清空记录，保留文件", "文件移到系统回收站", "彻底删除文件"],
        };
        let width = if tr(labels[0]).is_ascii() { 280. } else { 198. };
        let mut list = col()
            .id("remove-menu")
            .track_focus(&menu.focus)
            .w(px(width))
            .p_1()
            .gap_px()
            .rounded(px(8.))
            .shadow_md()
            .occlude()
            .bg(rgb(p.panel))
            .border_1()
            .border_color(rgb(p.line))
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
                if label.is_empty() {
                    continue;
                }
                list = list.child(
                    row()
                        .id(("remove-mode", i))
                        .cursor_pointer()
                        .rounded_md()
                        .px(px(10.))
                        .h(px(30.))
                        .text_size(px(12.5))
                        .hover(|s| s.bg(rgb(p.track)))
                        .when(mode == RemoveMode::DeleteFiles, |s| {
                            s.text_color(rgb(p.red))
                        })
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
                .snap_to_window()
                .child(list),
        )
        .priority(3)
    }

    fn apply_removal(&mut self, mode: RemoveMode, cx: &mut Cx) {
        let Some(menu) = self.remove_menu.take() else {
            return;
        };
        match menu.target {
            RemoveTarget::Task(id) => self.remove(id, mode),
            RemoveTarget::Group(ids) => {
                for id in ids {
                    self.remove(id, mode);
                }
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
        let p = Pal::new(window, self.accent);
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
            return root.child(title).child(self.popup(key, p, cx));
        }
        let modal = self.dev_warning || self.report.is_some();
        let page = if modal {
            self.dialog(p, cx)
        } else {
            match self.page {
                Page::Downloads => self.downloads(p, cx),
                Page::Settings => self.settings(p, cx),
                Page::Cache => self.cache_page(p, cx),
                Page::Extension => self.extension(p, cx),
                Page::Trash => self.trash(p, cx),
            }
        };
        let welcome = self.page == Page::Downloads
            && self.views.is_empty()
            && self.handoff_fails.is_empty()
            && !modal;
        let mut main = col().flex_1().h_full();
        if !modal && self.page == Page::Downloads {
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
            {
                let sig = (
                    v.id,
                    v.history.len(),
                    v.history.last().copied().unwrap_or_default().to_bits(),
                );
                let now = Instant::now();
                let mut slide = 0.;
                if let Some((id, len, last, at)) = self.graph_sample
                    && id == v.id
                    && len > 0
                    && v.status == Status::Running
                {
                    let start = if sig != (id, len, last) { now } else { at };
                    self.graph_sample = Some((sig.0, sig.1, sig.2, start));
                    slide = (1. - now.duration_since(start).as_secs_f32() / 0.7)
                        .max(0.)
                        .powi(3);
                    if slide > 0. {
                        window.request_animation_frame();
                    }
                } else {
                    self.graph_sample = Some((sig.0, sig.1, sig.2, now - Duration::from_secs(1)));
                }
                main = main.child(self.hero(v, p, cx, slide));
            }
        }
        main = main.child(
            col()
                .id(("page", if modal { 10usize } else { self.page as usize }))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .when(!modal && self.page == Page::Downloads, |d| {
                    d.track_scroll(&self.downloads_scroll)
                })
                .when(!modal && self.page == Page::Settings, |d| d.px(px(24.)))
                .when(
                    modal || !matches!(self.page, Page::Downloads | Page::Settings),
                    |d| d.p(px(17.)),
                )
                .when(welcome, |d| d.justify_center())
                .child(page),
        );
        let mut content = row()
            .gap_0()
            .flex_1()
            .min_h_0()
            .child(self.sidebar(p, cx, modal))
            .child(main);
        if !modal
            && self.page == Page::Downloads
            && let Some(v) = self.views.iter().find(|v| Some(v.id) == self.selected)
        {
            content = content.child(
                col()
                    .w(px(self.detail_width.min(
                        (f32::from(window.viewport_size().width) - 480.).max(260.),
                    )))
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
                            .child(tool(cx, "close-detail", ic::X, |a, _, _| a.selected = None)),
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
            );
        }
        let root = root
            .child(title)
            .child(content)
            .child(self.footer(p))
            .when_some(self.remove_menu.as_ref(), |d, menu| {
                d.child(self.removal_menu(menu, p, cx))
            })
            .on_scroll(cx.listener(|a, _, _, cx| {
                if a.remove_menu.take().is_some() {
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
            {
                title = title.child(self.search(p, cx, false).w(relative(0.42)).max_w(px(560.)));
            }
            let mut right = row().flex_1().gap_0().h_full().child(drag());
            if matches!(
                self.update.lock().clone(),
                update::Stage::Found(..)
                    | update::Stage::Downloading(_)
                    | update::Stage::Installing
                    | update::Stage::Installed
            ) {
                right = right.child(
                    button(cx, "update", self.update_label(), |a, _, _| {
                        a.start_update()
                    })
                    .text_color(rgb(p.accent))
                    .px_1()
                    .text_size(px(11.)),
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
        let mut running = 0;
        let mut queued = 0;
        let mut done = 0u64;
        let mut total = 0u64;
        for v in &self.views {
            match v.status {
                Status::Running => {
                    running += 1;
                    if let Some(n) = v.size {
                        total += n;
                        done += v.downloaded;
                    }
                }
                Status::Queued => queued += 1,
                _ => {}
            }
        }
        let busy = running > 0;
        let mut bar = row()
            .flex_shrink_0()
            .h(px(22.))
            .px(px(10.))
            .text_size(px(12.))
            .bg(rgb(if busy { p.accent } else { p.chrome }))
            .text_color(rgb(if busy { 0xffffff } else { p.weak }))
            .child(icon(ic::ARROW_DOWN, 12.))
            .child(speed(self.engine.total_speed()));
        if busy {
            bar = bar.child(trf("{} 个下载中", &[&running]));
        }
        if queued > 0 {
            bar = bar.child(trf("{} 个排队", &[&queued]));
        }
        if let Some((_, msg, bad)) = &self.toast {
            return bar.child(
                div()
                    .flex_1()
                    .truncate()
                    .when(*bad && !busy, |d| d.text_color(rgb(p.red)))
                    .child(msg.clone()),
            );
        }
        if total > 0 {
            let f = (done as f32 / total as f32).min(1.);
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
    fn sidebar(&self, p: Pal, cx: &Cx, modal: bool) -> Div {
        let mut bar = col()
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
                item = item.text_color(rgb(p.text)).child(
                    div()
                        .absolute()
                        .left_0()
                        .h_full()
                        .w(px(2.))
                        .bg(rgb(p.accent)),
                );
            }
            let n = self
                .views
                .iter()
                .filter(|v| v.status == Status::Running)
                .count();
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
        bar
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

    fn hero(&self, v: &TaskView, p: Pal, cx: &Cx, slide: f32) -> Div {
        let peak = v.history.iter().copied().fold(0f32, f32::max);
        let mut stats = row().gap_0().mt(px(12.));
        for (name, value) in [
            ("网络", speed(v.speed)),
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
        let (g, c) = file_glyph(&v.filename, &p);
        let id = v.id;
        let eta = v
            .eta_secs
            .map(|n| trf("剩余时间 {}", &[&dur(n)]))
            .unwrap_or_default();
        let amount = if v.size.is_some() {
            format!("{}   {:.0}%", of(v), frac(v) * 100.)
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
                    .child(icon(g, 16.).text_color(rgb(c)))
                    .child(heading(v.filename.clone()).truncate().text_size(px(15.))),
            )
            .child(stats)
            .child(
                row()
                    .mt_2()
                    .justify_between()
                    .text_size(px(12.))
                    .child(tr(if paused { "已暂停" } else { "正在下载" }))
                    .child(p.sub(amount).text_size(px(12.))),
            )
            .child(progress(v, p).flex_shrink_0())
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
        let scale = samples.iter().copied().fold(1f32, f32::max);
        let chart = gpui::canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                let step = bounds.size.width / 60.;
                let mut path = gpui::PathBuilder::stroke(px(1.6));
                let mut area = gpui::PathBuilder::fill();
                let mut avg = 0.;
                let mut prev = bounds.origin;
                for (i, &value) in samples.iter().enumerate() {
                    let x = bounds.left() + step * ((60 - samples.len() + i) as f32 + slide);
                    let height = bounds.size.height * (value / scale / 1.15);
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
                        bounds.bottom() - bounds.size.height * (avg / scale / 1.15),
                    );
                    if i == 0 {
                        path.move_to(pt);
                        area.move_to(gpui::point(pt.x, bounds.bottom()));
                    } else {
                        if last {
                            pt = prev + (pt - prev) * (1. - slide);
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
                    .relative()
                    .flex_1()
                    .h_full()
                    .pb_3()
                    .overflow_hidden()
                    .child(chart)
                    .child(
                        p.sub(speed(scale as f64))
                            .absolute()
                            .top_0()
                            .right_0()
                            .text_size(px(11.)),
                    ),
            )
    }
    fn downloads(&self, p: Pal, cx: &Cx) -> Div {
        let input = self.input.read(cx).content.trim().to_lowercase();
        let mut page = col().flex_shrink_0();
        if self.views.is_empty() && self.handoff_fails.is_empty() {
            let lang = lang_options()
                .into_iter()
                .find(|(v, _)| *v == self.draft.language)
                .unwrap()
                .1;
            let mut menu = col()
                .absolute()
                .top(px(16.))
                .right(px(16.))
                .w(px(140.))
                .bg(rgb(p.input))
                .rounded_md()
                .child(
                    button(cx, "language", lang, |a, _, _| {
                        a.language_menu = !a.language_menu
                    })
                    .justify_between()
                    .child(icon(ic::CARET_DOWN, 12.)),
                );
            if self.language_menu {
                menu = menu.child(self.languages(p, cx).flex_col().items_stretch());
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
                .child(menu);
        }
        let matches = |v: &&TaskView| {
            input.is_empty()
                || input.contains("://")
                || v.filename.to_lowercase().contains(&input)
                || v.host.to_lowercase().contains(&input)
        };

        for (group, label) in ["下载中", "失败", "已完成"].into_iter().enumerate() {
            let mut rows: Vec<_> = self
                .views
                .iter()
                .filter(matches)
                .filter(|v| match v.status {
                    Status::Failed => group == 1,
                    Status::Completed => group == 2,
                    _ => group == 0,
                })
                .collect();
            if rows.is_empty() && group == 1 {
                continue;
            }
            rows.sort_by_key(|v| {
                std::cmp::Reverse(if group == 2 {
                    v.finished_at.unwrap_or(v.created_at)
                } else {
                    v.created_at
                })
            });
            let mut header = row().h(px(46.)).px(px(14.)).gap_1().child(
                row()
                    .id(("group", group))
                    .flex_1()
                    .cursor_pointer()
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.collapsed[group] = !a.collapsed[group];
                        cx.notify();
                    }))
                    .child(icon(
                        if self.collapsed[group] {
                            ic::CARET_RIGHT
                        } else {
                            ic::CARET_DOWN
                        },
                        14.,
                    ))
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
                    let ids: Vec<_> = rows.iter().map(|v| v.id).collect();
                    header = header.child(remove_button(
                        cx,
                        ("clear", group),
                        "清除全部",
                        RemoveTarget::Group(ids),
                    ));
                }
            }
            page = page.child(header);
            if self.collapsed[group] {
                continue;
            }
            if rows.is_empty() {
                page = page.child(p.sub(tr("暂无")).pl(px(52.)).pb_3());
            }
            for v in rows {
                let id = v.id;
                let mut actions = row().gap_1().justify_end();
                let mut buttons = match v.status {
                    Status::Running | Status::Queued => vec![("暂停", Act::Pause)],
                    Status::Paused => vec![("继续", Act::Resume)],
                    Status::Failed => vec![("重试", Act::Resume)],
                    Status::Completed if v.file_missing => vec![("重新下载", Act::Redownload)],
                    Status::Completed => vec![("打开", Act::Open), ("打开所在文件夹", Act::Reveal)],
                };
                if v.error.is_some() {
                    buttons.push(("错误详情", Act::ErrorInfo));
                }

                for (label, action) in buttons {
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
                actions = actions.child(remove_button(
                    cx,
                    format!("remove-{id}"),
                    "删除",
                    RemoveTarget::Task(id),
                ));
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
                let (g, c) = file_glyph(&v.filename, &p);
                let mut line = row()
                    .id(format!("task-{id}"))
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app.selected == Some(id) {
                            app.selected = None;
                        } else {
                            app.select(id);
                        }
                        cx.notify();
                    }))
                    .when(self.selected == Some(id), |d| {
                        d.bg(rgba((p.accent << 8) | 0x30))
                    })
                    .group("task")
                    .relative()
                    .h(px(46.))
                    .px(px(14.))
                    .hover(|d| d.bg(rgb(p.tint)))
                    .gap(px(12.))
                    .child(icon(g, 24.).text_color(rgb(c)))
                    .child(info);
                if matches!(v.status, Status::Paused | Status::Queued | Status::Running)
                    && v.size.is_some()
                {
                    line = line.child(
                        col()
                            .w(px(160.))
                            .gap_1()
                            .group_hover("task", |d| d.opacity(0.))
                            .child(p.sub(format!("{:.0}%", frac(v) * 100.)).text_right())
                            .child(progress(v, p).h(px(4.))),
                    );
                }
                page = page.child(
                    line.child(
                        actions
                            .absolute()
                            .right_3()
                            .opacity(0.)
                            .group_hover("task", |d| d.opacity(1.)),
                    ),
                );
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
            .child(p.sub(meta_line(v, &p).0))
            .child(progress(v, p))
            .child(
                row()
                    .flex_wrap()
                    .child(heading(speed(v.speed)))
                    .child(p.sub(of(v)))
                    .child(p.sub(format!("{}   {}/{}", tr("连接"), v.connections, v.target)))
                    .child(p.sub(format!("{}   {}", tr("平均速度"), speed(v.avg_speed)))),
            );
        if !v.history.is_empty() {
            let peak = v.history.iter().copied().fold(1.0f32, f32::max);
            card = card.child(row().items_end().h(px(54.)).gap_px().children(
                v.history.iter().map(|value| {
                    div()
                        .flex_1()
                        .h(relative(*value / peak))
                        .bg(rgb(p.accent))
                        .rounded_sm()
                }),
            ));
        }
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
            let (g, c) = file_glyph(&v.filename, &p);
            let meta = if let (Status::Running, Some(e)) = (v.status, v.eta_secs) {
                trf(
                    "{}   剩余 {}   {} 连接",
                    &[&speed(v.speed), &dur(e), &v.connections],
                )
            } else {
                meta_line(v, &p).0
            };
            body = body
                .child(
                    row().gap_4().child(icon(g, 26.).text_color(rgb(c))).child(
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
                .child(progress(v, p).mt_2().h(px(4.)).flex_shrink_0())
                .child(
                    row()
                        .justify_between()
                        .child(p.sub(meta).flex_1().truncate().text_size(px(12.)))
                        .child(p.sub(format!("{:.0}%", frac(v) * 100.))),
                );
            actions = actions
                .child(
                    button(cx, "show", tr("在主界面中显示"), move |a, w, cx| {
                        a.finish_number(true, cx);
                        if a.dirty.is_some() {
                            a.save_settings(cx);
                        }
                        a.report = None;
                        a.remove_menu = None;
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
                body = body.child(p.sub(tr("正在连接…")));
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

    fn dialog(&self, p: Pal, cx: &Cx) -> Div {
        if self.dev_warning {
            return p
                .card()
                .child(heading(tr("开发者模式已启用")))
                .child(tr(
                    "检测到 GAGADOWN_DEV=1，本实例显示的内容可能为模拟数据：",
                ))
                .child(tr("如果你不清楚这个模式的用途，请以普通模式运行。"))
                .child(
                    row()
                        .child(button(
                            cx,
                            "normal",
                            tr("以普通模式运行"),
                            |app, _, cx| {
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
                        .child(primary(button(
                            cx,
                            "dev",
                            tr("继续开发者模式"),
                            |app, _, _| app.dev_warning = false,
                        ))),
                );
        }
        if let Some(report) = &self.report {
            return p
                .card()
                .child(heading(tr("错误报告")))
                .child(div().text_size(px(13.)).child(report.clone()))
                .child(
                    row()
                        .child(button(cx, "copy", tr("复制报告"), |a, _, cx| {
                            if let Some(report) = &a.report {
                                cx.write_to_clipboard(ClipboardItem::new_string(report.clone()));
                            }
                        }))
                        .child(button(cx, "close", tr("关闭"), |a, _, _| a.report = None)),
                );
        }
        div()
    }

    fn trash(&self, p: Pal, cx: &Cx) -> Div {
        let mut page = col().gap_3().flex_shrink_0().child(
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
        for d in &self.deleted {
            let id = d.rec.id;
            let state = match d.mode {
                RemoveMode::KeepFiles => "保留文件",
                RemoveMode::TrashFiles => "文件在系统回收站",
                RemoveMode::DeleteFiles => "文件已删除",
            };
            page = page.child(
                row()
                    .h(px(48.))
                    .hover(|d| d.bg(rgb(p.tint)))
                    .child({
                        let (g, c) = file_glyph(&d.rec.filename, &p);
                        icon(g, 20.).text_color(rgb(c))
                    })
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
                                move |a, _, cx| {
                                    if !a.engine.restore(id) {
                                        a.toast(tr("无法恢复"), true);
                                    }
                                    a.refresh(cx);
                                },
                            ))
                            .child(
                                button(
                                    cx,
                                    format!("purge-{id}"),
                                    tr("彻底删除"),
                                    move |a, _, cx| {
                                        a.engine.purge_deleted(Some(id));
                                        a.refresh(cx);
                                    },
                                )
                                .text_color(rgb(p.red)),
                            ),
                    ),
            );
        }
        page
    }

    fn cache_page(&self, p: Pal, cx: &Cx) -> Div {
        let mut page = col().gap_3().flex_shrink_0().child(
            row()
                .justify_between()
                .child(heading(tr("缓存")))
                .child(button(cx, "refresh", tr("刷新"), |app, _, _| {
                    app.load_cache(None)
                })),
        );
        if self.loading_cache {
            return page.child(p.sub(tr("正在检查…")));
        }
        if let Some(c) = &self.cache {
            let mut summary = col().gap_2();
            for (name, n) in [
                ("下载中", c.active_bytes),
                ("回收站", c.deleted_bytes),
                ("孤儿文件", c.orphan_bytes),
            ] {
                summary = summary.child(
                    row()
                        .justify_between()
                        .child(tr(name))
                        .child(heading(bytes(n))),
                );
            }
            if let Some(n) = c.free_space {
                summary = summary.child(p.sub(format!("{}   {}", tr("磁盘剩余"), bytes(n))));
            }
            page = page.child(summary).child(
                row()
                    .flex_wrap()
                    .child(button(cx, "orphan", tr("清理孤儿文件"), |a, _, _| {
                        a.load_cache(Some(CacheKind::Orphan))
                    }))
                    .child(button(
                        cx,
                        "trash",
                        tr("清理回收站缓存"),
                        |a, _, _| a.load_cache(Some(CacheKind::Deleted)),
                    ))
                    .child(button(
                        cx,
                        "missing",
                        trf("移除文件丢失的任务 ({})", &[&c.missing_files]),
                        |a, _, _| a.load_cache(Some(CacheKind::Active)),
                    )),
            );
            for (i, item) in c.items.iter().enumerate() {
                let path = item.path.clone();
                let label = match item.kind {
                    CacheKind::Active => "下载中",
                    CacheKind::Deleted => "回收站",
                    CacheKind::Orphan => "孤儿",
                };
                page = page.child(
                    row()
                        .child(p.sub(tr(label)))
                        .child(div().flex_1().truncate().child(path.display().to_string()))
                        .child(p.sub(bytes(item.bytes)))
                        .child(button(
                            cx,
                            ("reveal", i),
                            tr("打开所在文件夹"),
                            move |a, _, _| a.reveal(&path),
                        )),
                );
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
            tabs = tabs.child(
                row()
                    .id(("tab", i))
                    .cursor_pointer()
                    .px_2()
                    .h(px(38.))
                    .text_color(rgb(p.weak))
                    .when(i == self.browser_tab, |d| {
                        d.border_b_2()
                            .border_color(rgb(p.text))
                            .text_color(rgb(p.text))
                    })
                    .child(browser_logo(b, 16.))
                    .child(b.name)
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
