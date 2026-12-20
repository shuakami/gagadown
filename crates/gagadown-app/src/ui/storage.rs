use super::*;

fn storage_page() -> Div {
    col()
        .w_full()
        .max_w(px(696.))
        .mx_auto()
        .pt(px(32.))
        .pb(px(48.))
        .flex_shrink_0()
}

fn title(label: &'static str) -> Div {
    heading(tr(label)).text_size(px(24.)).line_height(px(28.))
}

impl Desktop {
    pub(super) fn trash(&self, p: Pal, window: &Window, cx: &Cx) -> Div {
        const ROW: f32 = 62.;
        const GAP: f32 = 6.;
        const STRIDE: f32 = ROW + GAP;
        let mut page = storage_page().gap(px(GAP));
        let days = self.draft.deleted_retention_days;
        let note = if days == 0 {
            tr("已移除的下载记录会在这里显示。").to_owned()
        } else if days == 1 {
            tr("已移除的下载记录会保留一天。").to_owned()
        } else {
            trf("已移除的下载记录会保留 {} 天。", &[&days])
        };
        let mut header = row().h(px(30.)).child(title("回收站"));
        if self.deleted.is_empty() {
            let inset = (f32::from(window.viewport_size().height) * 0.24).clamp(50., 200.);
            return page.child(header).child(
                col()
                    .mt(px(inset))
                    .items_center()
                    .gap(px(8.))
                    .child(
                        row()
                            .size(px(62.))
                            .rounded(px(19.))
                            .justify_center()
                            .mb(px(9.))
                            .bg(rgb(p.panel))
                            .child(icon(ic::TRASH_NAV, 34.).text_color(rgb(p.weak))),
                    )
                    .child(heading(tr("回收站是空的")).text_size(px(17.)))
                    .child(p.sub(note).text_center().line_height(px(20.))),
            );
        }
        header = header
            .child(count_label(p, self.deleted.len()))
            .child(div().flex_1())
            .child(remove_button(
                cx,
                "empty",
                "清空回收站",
                RemoveTarget::Trash,
            ));
        page = page.child(header).child(p.sub(note).mb(px(15.)));
        let top = -f32::from(self.trash_scroll.offset().y) - 100.;
        let visible = visible_rows(
            self.deleted.len(),
            top,
            window.viewport_size().height.into(),
            STRIDE,
        );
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
                    .px(px(13.))
                    .gap(px(12.))
                    .rounded(px(10.))
                    .bg(rgb(p.panel))
                    .hover(|d| d.bg(rgb(p.tint)))
                    .child(self.file_icon(d.rec.id, &d.rec.filename, p, 28.))
                    .child(
                        row()
                            .flex_1()
                            .child(
                                col()
                                    .flex_1()
                                    .gap(px(3.))
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(d.rec.filename.clone()),
                                    )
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
                                        let signal = if engine.restore(id) {
                                            Signal::Refresh
                                        } else {
                                            Signal::RestoreFailed
                                        };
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
                                .bg(rgba(0))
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

    pub(super) fn cache_page(&self, p: Pal, window: &Window, cx: &Cx) -> Div {
        let mut page = storage_page().child(
            row().justify_between().child(title("缓存")).child(
                button_content(
                    cx,
                    "refresh",
                    row()
                        .gap(px(6.))
                        .child(icon(ic::ARROW_CLOCKWISE, 15.))
                        .child(tr(if self.loading_cache {
                            "正在检查…"
                        } else {
                            "刷新"
                        })),
                    |app, _, _| app.load_cache(None),
                )
                .bg(rgb(p.panel))
                .rounded(px(9.))
                .text_color(rgb(p.weak)),
            ),
        );
        if let Some(c) = &self.cache {
            let total = c
                .active_bytes
                .saturating_add(c.deleted_bytes)
                .saturating_add(c.orphan_bytes);
            let metric = |label, value| {
                col()
                    .flex_1()
                    .gap(px(5.))
                    .child(p.sub(tr(label)).text_size(px(12.5)))
                    .child(
                        heading(bytes(value))
                            .text_size(px(21.))
                            .line_height(px(27.)),
                    )
            };
            let mut summary = row().gap(px(24.)).child(metric("缓存占用", total));
            if let Some(n) = c.free_space {
                summary = summary.child(metric("磁盘剩余", n));
            }
            let mut usage = p
                .surface()
                .mt(px(23.))
                .px(px(20.))
                .py(px(19.))
                .child(summary);
            if total > 0 {
                let mut bar = row()
                    .gap_0()
                    .h(px(5.))
                    .rounded_full()
                    .mt(px(18.))
                    .overflow_hidden();
                for (amount, color) in [
                    (c.active_bytes, p.accent),
                    (c.deleted_bytes, p.weak),
                    (c.orphan_bytes, p.orange),
                ] {
                    if amount > 0 {
                        bar = bar.child(
                            div()
                                .h_full()
                                .w(relative(amount as f32 / total as f32))
                                .bg(rgb(color)),
                        );
                    }
                }
                usage = usage.child(bar);
            }
            page = page.child(usage);
            for (glyph, label, note, amount, color) in [
                (
                    ic::DOWNLOAD_SIMPLE,
                    "下载中",
                    "进行中和已暂停的下载",
                    c.active_bytes,
                    p.accent,
                ),
                (
                    ic::TRASH_NAV,
                    "回收站",
                    "为已移除的下载保留的临时文件",
                    c.deleted_bytes,
                    p.weak,
                ),
                (
                    ic::FILE,
                    "孤儿文件",
                    "没有关联下载任务的临时文件",
                    c.orphan_bytes,
                    p.orange,
                ),
            ] {
                page = page.child(
                    row()
                        .mt(px(22.))
                        .px(px(4.))
                        .gap(px(13.))
                        .child(
                            row()
                                .size(px(36.))
                                .rounded(px(10.))
                                .justify_center()
                                .bg(rgb(p.panel))
                                .child(icon(glyph, 21.).text_color(rgb(if amount > 0 {
                                    color
                                } else {
                                    p.weak
                                }))),
                        )
                        .child(
                            col()
                                .flex_1()
                                .gap(px(3.))
                                .child(div().font_weight(FontWeight::MEDIUM).child(tr(label)))
                                .child(p.sub(tr(note)).text_size(px(12.5)).line_height(px(18.))),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(13.))
                                .child(bytes(amount)),
                        ),
                );
            }
            let mut actions = row().mt(px(22.)).gap_2().flex_wrap();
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
            if !c.items.is_empty() {
                page = page.child(
                    heading(tr("缓存文件"))
                        .mt(px(30.))
                        .mb(px(12.))
                        .text_size(px(17.)),
                );
            }
            const ROW: f32 = 38.;
            // Allow for wrapping statistics and actions above the rows.
            let top = -f32::from(self.cache_scroll.offset().y);
            let viewport = f32::from(window.viewport_size().height);
            let visible = visible_rows(c.items.len(), top - 520., viewport + 520., ROW);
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
                        .px(px(10.))
                        .rounded(px(8.))
                        .gap(px(10.))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(p.tint)))
                        .text_size(px(12.))
                        .child(
                            div()
                                .w(px(92.))
                                .flex_shrink_0()
                                .text_color(rgb(color))
                                .child(tr(label)),
                        )
                        .child(
                            div()
                                .w(px(90.))
                                .flex_shrink_0()
                                .text_color(rgb(p.text))
                                .child(bytes(item.bytes)),
                        )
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
}
