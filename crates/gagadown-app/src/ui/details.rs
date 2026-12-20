use super::*;
use gpui::{PathBuilder, point};

fn time_label(ms: u64) -> String {
    if ms < 60_000 {
        if ms % 1000 == 0 {
            format!("{}s", ms / 1000)
        } else {
            format!("{:.1}s", ms as f64 / 1000.)
        }
    } else {
        format!("{}:{:02}", ms / 60_000, ms / 1000 % 60)
    }
}

struct FullValue(String, Pal);
impl Render for FullValue {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        tip_surface(self.1)
            .max_w(px(440.))
            .px_3()
            .py_2()
            .child(self.0.clone())
    }
}

fn location_label(path: &Path) -> String {
    let full = path.to_string_lossy();
    if full.chars().count() <= 34 {
        return full.into_owned();
    }
    let Some(name) = path.file_name() else {
        return full.into_owned();
    };
    let mut names = path.ancestors().filter_map(Path::file_name);
    names.next();
    let tail = names
        .next()
        .map(|p| Path::new(p).join(name))
        .filter(|p| p.to_string_lossy().chars().count() <= 30)
        .unwrap_or_else(|| name.into());
    tail.display().to_string()
}

fn resource(
    p: Pal,
    label: &'static str,
    name: String,
    full: String,
    server_region: Option<&str>,
    indicator: Div,
    action: impl Fn(&mut Desktop, &mut Cx) + 'static,
    cx: &Cx,
) -> Stateful<Div> {
    row()
        .id(label)
        .mx(px(-9.))
        .px(px(9.))
        .py(px(8.))
        .gap(px(10.))
        .rounded(px(8.))
        .cursor_pointer()
        .hover(move |d| d.bg(rgba(if p.dark { 0xffffff09 } else { 0x00000006 })))
        .active(|d| d.opacity(0.72))
        .child(
            col()
                .flex_1()
                .gap(px(3.))
                .child(p.sub(tr(label)).text_size(px(12.)).line_height(px(16.)))
                .child(
                    row()
                        .gap(px(7.))
                        .when_some(server_region, |row, region| {
                            let label = server::region_label(region);
                            let row = if let Some(image) = server::flag(region) {
                                row.child(
                                    div()
                                        .w(px(20.))
                                        .h(px(15.))
                                        .rounded(px(2.))
                                        .overflow_hidden()
                                        .flex_shrink_0()
                                        .child(gpui::img(image).size_full()),
                                )
                            } else {
                                row.child(icon(ic::GLOBE, 16.).text_color(rgb(p.weak)))
                            };
                            row.when(!label.is_empty(), |d| {
                                d.child(p.sub(label).text_size(px(12.)).flex_shrink_0())
                            })
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::MEDIUM)
                                .line_height(px(19.))
                                .truncate()
                                .child(name),
                        ),
                ),
        )
        .child(indicator)
        .tooltip(move |_, cx| cx.new(|_| FullValue(full.clone(), p)).into())
        .on_click(cx.listener(move |a, _, _, cx| action(a, cx)))
}

