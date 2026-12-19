use super::*;
use gpui::MouseButton;
use ui::{MenuStyle, col, heading, ic, icon, row};

#[derive(Default)]
pub(super) struct Controls {
    menu: Option<&'static str>,
    drag: Option<Drag>,
    editing: Option<NumberEdit>,
}

struct NumberEdit {
    label: &'static str,
    field: Entity<TextInput>,
    range: std::ops::RangeInclusive<u64>,
    set: fn(&mut Settings, u64),
}

impl NumberEdit {
    fn value(&self, cx: &App) -> Option<u64> {
        self.field
            .read(cx)
            .content
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|n| self.range.contains(n))
    }
}

struct Drag {
    label: &'static str,
    x: gpui::Pixels,
    initial: u64,
    range: std::ops::RangeInclusive<u64>,
    set: fn(&mut Settings, u64),
    moved: bool,
}

impl Desktop {
    pub(super) fn drag_setting(&mut self, e: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        if e.pressed_button != Some(MouseButton::Left) {
            self.controls.drag = None;
            return;
        }
        let Some(drag) = &mut self.controls.drag else {
            return;
        };
        let dx = f32::from(e.position.x - drag.x);
        if !drag.moved && dx.abs() < 3. {
            return;
        }
        drag.moved = true;
        let step = if e.modifiers.shift { 0.1 } else { 1. };
        let value = drag
            .initial
            .saturating_add_signed((dx * step).round() as i64)
            .clamp(*drag.range.start(), *drag.range.end());
        (drag.set)(&mut self.draft, value);
        self.dirty = Some(Instant::now());
        cx.notify();
    }
}

// Separate the page, groups and controls with small luminance steps.
pub(super) fn palette(mut p: Pal) -> Pal {
    if !p.dark {
        p.panel = 0xfafafa;
        p.line = 0xf3f3f3;
        p.input = 0xf1f1f1;
        p.text = 0x202020;
        p.weak = 0x737373;
    } else {
        p.bg = 0x191919;
        p.panel = 0x212121;
        p.line = 0x272727;
        p.input = 0x2b2b2b;
        p.text = 0xf1f1f1;
        p.weak = 0xa1a1a1;
    }
    p
}

fn control_border(p: Pal) -> gpui::Rgba {
    rgba(if !p.dark { 0x00000004 } else { 0xffffff04 })
}

fn control(p: Pal, d: Stateful<Div>) -> Stateful<Div> {
    d.h(px(31.))
        .rounded(px(9.))
        .bg(rgb(p.input))
        .border_1()
        .border_color(control_border(p))
        .text_color(rgb(if !p.dark { 0x383838 } else { 0xdddddd }))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
}

fn button(
    p: Pal,
    cx: &Context<Desktop>,
    id: &'static str,
    label: impl Into<SharedString>,
    action: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
) -> Stateful<Div> {
    control(p, ui::button(cx, id, label, action).px(px(12.)))
}

fn group(p: Pal, title: &'static str, items: Vec<Div>) -> Div {
    let mut card = col()
        .rounded(px(11.))
        .bg(rgb(p.panel))
        .border_1()
        .border_color(rgb(if !p.dark { 0xf6f6f6 } else { 0x242424 }))
        .flex_shrink_0();
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            card = card.child(div().mx(px(17.)).h(px(1.)).bg(rgb(p.line)).flex_shrink_0());
        }
        card = card.child(item);
    }
    col()
        .mt(px(28.))
        .gap(px(13.))
        .flex_shrink_0()
        .child(heading(tr(title)).text_size(px(18.)).line_height(px(24.)))
        .child(card)
}

