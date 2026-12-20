use super::*;

impl Desktop {
    pub(super) fn error_dialog(&self, report: &ErrorReport, p: Pal, cx: &Cx) -> Div {
        let id = report.id;
        let copied = report.copied;
        let can_retry = self
            .views
            .iter()
            .any(|v| v.id == id && v.status == Status::Failed);
        let header = row()
            .gap(px(10.))
            .child(icon(ic::WARNING, 21.).text_color(rgb(p.red)))
            .child(heading(tr("无法完成下载")).text_size(px(17.)))
            .child(div().flex_1())
            .child(
                tool(cx, "close-report", ic::X, |a, _, cx| {
                    a.anim.modal_close();
                    cx.notify();
                })
                .rounded_full()
                .text_color(rgb(p.weak)),
            );
        let filename = row()
            .mt(px(15.))
            .gap(px(8.))
            .child(self.file_icon(id, &report.name, p, 20.))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(13.5))
                    .child(report.name.clone()),
            );
        let technical = button_content(
            cx,
            "technical",
            row().gap(px(4.)).child(tr("诊断详情")).child(icon(
                if report.expanded {
                    ic::CARET_DOWN
                } else {
                    ic::CARET_RIGHT
                },
                16.,
            )),
            |app, _, _| {
                if let Some(report) = &mut app.report {
                    report.expanded = !report.expanded;
                }
            },
        )
        .px_0()
        .bg(rgba(0))
        .text_color(rgb(p.weak));
        let secondary = |d: Stateful<Div>| d.h(px(32.)).px(px(14.)).rounded_full().bg(rgb(p.input));
        let copy = secondary(button_content(
            cx,
            "copy-report",
            row()
                .gap(px(5.))
                .child(
                    icon(if copied { ic::SUCCESS } else { ic::COPY }, 16.)
                        .text_color(rgb(if copied { p.green } else { p.weak })),
                )
                .child(tr(if copied {
                    "报告已复制"
                } else {
                    "复制报告"
                })),
            |a, _, cx| {
                if let Some(report) = &mut a.report {
                    cx.write_to_clipboard(ClipboardItem::new_string(report.text.clone()));
                    report.copied = true;
                }
            },
        ));
        let actions = row()
            .gap(px(8.))
            .mt(px(16.))
            .child(copy)
            .child(div().flex_1())
            .child(secondary(button(cx, "close", tr("关闭"), |a, _, _| {
                a.anim.modal_close()
            })))
            .when(can_retry, |d| {
                d.child(
                    primary(button(cx, "retry", tr("重试"), move |a, _, cx| {
                        if !a.anim.modal_closing()
                            && a.views
                                .iter()
                                .any(|v| v.id == id && v.status == Status::Failed)
                        {
                            a.anim.modal_close();
                            a.engine.resume(id);
                            a.refresh(cx);
                        }
                    }))
                    .rounded_full()
                    .h(px(32.))
                    .px(px(18.))
                    .bg(rgb(p.accent)),
                )
            });
        col()
            .p(px(22.))
            .rounded(px(16.))
            .bg(rgb(if p.dark { 0x202020 } else { 0xffffff }))
            .shadow(vec![tip_shadow(p)])
            .child(header)
            .child(filename)
            .child(
                p.sub(report.summary.clone())
                    .mt(px(7.))
                    .line_height(px(19.)),
            )
            .child(row().mt(px(6.)).child(technical))
            .when(report.expanded, |d| {
                d.child(
                    div()
                        .id("error-report-scroll")
                        .mt(px(6.))
                        .p_3()
                        .max_h(px(160.))
                        .overflow_y_scroll()
                        .rounded(px(9.))
                        .bg(anim::with_alpha(p.text, 0.035))
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .child(report.text.clone()),
                )
            })
            .child(actions)
    }
}