impl Desktop {
    pub(crate) fn confirm_detail(&mut self, id: Uuid, folder: bool, cx: &mut Cx) {
        let slot = folder as usize;
        let stamp = (id, Instant::now());
        self.detail_feedback[slot] = Some(stamp);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1250))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.detail_feedback[slot] == Some(stamp) {
                    app.detail_feedback[slot] = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn detail_icon(&self, id: Uuid, folder: bool, p: Pal) -> Div {
        let active = self.detail_feedback[folder as usize].is_some_and(|(task, _)| id == task);
        let t = self
            .anim
            .animate_bool(anim::AnimKey::DetailAction(id, folder), active, 0.15);
        ic::feedback(folder, p, t)
    }

    pub(super) fn detail(&self, v: &TaskView, p: Pal, cx: &Cx) -> Div {
        let ready = v.status == Status::Completed && !v.file_missing;
        let (state, color) = match v.status {
            Status::Completed if ready => (tr("已完成"), p.green),
            Status::Completed => (tr("文件已被移动或删除"), p.orange),
            Status::Paused => (tr("已暂停"), p.orange),
            Status::Failed => (tr("失败"), p.red),
            Status::Queued => (tr("排队中"), p.weak),
            Status::Running => (
                match v.phase {
                    Some(Phase::Connecting) => tr("连接中"),
                    Some(Phase::Finalizing) => tr("写入中"),
                    Some(Phase::Verifying) => tr("校验中"),
                    _ => tr("下载中"),
                },
                p.accent,
            ),
        };
        let filename = v.filename.clone();
        let title = row()
            .gap(px(12.))
            .py(px(6.))
            .flex_shrink_0()
            .child(self.file_icon(v.id, &v.filename, p, 36.))
            .child(
                col()
                    .flex_1()
                    .gap(px(4.))
                    .child(
                        div()
                            .id("detail-filename")
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(v.filename.clone())
                            .tooltip(move |_, cx| {
                                cx.new(|_| FullValue(filename.clone(), p)).into()
                            }),
                    )
                    .child(
                        row()
                            .gap(px(10.))
                            .line_height(px(16.))
                            .when_some(v.size, |d, n| {
                                d.child(p.sub(bytes(n)).text_size(px(12.)).flex_shrink_0())
                            })
                            .child(
                                p.sub(state)
                                    .text_size(px(12.))
                                    .text_color(rgb(if ready { p.weak } else { color }))
                                    .truncate(),
                            ),
                    ),
            );
        let running = v.status == Status::Running;
        let metric = |name: &'static str, value: String| {
            col()
                .flex_1()
                .gap(px(3.))
                .child(p.sub(tr(name)).text_size(px(12.)).line_height(px(17.)))
                .child(
                    div()
                        .text_size(px(18.))
                        .line_height(px(24.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(value),
                )
        };
        let rate = if running { v.speed } else { v.avg_speed };
        let elapsed = if running {
            v.transfer.last().map_or(0, |s| s[0])
        } else {
            (v.elapsed_secs * 1000.).round() as u64
        };
        let mut card = col()
            .px(px(20.))
            .pb(px(20.))
            .flex_shrink_0()
            .child(title)
            .child(div().h(px(19.)))
            .child(
                row()
                    .gap(px(16.))
                    .child(metric(
                        if running { "速度" } else { "平均速率" },
                        if rate > 0. { speed(rate) } else { "—".into() },
                    ))
                    .child(metric(
                        if running {
                            "传输时长"
                        } else {
                            "下载用时"
                        },
                        if elapsed > 0 {
                            time_label(elapsed)
                        } else {
                            "—".into()
                        },
                    )),
            );
        if v.transfer.len() >= 3 {
            card = card.child(transfer_chart(&v.transfer, p, cx));
        } else if running || v.status == Status::Paused {
            card = card.child(progress_bar(v, p, &self.anim, 4.).0.mt(px(14.)));
        }
        let id = v.id;
        let folder = v.path.as_deref().and_then(Path::parent).unwrap_or(&v.dir);
        let source = if v.host.is_empty() {
            v.url.clone()
        } else {
            v.host.clone()
        };
        let geo = self.geo.get(&v.host).and_then(Option::as_ref);
        let expanded = self.connection_details;
        card = card
            .child(div().h(px(16.)))
            .child(resource(
                p,
                "下载服务器",
                source,
                v.url.clone(),
                Some(geo.map_or("", |(_, cc)| cc.as_str())),
                self.detail_icon(id, false, p),
                move |a, cx| {
                    if let Some(v) = a.views.iter().find(|v| v.id == id).cloned() {
                        a.act(cx, &v, Act::CopyLink);
                        if !a.mock_preview.as_ref().is_some_and(|item| item.id == id) {
                            a.confirm_detail(id, false, cx);
                        }
                        cx.notify();
                    }
                },
                cx,
            ))
            .child(resource(
                p,
                "保存位置",
                location_label(folder),
                folder.display().to_string(),
                None,
                self.detail_icon(id, true, p),
                move |a, cx| {
                    if let Some(v) = a.views.iter().find(|v| v.id == id).cloned() {
                        if a.mock_preview.as_ref().is_some_and(|item| item.id == id) {
                            a.act(cx, &v, Act::Reveal);
                        } else if let Some(path) = &v.path
                            && !v.file_missing
                            && v.status == Status::Completed
                        {
                            a.reveal_detail(id, path, true);
                        } else {
                            let dir = v.path.as_deref().and_then(Path::parent).unwrap_or(&v.dir);
                            if !dir.as_os_str().is_empty() {
                                a.reveal_detail(id, dir, false);
                            }
                        }
                        cx.notify();
                    }
                },
                cx,
            ));
        card = card.child(
            row()
                .id("detail-connection")
                .h(px(36.))
                .gap(px(4.))
                .mx(px(-9.))
                .px(px(9.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(rgb(p.weak))
                .hover(move |d| d.text_color(rgb(p.text)))
                .child(tr("连接详情"))
                .child(icon(
                    if expanded {
                        ic::CARET_DOWN
                    } else {
                        ic::CARET_RIGHT
                    },
                    16.,
                ))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.connection_details = !app.connection_details;
                    cx.notify();
                })),
        );
        if expanded {
            let route = v.route.clone().unwrap_or_else(|| "—".into());
            let segments = if !v.ranges {
                tr("单连接").into()
            } else if v.splits > 0 {
                trf("{} 次切分", &[&v.splits])
            } else {
                tr("多连接").into()
            };
            let item = |label, value: String| {
                col()
                    .flex_1()
                    .gap(px(2.))
                    .child(p.sub(tr(label)).text_size(px(11.5)))
                    .child(
                        div()
                            .id(label)
                            .truncate()
                            .text_size(px(12.5))
                            .child(value.clone())
                            .tooltip(move |_, cx| cx.new(|_| FullValue(value.clone(), p)).into()),
                    )
            };
            card = card.child(
                col()
                    .gap(px(7.))
                    .pt(px(3.))
                    .pb(px(12.))
                    .child(
                        row().gap(px(10.)).child(item("线路", route)).child(item(
                            "响应时间",
                            v.route_latency_ms
                                .map_or_else(|| "—".into(), |n| format!("{n} ms")),
                        )),
                    )
                    .child(
                        row()
                            .gap(px(10.))
                            .child(item("分段", segments))
                            .child(item("添加于", when(v.created_at))),
                    )
                    .when_some(geo, |d, (ip, _)| d.child(item("IP", ip.clone()))),
            );
        }
        let action = |label, glyph, act| {
            let id = v.id;
            let content = row()
                .gap(px(6.))
                .justify_center()
                .child(icon(glyph, 14.))
                .child(tr(label));
            row()
                .id(format!("detail-{label}"))
                .flex_1()
                .h(px(32.))
                .rounded(px(8.))
                .justify_center()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .bg(rgba(if p.dark { 0xffffff0f } else { 0x00000009 }))
                .hover(move |d| d.bg(rgba(if p.dark { 0xffffff1a } else { 0x00000011 })))
                .active(|d| d.opacity(0.65))
                .child(content)
                .on_click(cx.listener(move |a, _, _, cx| {
                    if let Some(v) = a.views.iter().find(|v| v.id == id).cloned() {
                        a.act(cx, &v, act);
                        a.refresh(cx);
                    }
                }))
        };
        card = card.child(
            row()
                .mt(px(10.))
                .gap(px(8.))
                .when(ready, |d| {
                    d.child(action("打开文件", ic::ARROW_SQUARE_OUT, Act::Open))
                })
                .child(action("重新下载", ic::ARROW_CLOCKWISE, Act::Redownload)),
        );
        if v.error.is_some() {
            card = card.child(
                self.action_button(cx, v.id, "查看错误报告", Act::ErrorInfo)
                    .mt_2(),
            );
        }
        card
    }
}