fn setting(p: Pal, label: &'static str, desc: impl Into<SharedString>, height: f32, control: impl IntoElement) -> Div {
    let desc = desc.into();
    let mut text = col().flex_1().gap(px(2.)).line_height(px(19.))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(tr(label)));
    if !desc.is_empty() {
        text = text.child(p.sub(desc).text_size(px(12.5)).line_height(px(18.)));
    }
    row()
        .px(px(17.))
        .gap(px(16.))
        .min_h(px(height))
        .py(px(12.))
        .text_size(px(13.5))
        .flex_shrink_0()
        .child(text.when(height > 64., |d| d.self_start().mt(px(3.))))
        .child(row().flex_1().justify_end().child(control))
}

fn toggle(
    p: Pal,
    anim: &anim::Animator,
    cx: &Context<Desktop>,
    label: &'static str,
    desc: &'static str,
    on: bool,
    enabled: bool,
    change: fn(&mut Settings),
) -> Div {
    let off = if !p.dark { 0xd9d9d9 } else { 0x505050 };
    let t = anim.animate_bool(anim::AnimKey::Toggle(label), on, 0.14);
    let track = anim::blend_rgb(if p.dark { 0xe0e0e0 } else { 0x333333 }, off, t);
    let knob_x = 2. + 15. * t;
    let switch = row()
        .id(label)
        .relative()
        .w(px(35.))
        .h(px(20.))
        .rounded_full()
        .bg(rgb(track))
        .child(
            div()
                .absolute()
                .left(px(knob_x))
                .top(px(2.))
                .size(px(16.))
                .shadow_sm()
                .rounded_full()
                .bg(rgb(anim::blend_rgb(if p.dark { 0x222222 } else { 0xffffff }, 0xffffff, t))),
        );
    let switch = if enabled {
        switch
            .cursor_pointer()
            .hover(|d| d.opacity(0.84))
            .on_click(cx.listener(move |a, _, _, cx| {
                change(&mut a.draft);
                a.save_settings(cx);
                cx.notify();
            }))
    } else {
        switch.opacity(0.48)
    };
    setting(p, label, tr(desc), if desc.is_empty() { 52. } else { 56. }, switch)
}

