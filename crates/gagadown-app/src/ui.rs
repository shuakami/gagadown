use super::*;

#[derive(Clone, Copy)]
pub(super) struct Pal {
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
                text: 0xf4f5f8,
                weak: 0xadb6c6,
                red: 0xff8880,
                orange: 0xfdb765,
                bg: 0x16181e,
                panel: 0x20232b,
                line: 0x333943,
                accent: 0x82baff,
                tint: 0x273b53,
            }
        } else {
            Self {
                text: 0x182438,
                weak: 0x59687c,
                red: 0xbb323c,
                orange: 0x9d510d,
                bg: 0xf5f7fa,
                panel: 0xffffff,
                line: 0xe1e6ec,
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
    pub fn field(self, field: &Entity<TextInput>) -> Div {
        row()
            .min_w_0()
            .flex_1()
            .px_3()
            .py_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(self.line))
            .bg(rgb(self.panel))
            .child(field.clone())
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
        .h(px(33.))
        .px_3()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .bg(rgba(0x8194ad18))
        .hover(|s| s.bg(rgba(0x8194ad36)))
        .active(|s| s.bg(rgba(0x8194ad58)))
        .child(label.into())
        .on_click(cx.listener(move |app, _, window, cx| {
            cx.stop_propagation();
            action(app, window, cx);
            cx.notify();
        }))
}

pub(super) fn primary(button: Stateful<Div>) -> Stateful<Div> {
    button
        .bg(rgb(0x1165c5))
        .text_color(rgb(0xffffff))
        .hover(|s| s.bg(rgb(0x0957ad)))
        .active(|s| s.bg(rgb(0x064587)))
}

fn progress(v: &TaskView, p: Pal) -> Div {
    let color = match v.status {
        Status::Failed => p.red,
        Status::Paused => p.weak,
        Status::Completed => 0x22a779,
        _ => p.accent,
    };
    let track = div()
        .w_full()
        .rounded_full()
        .overflow_hidden()
        .h(px(5.))
        .bg(rgb(p.line));
    if v.segments.len() > 1
        && v.status == Status::Running
        && let Some(total) = v.size.filter(|t| *t > 0)
    {
        track.relative().children(v.segments.iter().map(|s| {
            div()
                .absolute()
                .h_full()
                .left(relative(s.start as f32 / total as f32))
                .w(relative(s.done.saturating_sub(s.start) as f32 / total as f32))
                .bg(rgb(color))
        }))
    } else {
        track.child(div().h_full().w(relative(frac(v))).bg(rgb(color)))
    }
}

impl Desktop {
    pub(super) fn render(&mut self, popup: Option<Uuid>, window: &mut Window, cx: &mut Cx) -> Div {
        let p = Pal::new(window, self.accent);
        tracing::trace!(target:"gagadown_ui",popup=popup.is_some(),tasks=self.views.len(),"render");
        let mut font = gpui::Font::default();
        #[cfg(windows)]
        {
            font.family = "Segoe UI".into();
            font.fallbacks = Some(gpui::FontFallbacks::from_fonts(vec![
                "Microsoft YaHei UI".into(),
                "Microsoft YaHei".into(),
            ]));
        }
        #[cfg(not(windows))]
        {
            font.fallbacks = Some(gpui::FontFallbacks::from_fonts(vec!["Noto Sans CJK SC".into()]));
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
        if let Some(key) = popup {
            return root.child(self.popup(key, p, cx));
        }
        let modal = self.dev_warning || self.report.is_some() || !self.remove_ids.is_empty() || self.empty_trash;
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
        let mut main = col().flex_1().h_full();
        if !modal && self.page == Page::Downloads {
            main = main.child(
                row()
                    .px_6()
                    .pt_5()
                    .pb_2()
                    .flex_shrink_0()
                    .child(
                        p.field(&self.input)
                            .on_key_down(cx.listener(
                                |app, e: &gpui::KeyDownEvent, w, cx| match e.keystroke.key.as_str() {
                                    "enter" => {
                                        app.add_input(w, cx);
                                        app.refresh(cx);
                                    }
                                    "escape" => app.input.update(cx, |field, cx| field.reset(w, cx)),
                                    _ => {}
                                },
                            )),
                    )
                    .child(
                        primary(button(cx, "add", tr("开始下载"), |app, w, cx| {
                            app.add_input(w, cx);
                            app.refresh(cx);
                        }))
                        .h(px(40.)),
                    ),
            );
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
                .px_6()
                .py_4()
                .child(page),
        );
        let mut footer = row()
            .px_6()
            .py_2()
            .border_t_1()
            .border_color(rgb(p.line))
            .flex_shrink_0();
        if let Some((_, msg, bad)) = &self.toast {
            footer = footer.child(
                p.sub(msg.clone())
                    .flex_1()
                    .text_color(rgb(if *bad { p.red } else { p.accent })),
            );
        } else {
            let running = self.views.iter().filter(|v| v.status == Status::Running).count();
            let queued = self.views.iter().filter(|v| v.status == Status::Queued).count();
            footer = footer
                .child(p.sub(trf("{} 个下载中", &[&running])))
                .child(p.sub(trf("{} 个排队", &[&queued])).flex_1());
        }
        footer = footer.child(p.sub(speed(self.engine.total_speed())));
        root.child(self.sidebar(p, cx, modal)).child(main.child(footer))
    }

    fn sidebar(&self, p: Pal, cx: &Cx, modal: bool) -> Div {
        static LOGO: std::sync::OnceLock<Arc<gpui::Image>> = std::sync::OnceLock::new();
        let logo = LOGO.get_or_init(|| {
            Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                include_bytes!("../../../assets/icon.png").to_vec(),
            ))
        });
        let mut bar = col()
            .w(px(176.))
            .flex_shrink_0()
            .h_full()
            .border_r_1()
            .border_color(rgb(p.line))
            .px_3()
            .py_5()
            .gap_1()
            .bg(rgb(p.panel))
            .child(
                row()
                    .px_2()
                    .mb_6()
                    .child(gpui::img(logo.clone()).size(px(32.)))
                    .child(heading("GaGaDown")),
            );
        for (page, label) in [
            (Page::Downloads, "下载"),
            (Page::Trash, "回收站"),
            (Page::Cache, "缓存"),
            (Page::Extension, "浏览器插件"),
            (Page::Settings, "设置"),
        ] {
            let current = self.page == page;
            let item = button(cx, label, tr(label), move |app, w, cx| {
                if modal {
                    return;
                }
                if app.dirty.is_some() {
                    app.save_settings(cx);
                }
                if app.page == Page::Settings && page != Page::Settings {
                    app.fields.clear();
                    app.invalid_fields.clear();
                }
                app.page = page;
                if page == Page::Cache {
                    app.load_cache(None);
                }
                if page == Page::Downloads {
                    w.focus(&app.input.focus_handle(cx), cx);
                } else {
                    w.blur(cx);
                }
                app.refresh(cx);
            })
            .justify_start()
            .h(px(41.))
            .text_size(px(14.))
            .bg(rgb(if current { p.tint } else { p.panel }))
            .text_color(rgb(if current { p.accent } else { p.text }));
            bar = bar.child(item);
        }
        bar = bar.child(div().flex_1());
        let stage = self.update.lock().clone();
        if matches!(
            stage,
            update::Stage::Found(..)
                | update::Stage::Downloading(_)
                | update::Stage::Installing
                | update::Stage::Installed
        ) {
            bar = bar.child(
                button(cx, "update", self.update_label(), |app, _, _| app.start_update())
                    .px_1()
                    .text_color(rgb(p.accent)),
            );
        }
        bar.child(
            row()
                .justify_between()
                .pl_2()
                .child(p.sub(format!("v{}", env!("CARGO_PKG_VERSION"))))
                .child(button(cx, "quit", tr("退出"), |_, _, cx| cx.quit())),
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

    fn downloads(&self, p: Pal, cx: &Cx) -> Div {
        let input = self.input.read(cx).content.trim().to_lowercase();
        let mut page = col().gap_3().flex_shrink_0();
        if self.views.is_empty() && self.handoff_fails.is_empty() {
            return page
                .items_center()
                .pt_16()
                .child(heading(tr("欢迎使用 GaGaDown")).text_size(px(24.)))
                .child(p.sub(tr("支持直接粘贴链接并按 Enter 开始")))
                .child(button(cx, "setup", tr("安装插件"), |app, _, _| {
                    app.page = Page::Extension
                }))
                .child(self.languages(p, cx));
        }
        let matches = |v: &&TaskView| {
            input.is_empty()
                || input.contains("://")
                || v.filename.to_lowercase().contains(&input)
                || v.host.to_lowercase().contains(&input)
        };
        if let Some(v) = self.views.iter().find(|v| Some(v.id) == self.selected) {
            page = page.child(self.detail(v, p, cx));
        }
        let mut count = 0;
        for (group, label) in ["下载中", "失败", "已完成"].into_iter().enumerate() {
            let rows: Vec<_> = self
                .views
                .iter()
                .filter(matches)
                .filter(|v| match v.status {
                    Status::Failed => group == 1,
                    Status::Completed => group == 2,
                    _ => group == 0,
                })
                .collect();
            if rows.is_empty() {
                continue;
            }
            count += rows.len();
            let mut header = row()
                .mt_2()
                .child(heading(tr(label)))
                .child(p.sub(rows.len().to_string()))
                .child(div().flex_1());
            if group == 0 {
                header = header
                    .child(button(cx, "resume-all", tr("全部开始"), |a, _, cx| {
                        a.engine.resume_all();
                        a.refresh(cx);
                    }))
                    .child(button(cx, "pause-all", tr("全部暂停"), |a, _, cx| {
                        a.engine.pause_all();
                        a.refresh(cx);
                    }));
            } else {
                if group == 1 {
                    header = header.child(button(cx, "retry-all", tr("全部重试"), |a, _, cx| {
                        a.engine.retry_failed();
                        a.refresh(cx);
                    }));
                }
                let ids: Vec<_> = rows.iter().map(|v| v.id).collect();
                header = header.child(button(cx, ("clear", group), tr("清除全部"), move |a, _, _| {
                    a.remove_ids = ids.clone()
                }));
            }
            page = page.child(header);
            for v in rows {
                let id = v.id;
                let mut actions = row().flex_wrap().justify_end();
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
                buttons.push(("删除", Act::Remove));
                for (label, action) in buttons {
                    actions = actions.child(self.action_button(cx, id, label, action).px_2());
                }
                let (meta, color) = meta_line(v, &p);
                let info = col()
                    .flex_1()
                    .gap_1()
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
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(v.filename.clone()),
                    )
                    .child(p.sub(meta).text_color(rgb(color)).truncate());
                let mut card = p.card().child(row().child(info).child(actions));
                if v.status != Status::Completed {
                    card = card.child(progress(v, p));
                }
                page = page.child(card);
            }
        }
        if count == 0 && self.handoff_fails.is_empty() {
            page = page.child(p.sub(tr("暂无")));
        }
        if !self.handoff_fails.is_empty() {
            page = page.child(row().justify_between().child(heading(tr("未接管"))).child(button(
                cx,
                "clear-handoff",
                tr("清除记录"),
                |a, _, _| a.handoff_fails.clear(),
            )));
            for h in &self.handoff_fails {
                page = page.child(
                    p.card()
                        .child(h.name.clone())
                        .child(p.sub(format!("{}   {}", ago(h.at), h.reason))),
                );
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
        let mut card = p
            .card()
            .border_color(rgb(p.accent))
            .child(
                row()
                    .child(heading(v.filename.clone()).truncate().flex_1())
                    .child(button(cx, "close-detail", tr("关闭"), |a, _, _| a.selected = None)),
            )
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
            card = card.child(
                row().items_end().h(px(54.)).gap_px().children(
                    v.history
                        .iter()
                        .map(|value| div().flex_1().h(relative(*value / peak)).bg(rgb(p.accent)).rounded_sm()),
                ),
            );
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
                    .child(p.sub(tr(label)).w(px(110.)))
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
        let mut body = col().size_full().bg(rgb(p.panel)).p_5().gap_2();
        let mut actions = row().flex_wrap();
        if let Some(v) = self.views.iter().find(|v| Some(v.id) == pop.task) {
            let (meta, color) = meta_line(v, &p);
            let id = v.id;
            body = body
                .child(heading(v.filename.clone()).truncate())
                .child(
                    row()
                        .child(p.sub(v.host.clone()).truncate().flex_1())
                        .child(heading(format!("{:.1}%", frac(v) * 100.))),
                )
                .child(progress(v, p))
                .child(p.sub(meta).text_color(rgb(color)).truncate());
            actions = actions
                .child(
                    button(cx, "show", tr("在主界面中显示"), move |a, w, cx| {
                        if a.dirty.is_some() {
                            a.save_settings(cx);
                        }
                        a.report = None;
                        a.remove_ids.clear();
                        a.empty_trash = false;
                        a.page = Page::Downloads;
                        a.select(id);
                        a.dismiss_popup(key);
                        w.remove_window();
                        a.show_main(cx);
                    })
                    .text_color(rgb(p.accent)),
                )
                .child(div().flex_1());
            if v.status == Status::Completed && !v.file_missing {
                for (label, act) in [("打开所在文件夹", Act::Reveal), ("打开", Act::Open)] {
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
                let cancel_label = if can_cancel { tr("取消") } else { tr("关闭") };
                actions = actions
                    .child(button(cx, "cancel", cancel_label, move |a, w, _| {
                        if can_cancel {
                            a.cancel_popup(key);
                        } else {
                            a.dismiss_popup(key);
                        }
                        w.remove_window();
                    }))
                    .child(primary(self.action_button(cx, id, label, act)));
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
                    .child(p.sub(trf("无法接管：{}", &[e])).text_color(rgb(p.red)).truncate())
                    .child(p.sub(tr("已交给浏览器继续下载")));
                tr("关闭")
            } else {
                body = body.child(p.sub(tr("正在连接…")));
                if pop.task.is_none() { tr("取消") } else { tr("关闭") }
            };
            let pending = pop.error.is_none() && pop.task.is_none();
            actions = actions.justify_end().child(button(cx, "close", label, move |a, w, _| {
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
                .child(tr("检测到 GAGADOWN_DEV=1，本实例显示的内容可能为模拟数据："))
                .child(tr("如果你不清楚这个模式的用途，请以普通模式运行。"))
                .child(
                    row()
                        .child(button(cx, "normal", tr("以普通模式运行"), |app, _, cx| {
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
                        }))
                        .child(primary(button(cx, "dev", tr("继续开发者模式"), |app, _, _| {
                            app.dev_warning = false
                        }))),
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
        let mut card = p.card().child(heading(if self.empty_trash {
            tr("清空回收站")
        } else {
            tr("删除任务")
        }));
        for v in self.views.iter().filter(|v| self.remove_ids.contains(&v.id)).take(5) {
            card = card.child(p.sub(v.filename.clone()).truncate());
        }
        for (i, (mode, label)) in [
            (RemoveMode::KeepFiles, "只删除任务，保留文件"),
            (RemoveMode::TrashFiles, "文件移到系统回收站"),
            (RemoveMode::DeleteFiles, "彻底删除文件"),
        ]
        .into_iter()
        .enumerate()
        {
            let choice = button(cx, ("mode", i), tr(label), move |a, _, _| a.remove_mode = mode);
            card = card.child(choice.when(mode == self.remove_mode, |s| {
                s.bg(rgb(p.tint)).text_color(rgb(p.accent))
            }));
        }
        card.child(
            row()
                .justify_end()
                .child(button(cx, "cancel", tr("取消"), |a, _, _| {
                    a.empty_trash = false;
                    a.remove_ids.clear();
                }))
                .child(
                    button(cx, "remove", tr("删除"), |a, _, cx| {
                        let mode = a.remove_mode;
                        if a.empty_trash {
                            a.engine.clear_deleted(mode);
                            a.empty_trash = false;
                        }
                        for id in std::mem::take(&mut a.remove_ids) {
                            a.remove(id, mode);
                        }
                        a.remove_mode = RemoveMode::TrashFiles;
                        a.refresh(cx);
                    })
                    .text_color(rgb(p.red)),
                ),
        )
    }

    fn trash(&self, p: Pal, cx: &Cx) -> Div {
        let mut page = col()
            .gap_3()
            .flex_shrink_0()
            .child(row().justify_between().child(heading(tr("回收站"))).child(button(
                cx,
                "empty",
                tr("清空回收站"),
                |a, _, _| a.empty_trash = true,
            )));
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
                p.card().child(
                    row()
                        .child(
                            col()
                                .flex_1()
                                .child(div().truncate().child(d.rec.filename.clone()))
                                .child(p.sub(format!("{}   {}", tr(state), when(d.deleted_at)))),
                        )
                        .child(button(cx, format!("restore-{id}"), tr("恢复"), move |a, _, cx| {
                            if !a.engine.restore(id) {
                                a.toast(tr("无法恢复"), true);
                            }
                            a.refresh(cx);
                        }))
                        .child(
                            button(cx, format!("purge-{id}"), tr("彻底删除"), move |a, _, cx| {
                                a.engine.purge_deleted(Some(id));
                                a.refresh(cx);
                            })
                            .text_color(rgb(p.red)),
                        ),
                ),
            );
        }
        page
    }

    fn cache_page(&self, p: Pal, cx: &Cx) -> Div {
        let mut page =
            col()
                .gap_3()
                .flex_shrink_0()
                .child(row().justify_between().child(heading(tr("缓存"))).child(button(
                    cx,
                    "refresh",
                    tr("刷新"),
                    |app, _, _| app.load_cache(None),
                )));
        if self.loading_cache {
            return page.child(p.sub(tr("正在检查…")));
        }
        if let Some(c) = &self.cache {
            let mut summary = p.card();
            for (name, n) in [
                ("下载中", c.active_bytes),
                ("回收站", c.deleted_bytes),
                ("孤儿文件", c.orphan_bytes),
            ] {
                summary = summary.child(row().justify_between().child(tr(name)).child(heading(bytes(n))));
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
                    .child(button(cx, "trash", tr("清理回收站缓存"), |a, _, _| {
                        a.load_cache(Some(CacheKind::Deleted))
                    }))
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
                            move |_, _, _| reveal(&path),
                        )),
                );
            }
        }
        page
    }

    fn extension(&self, p: Pal, cx: &Cx) -> Div {
        let mut page = col().gap_3().flex_shrink_0().child(heading(tr("浏览器插件")));
        if self.browsers.is_empty() {
            page = page.child(p.sub(tr("没有找到 Chrome 或 Edge")));
        }
        for (i, b) in self.browsers.iter().enumerate() {
            let connected = self.ext_connected(b.key);
            let mut bar = row()
                .child(heading(b.name).flex_1())
                .child(p.sub(tr(if connected { "已连接" } else { "未连接" })))
                .child(button(
                    cx,
                    ("install", i),
                    tr(if b.store_url.is_some() {
                        "打开商店"
                    } else {
                        "安装插件"
                    }),
                    move |a, _, cx| a.install_extension(cx, i),
                ));
            let url = b.store_url.unwrap_or(b.page);
            bar = bar.child(button(cx, ("copy", i), tr("复制地址"), move |a, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(url.to_string()));
                a.toast(tr("地址已复制"), false);
            }));
            page = page.child(p.card().child(bar));
        }
        page = page.child(
            p.card()
                .child(
                    row()
                        .child(heading(tr("本机 API 配对码")).flex_1())
                        .child(primary(button(cx, "pair", tr("复制"), |a, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                a.engine.extension_api_token().to_string(),
                            ));
                            a.toast(tr("配对码已复制"), false);
                        }))),
                )
                .child(p.sub(tr("将上方配对码粘贴到扩展弹窗，点击“保存配对码”")))
                .child(p.sub(tr("阅读数据处理说明，勾选同意并点击“同意并启用”，确认权限"))),
        );
        let mut guide = p.card().child(heading(tr("安装步骤")));
        if let Some(g) = &self.ext_guide
            && let Some(b) = self.browsers.get(g.browser)
        {
            let linked = self.engine.browser_last_seen(b.key).is_some_and(|t| t >= g.since);
            guide = guide.child(p.sub(if linked {
                tr("安装成功，插件已连接")
            } else {
                tr("等待插件连接…")
            }));
            if b.store_url.is_some() {
                return page.child(
                    guide
                        .child(tr("在商店页面点击“添加至 Chrome”，并确认添加扩展程序"))
                        .child(tr("在浏览器工具栏的扩展菜单中打开 GaGaDown")),
                );
            }
            guide = guide.child(trf("在浏览器地址栏粘贴 {} 并回车", &[&b.page]));
        }
        page.child(
            guide
                .child(trf("在扩展页打开“{}”开关", &[&tr("开发人员模式")]))
                .child(trf("点击“{}”", &[&tr("加载解压缩的扩展")]))
                .child(p.sub(tr("复制下面的插件路径，粘贴到弹出窗口的地址栏，回车后点“选择文件夹”")))
                .child(button(cx, "folder", tr("打开插件文件夹"), |a, _, cx| {
                    a.install_extension(cx, usize::MAX)
                })),
        )
    }
}