fn transfer_chart(samples: &[[u64; 3]], p: Pal, cx: &Cx) -> Div {
    let ink = if p.dark { 0x969aff } else { 0x6066e8 };
    let gold = if p.dark { 0xe8b457 } else { 0xdaa11c };
    let elapsed = samples.last().unwrap()[0].max(1);
    let start = samples[0][2];
    let scale = samples
        .iter()
        .map(|s| s[1].max(s[2]))
        .max()
        .unwrap()
        .saturating_sub(start)
        .max(1);
    let points = samples.to_vec();
    let chart = gpui::canvas(
        |_, _, _| (),
        move |b, _, w, cx| {
            let left = b.left() + px(4.);
            let width = (b.size.width - px(8.)).max(px(1.));
            let floor = b.bottom() - px(4.);
            let height = b.size.height - px(12.);
            let pos = |i: usize, k: usize| {
                point(
                    left + width * (points[i][0] as f32 / elapsed as f32),
                    floor - height * (points[i][k].saturating_sub(start) as f32 / scale as f32),
                )
            };
            let grid = if p.dark { 0xffffff0a } else { 0x12162c09 };
            for frac in [0., 0.5, 1.] {
                w.paint_quad(gpui::fill(
                    Bounds::new(point(left, floor - height * frac), size(width, px(1.))),
                    rgba(grid),
                ));
            }
            let n = points.len();
            // A straight, constant-rate reference from the first to the last write.
            let from = pos(0, 2);
            let to = pos(n - 1, 2);
            let mut guide = PathBuilder::stroke(px(1.));
            let count = (f32::from(width) / 7.).ceil().max(1.);
            for dash in 0..count as usize {
                guide.move_to(from + (to - from) * (dash as f32 / count));
                guide.line_to(from + (to - from) * ((dash as f32 + 0.5) / count));
            }
            if let Ok(path) = guide.build() {
                w.paint_path(path, anim::with_alpha(ink, 0.55));
            }
            for (k, color) in [(1, gold), (2, ink)] {
                let mut line = PathBuilder::stroke(px(if k == 1 { 1.35 } else { 1.65 }));
                let mut area = PathBuilder::fill();
                line.move_to(pos(0, k));
                area.move_to(point(left, floor));
                area.line_to(pos(0, k));
                for i in 1..n {
                    let a = pos(i - 1, k);
                    let b = pos(i, k);
                    let mid = if i + 1 == n {
                        b
                    } else {
                        b + (pos(i + 1, k) - b) * 0.5
                    };
                    if i == 1 {
                        let first = a + (b - a) * 0.5;
                        line.line_to(first);
                        area.line_to(first);
                    }
                    line.curve_to(mid, b);
                    area.curve_to(mid, b);
                }
                area.line_to(point(left + width, floor));
                area.close();
                if let Ok(fill) = area.build() {
                    let alpha = if k == 1 {
                        0x15
                    } else if p.dark {
                        0x54
                    } else {
                        0x43
                    };
                    w.paint_path(
                        fill,
                        gpui::linear_gradient(
                            180.,
                            gpui::linear_color_stop(rgba((color << 8) | alpha), 0.),
                            gpui::linear_color_stop(rgba(color << 8), 1.),
                        ),
                    );
                }
                if let Ok(stroke) = line.build() {
                    w.paint_path(stroke, rgb(color));
                }
            }
            let mouse = w.mouse_position();
            if b.contains(&mouse) {
                let ratio = (f32::from(mouse.x - left) / f32::from(width)).clamp(0., 1.);
                let target = (ratio * elapsed as f32).round() as u64;
                let next = points.partition_point(|s| s[0] < target).min(n - 1);
                let i = if next > 0
                    && target.abs_diff(points[next - 1][0]) < target.abs_diff(points[next][0])
                {
                    next - 1
                } else {
                    next
                };
                let x = pos(i, 2).x;
                w.paint_quad(gpui::fill(
                    Bounds::new(point(x, floor - height), size(px(1.), height)),
                    anim::with_alpha(ink, 0.75),
                ));
                let [ms, received, written] = points[i];
                let line = |text: String, color| {
                    let run = gpui::TextRun {
                        len: text.len(),
                        font: w.text_style().font(),
                        color: rgb(color).into(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    w.text_system()
                        .shape_line(text.into(), px(11.5), &[run], None)
                };
                let lines = [
                    line(time_label(ms), p.weak),
                    line(format!("{}   {}", tr("接收"), bytes(received)), p.text),
                    line(format!("{}   {}", tr("写入"), bytes(written)), p.text),
                ];
                let tw = lines.iter().map(|l| l.width).max().unwrap_or_default() + px(20.);
                let tx = if x + px(10.) + tw <= b.right() {
                    x + px(10.)
                } else {
                    (x - px(10.) - tw).max(b.left())
                };
                let top = b.top() + px(11.);
                paint_tip(w, Bounds::new(point(tx, top), size(tw, px(68.))), p);
                for (j, shape) in lines.into_iter().enumerate() {
                    let _ = shape.paint(
                        point(tx + px(10.), top + px(7. + j as f32 * 18.)),
                        px(18.),
                        gpui::TextAlign::Left,
                        None,
                        w,
                        cx,
                    );
                }
            }
        },
    )
    .size_full();
    let tick = |ms| {
        p.sub(time_label(ms))
            .text_size(px(11.))
            .line_height(px(15.))
    };
    let legend = |color, label| {
        row()
            .gap(px(5.))
            .child(div().w(px(14.)).h(px(2.)).bg(rgb(color)))
            .child(p.sub(tr(label)).text_size(px(11.5)))
    };
    col()
        .mt(px(12.))
        .flex_shrink_0()
        .child(
            div()
                .id("detail-chart")
                .w_full()
                .h(px(108.))
                .on_hover(cx.listener(|_, _, _, cx| cx.notify()))
                .on_mouse_move(cx.listener(|_, _, _, cx| cx.notify()))
                .child(chart),
        )
        .child(
            row()
                .justify_between()
                .child(tick(0))
                .child(tick(elapsed / 2))
                .child(tick(elapsed)),
        )
        .child(
            row()
                .gap(px(15.))
                .mt(px(9.))
                .child(legend(gold, "接收"))
                .child(legend(ink, "写入"))
                .child(
                    row()
                        .gap(px(5.))
                        .child(
                            row().gap(px(2.)).children((0..3).map(|_| {
                                div().w(px(4.)).h(px(1.)).bg(anim::with_alpha(ink, 0.65))
                            })),
                        )
                        .child(p.sub(tr("平均进度")).text_size(px(11.5))),
                ),
        )
}