impl Desktop {
    fn picker<T: Copy + PartialEq + 'static, const N: usize>(
        &self,
        p: Pal,
        cx: &Context<Self>,
        id: &'static str,
        width: f32,
        current: T,
        choices: [(T, &'static str); N],
        apply: fn(&mut Settings, T),
    ) -> Div {
        let label = choices.iter().find(|(v, _)| *v == current).map_or("", |(_, s)| *s);
        let open = self.controls.menu == Some(id);
        let style = MenuStyle::new(p);
        let eased = self.anim.animate_bool(anim::AnimKey::Menu(id), open, anim::MENU_SECS);
        let mut base = div().relative().child(
            control(p, row().id(id))
                .max_w(px(width))
                .px(px(10.))
                .gap(px(10.))
                .hover(|d| d.bg(rgba(0x88888828)))
                .cursor_pointer()
                .text_size(px(13.))
                .child(div().truncate().child(label))
                .child(icon(ic::CARET_DOWN, 14.).text_color(rgb(p.weak)))
                .on_click(cx.listener(move |a, _, w, cx| {
                    w.blur(cx);
                    a.controls.menu = if open { None } else { Some(id) };
                    cx.notify();
                })),
        );
        if open {
            let mut menu = style.panel(format!("settings-menu-{id}"), width, eased, None)
                .on_scroll(cx.listener(|a, _, _, cx| {
                    a.controls.menu = None;
                    cx.notify();
                }))
                .on_mouse_down_out(cx.listener(move |a, _, _, cx| {
                    if a.controls.menu == Some(id) {
                        a.controls.menu = None;
                        cx.notify();
                    }
                }));
            for (index, (value, text)) in choices.into_iter().enumerate() {
                menu = menu.child(
                    style.item((id, index), false, None)
                        .child(div().flex_1().truncate().child(text))
                        .when(current == value, |d| d.child("✓"))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.controls.menu = None;
                            apply(&mut a.draft, value);
                            a.save_settings(cx);
                            cx.notify();
                        })),
                );
            }
            base = base.child(
                div()
                    .absolute()
                    .top(px(34.))
                    .right_0()
                    .child(gpui::deferred(gpui::anchored().anchor(gpui::Anchor::TopRight)
                        .snap_to_window_with_margin(px(8.)).child(menu)).priority(2)),
            );
        }
        base
    }

    pub(super) fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.dirty = None;
        let previous = self.engine.settings();
        let result = self.engine.set_settings(self.draft.clone());
        self.draft = self.engine.settings();
        if let Err(e) = result {
            // Rebuild editors from the settings the engine actually accepted.
            self.fields.clear();
            self.controls = Controls::default();
            self.toast(e.to_string(), true);
            return;
        }
        if previous.launch_at_login != self.draft.launch_at_login {
            win::set_autostart(self.draft.launch_at_login);
        }
        if previous.language != self.draft.language {
            self.input
                .update(cx, |field, cx| field.set_placeholder(input_hint(), cx));
        }
        #[cfg(target_os = "linux")]
        if previous.display_backend != self.draft.display_backend {
            match std::env::current_exe().and_then(|exe| {
                std::process::Command::new(exe)
                    .arg("--restart-after")
                    .arg(std::process::id().to_string())
                    .spawn()
            }) {
                Ok(_) => cx.quit(),
                Err(e) => self.toast(e.to_string(), true),
            }
        }
    }

    fn pick_folder(&self, cache: bool) {
        let tx = self.tx.clone();
        let path = if cache {
            self.draft.cache_dir.as_ref().unwrap_or(&self.draft.download_dir)
        } else {
            &self.draft.download_dir
        }
        .clone();
        self.rt.spawn(async move {
            if let Some(folder) = rfd::AsyncFileDialog::new().set_directory(path).pick_folder().await {
                let _ = tx.send(Signal::Folder(cache, folder.path().into())).await;
            }
        });
    }

    fn field(
        &mut self,
        cx: &mut Context<Self>,
        label: &'static str,
        value: String,
        apply: impl Fn(&mut Settings, &str) + 'static,
    ) -> Entity<TextInput> {
        self.fields
            .entry(label)
            .or_insert_with(|| {
                let field = cx.new(|cx| {
                    if label == "代理地址" {
                        TextInput::multiline(value, "http://127.0.0.1:7890", cx)
                    } else {
                        TextInput::new(value, "", cx)
                    }
                });
                cx.subscribe(&field, move |app, field, _: &input::Edited, cx| {
                    let field = field.read(cx);
                    apply(&mut app.draft, &field.content);
                    app.dirty = Some(Instant::now());
                    cx.notify();
                })
                .detach();
                field
            })
            .clone()
    }

    fn number(
        &mut self,
        p: Pal,
        cx: &mut Context<Self>,
        label: &'static str,
        desc: &'static str,
        value: u64,
        range: std::ops::RangeInclusive<u64>,
        suffix: &'static str,
        set: fn(&mut Settings, u64),
    ) -> Div {
        let height = if desc.is_empty() { 52. } else { 56. };
        if let Some(editor) = &self.controls.editing
            && editor.label == label
        {
            let invalid = editor.value(cx).is_none();
            let field = editor.field.clone();
            let edit = row()
                .w(px(100.))
                .h(px(30.))
                .px_2()
                .rounded_md()
                .bg(rgb(p.input))
                .border_1()
                .border_color(rgb(if invalid { p.red } else { 0x888888 }))
                .child(field)
                .id(label)
                .on_mouse_down_out(cx.listener(move |a, _, _, cx| {
                    a.finish_number(true, cx);
                }))
                .on_key_down(cx.listener(move |a, e: &gpui::KeyDownEvent, w, cx| {
                    let key = e.keystroke.key.as_str();
                    if !matches!(key, "enter" | "escape" | "tab") {
                        return;
                    }
                    if let Some(editor) = &a.controls.editing
                        && (editor.field.read(cx).composing() || (key == "enter" && editor.value(cx).is_none()))
                    {
                        return;
                    }
                    a.finish_number(key != "escape", cx);
                    w.blur(cx);
                }));
            return setting(p, label, tr(desc), height, row().child(edit).when(!suffix.is_empty(), |d| d.child(p.sub(suffix))));
        }
        let control = control(p, row().id(label))
            .min_w(px(56.))
            .px(px(9.))
            .gap(px(8.))
            .justify_between()
            .hover(|d| d.bg(rgba(0x8888882c)))
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .child(format!("{value}{suffix}"))
            .child(icon(ic::ARROWS_HORIZONTAL, 13.).text_color(rgb(p.weak)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |a, e: &gpui::MouseDownEvent, w, cx| {
                    w.blur(cx);
                    a.controls.drag = Some(Drag {
                        label,
                        x: e.position.x,
                        initial: value,
                        range: range.clone(),
                        set,
                        moved: false,
                    });
                    cx.stop_propagation();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |a, _, _, _| {
                    if a.controls.drag.as_ref().is_some_and(|d| d.label == label) {
                        a.controls.drag = None;
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |a, _, w, cx| {
                    let Some(d) = a.controls.drag.take() else {
                        return;
                    };
                    if d.label != label || d.moved {
                        return;
                    }
                    let field = cx.new(|cx| TextInput::new(value.to_string(), "", cx));
                    cx.observe(&field, |_, _, cx| cx.notify()).detach();
                    a.controls.editing = Some(NumberEdit {
                        label,
                        field: field.clone(),
                        range: d.range,
                        set,
                    });
                    field.update(cx, |field, cx| field.begin_edit(w, cx));
                    cx.notify();
                }),
            );
        setting(p, label, tr(desc), height, control)
    }

    // Never stage a valid prefix of an unfinished number for autosave.
    pub(super) fn finish_number(&mut self, commit: bool, cx: &mut Context<Self>) {
        let Some(editor) = self.controls.editing.take() else {
            return;
        };
        if commit && let Some(n) = editor.value(cx) {
            (editor.set)(&mut self.draft, n);
            self.dirty = Some(Instant::now());
        }
        cx.notify();
    }

    pub(super) fn settings(&mut self, p: Pal, cx: &mut Context<Self>) -> Div {
        macro_rules! number {
            ($label:literal, $desc:literal, $($key:ident).+, $range:expr, $unit:expr, $suffix:expr) => {
                self.number(p, cx, $label, $desc, self.draft.$($key).+ as u64 / $unit, $range, $suffix,
                    |s, n| s.$($key).+ = (n * $unit) as _)
            };
        }
        macro_rules! switch {
            ($label:literal, $desc:literal, $enabled:expr, $($key:ident).+) => {
                toggle(p, &self.anim, cx, $label, $desc, self.draft.$($key).+, $enabled, |s| s.$($key).+ = !s.$($key).+)
            };
        }
        let general = vec![
            #[cfg(windows)]
            switch!("开机自启", "", true, launch_at_login),
            #[cfg(windows)]
            switch!(
                "开机时静默启动",
                "开机自启时只在托盘运行，不弹出主窗口",
                self.draft.launch_at_login,
                start_minimized
            ),
            setting(
                p,
                "语言",
                tr("界面语言；跟随系统按系统语言显示"),
                52.,
                self.picker(p, cx, "language", 160., self.draft.language, lang_options(), |s, v| {
                    s.language = v
                }),
            ),
            #[cfg(target_os = "linux")]
            setting(
                p,
                "显示后端",
                tr("Linux 使用的显示服务器，更改后自动重启生效"),
                56.,
                self.picker(
                    p,
                    cx,
                    "backend",
                    160.,
                    self.draft.display_backend,
                    backend_options(),
                    |s, v| s.display_backend = v,
                ),
            ),
        ];
        let mut downloads = Vec::new();
        for (cache, label, dir) in [
            (false, "下载目录", Some(&self.draft.download_dir)),
            (true, "缓存目录", self.draft.cache_dir.as_ref()),
        ] {
            let path = dir
                .map(|d| d.display().to_string())
                .unwrap_or_else(|| tr("下载目录").to_owned());
            let controls = row()
                .flex_1()
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_right()
                        .text_size(px(12.5))
                        .when(dir.is_none(), |d| d.text_color(rgb(p.weak)))
                        .child(path),
                )
                .when(cache && dir.is_some(), |d| {
                    d.child(button(p, cx, "reset-dir", tr("默认"), |a, _, cx| {
                        a.draft.cache_dir = None;
                        a.save_settings(cx);
                    }))
                })
                .child(button(p, cx, label, tr("更改"), move |a, _, _| a.pick_folder(cache)));
            downloads.push(setting(p, label, "", 52., controls));
        }
        downloads.extend([
            number!("同时下载任务", "超出的任务会排队", max_concurrent_tasks, 1..=64, 1, ""),
            number!(
                "初始连接数",
                "每个任务开始时的连接数",
                initial_connections,
                1..=256,
                1,
                ""
            ),
            number!(
                "单任务最大连接数",
                "自动调节的上限",
                max_connections_per_task,
                1..=256,
                1,
                ""
            ),
            number!("全局最大连接数", "所有任务合计", max_connections_total, 1..=4096, 1, ""),
            number!(
                "最小分段",
                "小于这个大小不再切分",
                min_split_size,
                64..=65536,
                1024,
                " KB"
            ),
            number!("限速", "0 为不限", speed_limit, 0..=10_000_000, 1024, " KB/s"),
            number!("分段重试次数", "", segment_retries, 0..=1000, 1, ""),
            number!("任务自动重试次数", "", task_auto_retries, 0..=100, 1, ""),
        ]);
        let proxies = self.field(cx, "代理地址", self.draft.proxy.proxies.join("\n"), |s, text| {
            s.proxy.proxies = text.split_whitespace().map(str::to_owned).collect();
        });
        let agent = self.field(cx, "User-Agent", self.draft.user_agent.clone(), |s, text| {
            s.user_agent = text.to_string();
        });
        let found = self.engine.detected_proxies();
        let network = vec![
            setting(
                p,
                "代理模式",
                "",
                52.,
                self.picker(
                    p,
                    cx,
                    "proxy-mode",
                    if self.draft.proxy.mode.label().is_ascii() {
                        300.
                    } else {
                        230.
                    },
                    self.draft.proxy.mode,
                    ProxyMode::ALL.map(|m| (m, m.label())),
                    |s, v| s.proxy.mode = v,
                ),
            ),
            setting(p, "代理地址", tr("每行一个"), 92., field_box(p, proxies, 260., 76.)),
            switch!(
                "自动探测本机代理",
                "扫描 Clash、v2rayN 等常用端口",
                true,
                proxy.auto_detect
            ),
            switch!("使用系统代理", "", true, proxy.use_system),
            number!(
                "直连等待",
                "超时后同时尝试代理",
                proxy.hedge_delay_ms,
                0..=30000,
                1,
                " ms"
            ),
            setting(
                p,
                "已发现代理",
                if found.is_empty() {
                    tr("无").to_string()
                } else {
                    found.join("  ")
                },
                56.,
                button(
                    p,
                    cx,
                    "detect",
                    if self.engine.is_detecting() {
                        tr("正在检查…")
                    } else {
                        tr("刷新")
                    },
                    |a, _, _| a.engine.detect_proxies(),
                ),
            ),
            setting(p, "User-Agent", "", 52., field_box(p, agent, 300., 30.)),
        ];
        let browser = vec![
            number!(
                "接管最小文件",
                "小于这个大小交给浏览器下载",
                takeover_min_size,
                0..=10_000_000,
                1024,
                " KB"
            ),
            number!("本地端口", "重启后生效", api_port, 1024..=65535, 1, ""),
        ];
        let cleanup = vec![
            number!("回收站保留", "", deleted_retention_days, 0..=3650, 1, tr(" 天")),
            number!(
                "孤儿文件自动清理",
                "0 为不清理",
                orphan_auto_clean_days,
                0..=3650,
                1,
                tr(" 天")
            ),
            switch!("完成后刷盘", "确保文件完整写入磁盘", true, sync_on_complete),
        ];
        col()
            .w_full()
            .on_scroll(cx.listener(|a, _, _, cx| {
                if a.controls.menu.take().is_some() {
                    cx.notify();
                }
            }))
            .max_w(px(696.))
            .mx_auto()
            .pt(px(32.))
            .pb(px(48.))
            .flex_shrink_0()
            .child(heading(tr("设置")).text_size(px(24.)).line_height(px(28.)))
            .child(group(p, "常规", general))
            .child(group(p, "下载", downloads))
            .child(group(p, "网络", network))
            .child(group(p, "浏览器", browser))
            .child(group(p, "清理", cleanup))
            .child(group(p, "关于", vec![self.about(p, cx)]))
    }

    fn about(&self, p: Pal, cx: &Context<Self>) -> Div {
        let (count, total) = self
            .views
            .iter()
            .filter(|v| v.status == Status::Completed)
            .fold((0usize, 0u64), |(n, t), v| (n + 1, t + v.size.unwrap_or(0)));
        let links = row()
            .gap(px(12.))
            .child(link(p, cx, "data", tr("打开数据目录"), |a, _| {
                a.open_path(a.engine.data_dir())
            }))
            .child(link(p, cx, "repo", "GitHub", |_, cx| {
                cx.open_url("https://github.com/shuakami/gagadown")
            }))
            .child(link(p, cx, "privacy", tr("隐私政策"), |_, cx| {
                cx.open_url("https://github.com/shuakami/gagadown/blob/main/docs/privacy-policy.md")
            }))
            .child(div().flex_1())
            .child(
                p.sub(trf("已完成 {} 个下载，共 {}", &[&count, &bytes(total)]))
                    .text_size(px(11.5))
                    .text_right()
                    .line_height(px(15.)),
            );
        let mut body = col()
            .flex_1()
            .text_size(px(13.))
            .line_height(px(19.))
            .child(
                row()
                    .h(px(30.))
                    .child(heading("GaGaDown").text_size(px(20.)))
                    .child(p.sub(format!("v{}", env!("CARGO_PKG_VERSION"))))
                    .child(div().flex_1())
                    .child(button(p, cx, "check", self.update_label(), |a, _, _| a.start_update()))
                    .child(link(p, cx, "quit", tr("退出"), |_, cx| cx.quit())),
            )
            .child(div().mt_1().opacity(0.78).child("To see a World in a Grain of Sand"))
            .child(div().opacity(0.78).child("And a Heaven in a Wild Flower"))
            .child(p.sub("— William Blake").text_size(px(11.5)))
            .child(links.mt(px(10.)));
        if let update::Stage::Failed(e) = &*self.update.lock() {
            body = body.child(p.sub(e.clone()).text_color(rgb(p.red)));
        }
        row()
            .min_h(px(150.))
            .py_3()
            .pr(px(20.))
            .gap_0()
            .child(row().w(px(140.)).justify_center().child(ui::logo(88.)))
            .child(body)
    }
}

fn field_box(p: Pal, field: Entity<TextInput>, width: f32, height: f32) -> Div {
    row()
        .w(px(width))
        .max_w_full()
        .h(px(height))
        .px_2()
        .rounded(px(8.))
        .bg(rgb(p.input))
        .border_1()
        .border_color(control_border(p))
        .text_color(rgb(p.text))
        .child(field)
}

fn link(
    p: Pal,
    cx: &Context<Desktop>,
    id: &'static str,
    label: &'static str,
    action: impl Fn(&mut Desktop, &mut Context<Desktop>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .text_color(rgb(p.text))
        .underline()
        .text_size(px(12.5))
        .hover(|d| d.opacity(0.78))
        .on_click(cx.listener(move |a, _, _, cx| action(a, cx)))
        .child(label)
}
