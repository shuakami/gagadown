use super::*;

const MODES: [(RemoveMode, &str, &str); 3] = [
    (RemoveMode::KeepFiles, "保留本地文件", ic::FOLDER_OPEN),
    (RemoveMode::TrashFiles, "将文件移到回收站", ic::TRASH),
    (RemoveMode::DeleteFiles, "永久删除文件", ic::FILE_X),
];

impl Desktop {
    pub(super) fn confirm_remove(&mut self, id: Uuid, w: &mut Window, cx: &mut Cx) {
        w.focus(&self.remove_focus, cx);
        self.removing = Some(id);
        self.remove_mode = RemoveMode::TrashFiles;
        self.anim.modal_open();
    }

    fn finish_removal(&mut self, id: Uuid, mode: RemoveMode, cx: &mut Cx) {
        if self.anim.modal_closing() || self.removing != Some(id) {
            return;
        }
        if self.page == Page::Downloads && self.views.len() == 1 && self.handoff_fails.is_empty() {
            self.anim.mark_welcome_transition();
        }
        self.remove(id, mode);
        self.anim.modal_close();
        self.refresh(cx);
    }

    pub(super) fn remove_key(&mut self, e: &gpui::KeyDownEvent, cx: &mut Cx) {
        if self.anim.modal_closing() {
            return;
        }
        match e.keystroke.key.as_str() {
            "escape" => self.anim.modal_close(),
            "up" | "down" => {
                let i = MODES
                    .iter()
                    .position(|&(m, _, _)| m == self.remove_mode)
                    .unwrap_or(0);
                let step = if e.keystroke.key == "down" {
                    1
                } else {
                    MODES.len() - 1
                };
                self.remove_mode = MODES[(i + step) % MODES.len()].0;
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn remove_choices(&self, p: Pal, cx: &Cx) -> Div {
        let dark = p.dark;
        let edge = rgba(if dark { 0xffffff04 } else { 0x00000004 });
        let mut list = col()
            .mt(px(17.))
            .rounded(px(10.))
            .border_1()
            .border_color(edge)
            .bg(rgb(if dark { 0x222222 } else { 0xfafafa }));
        for (i, (mode, label, glyph)) in MODES.into_iter().enumerate() {
            if i != 0 {
                list = list.child(div().mx(px(13.)).h(px(1.)).bg(edge));
            }
            let selected = self.remove_mode == mode;
            let danger = mode == RemoveMode::DeleteFiles;
            let accent = if danger {
                if dark { 0xff827a } else { 0xc23830 }
            } else {
                if dark { 0xe0e0e0 } else { 0x333333 }
            };
            let t = self
                .anim
                .animate_bool(anim::AnimKey::RemoveChoice(i), selected, 0.12);
            let edge = if dark { 0x505050 } else { 0xbcbcbc };
            let radio = row()
                .size(px(15.))
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(rgb(anim::blend_rgb(accent, edge, t)))
                .bg(anim::with_alpha(accent, t))
                .child(div().size(px(7. * t)).rounded_full().bg(rgb(if dark { 0x222222 } else { 0xffffff })));
            list = list.child(
                row()
                    .id(("rm-mode", i))
                    .cursor_pointer()
                    .mx(px(4.))
                    .my(px(3.))
                    .h(px(34.))
                    .px(px(9.))
                    .gap(px(10.))
                    .rounded(px(7.))
                    .text_size(px(13.5))
                    .hover(|d| d.bg(rgba(0x88888817)))
                    .child(icon(glyph, 17.).text_color(rgb(if danger { accent } else { p.weak })))
                    .child(
                        div()
                            .flex_1()
                            .when(danger, |d| d.text_color(rgb(accent)))
                            .child(tr(label)),
                    )
                    .child(radio)
                    .on_click(cx.listener(move |a, _, _, cx| {
                        cx.stop_propagation();
                        if !a.anim.modal_closing() {
                            a.remove_mode = mode;
                            cx.notify();
                        }
                    })),
            );
        }
        list
    }

    pub(super) fn remove_dialog(&self, id: Uuid, p: Pal, cx: &Cx) -> Div {
        let mock = self.mock_preview.as_ref().is_some_and(|m| m.id == id);
        let task = self.views.iter().find(|v| v.id == id);
        let name = task.map(|v| v.filename.clone()).unwrap_or_default();
        let record_only = mock || task.is_none_or(|v| v.file_missing);
        let mode = if record_only {
            RemoveMode::KeepFiles
        } else {
            self.remove_mode
        };
        let permanent = mode == RemoveMode::DeleteFiles;
        let (surface, text, muted, secondary, edge) = if !p.dark {
            (0xffffff, 0x1c1c1c, 0x686868, 0xf2f2f2, 0x00000004)
        } else {
            (0x1c1c1c, 0xf7f7f7, 0xa3a3a3, 0x262626, 0xffffff04)
        };
        let pill = |d: Stateful<Div>| {
            d.h(px(32.))
                .px(px(14.))
                .rounded_full()
                .bg(rgb(secondary))
                .text_color(rgb(text))
                .border_1()
                .border_color(rgba(edge))
        };
        let title = if record_only {
            "移除这条记录？"
        } else {
            "移除下载任务？"
        };
        let mut actions = row().mt(px(18.)).gap(px(8.));
        actions = actions.child(div().flex_1()).child(pill(button(
            cx,
            "rm-cancel",
            tr("取消"),
            |a, _, _| {
                if !a.anim.modal_closing() {
                    a.anim.modal_close();
                }
            },
        )));
        let label = match mode {
            RemoveMode::DeleteFiles => "永久删除",
            RemoveMode::KeepFiles => "移除记录",
            RemoveMode::TrashFiles => "移到回收站",
        };
        actions = actions.child(
            button(
                cx,
                if permanent { "rm-delete" } else { "rm-ok" },
                tr(label),
                move |a, _, cx| {
                    a.finish_removal(id, mode, cx);
                },
            )
            .h(px(32.))
            .px(px(14.))
            .rounded_full()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(if permanent { 0xffffff } else { surface }))
            .bg(rgb(if permanent { 0xc73b37 } else { text })),
        );
        col()
            .p(px(22.))
            .rounded(px(13.))
            .bg(rgb(surface))
            .border_1()
            .border_color(rgba(edge))
            .shadow_sm()
            .child(heading(tr(title)).text_size(px(16.)).text_color(rgb(text)))
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(14.))
                    .text_color(rgb(muted))
                    .truncate()
                    .child(name),
            )
            .when(!record_only, |d| d.child(self.remove_choices(p, cx)))
            .when(permanent, |d| {
                d.child(
                    div()
                        .mt_2()
                        .text_size(px(13.))
                        .text_color(rgb(muted))
                        .child(tr("文件不会移到回收站，此操作无法撤销。")),
                )
            })
            .child(actions)
    }
}
