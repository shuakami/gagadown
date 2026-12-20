use super::*;

impl Desktop {
    pub(super) fn extension(&self, p: Pal, cx: &Cx) -> Div {
        let mut page = col()
            .w_full()
            .max_w(px(696.))
            .mx_auto()
            .pt(px(32.))
            .pb(px(32.))
            .flex_shrink_0()
            .child(
                heading(tr("浏览器插件"))
                    .text_size(px(24.))
                    .line_height(px(28.)),
            );
        let Some(browser) = self.browsers.get(self.browser_tab) else {
            return page.child(p.sub(tr("没有找到 Chrome 或 Edge")).mt_4());
        };
        let mut tabs = row().mt(px(21.)).gap(px(4.));
        for (i, b) in self.browsers.iter().enumerate() {
            let active = i == self.browser_tab;
            let t = self
                .anim
                .animate_bool(anim::AnimKey::ExtTab(i), active, 0.14);
            tabs = tabs.child(
                row()
                    .id(("tab", i))
                    .cursor_pointer()
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(9.))
                    .gap(px(8.))
                    .text_size(px(13.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(anim::blend_rgb(p.text, p.weak, t)))
                    .bg(anim::with_alpha(
                        p.text,
                        t * if p.dark { 0.08 } else { 0.05 },
                    ))
                    .when(!active, |d| d.hover(move |s| s.bg(rgb(p.panel))))
                    .child(browser_logo(b, 18.))
                    .child(b.name)
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.browser_tab = i;
                        cx.notify();
                    })),
            );
        }
        let i = self.browser_tab;
        let linked = self.ext_connected(browser.key);
        let waiting = self.ext_guide.as_ref().is_some_and(|g| {
            g.browser == i
                && !self
                    .engine
                    .browser_last_seen(browser.key)
                    .is_some_and(|t| t >= g.since)
        });
        let status = if linked {
            "已连接"
        } else if waiting {
            "等待插件连接…"
        } else {
            "未连接"
        };
        let store = browser.store_url.is_some();
        let url = browser.store_url.unwrap_or(browser.page);
        let action = |id, label, glyph, run: fn(&mut Desktop, &mut Cx)| {
            button_content(
                cx,
                id,
                row().gap(px(6.)).child(icon(glyph, 16.)).child(tr(label)),
                move |app, _, cx| run(app, cx),
            )
            .bg(rgb(p.input))
            .h(px(31.))
            .rounded(px(9.))
        };
        let surface = || p.surface().px(px(18.));
        let info = |title, note, ok| {
            col()
                .flex_1()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr(title)),
                )
                .child(
                    p.sub(tr(note))
                        .line_height(px(18.))
                        .text_size(px(12.5))
                        .when(ok, |d| d.text_color(rgb(p.green))),
                )
        };
        let connect = surface()
            .mt(px(16.))
            .child(
                row()
                    .py(px(15.))
                    .child(info("浏览器连接", status, linked))
                    .child(
                        button(
                            cx,
                            "install",
                            tr(if store {
                                "打开商店"
                            } else {
                                "安装插件"
                            }),
                            move |a, _, cx| a.install_extension(cx, i),
                        )
                        .h(px(31.))
                        .rounded(px(9.))
                        .bg(rgb(p.input)),
                    ),
            )
            .child(div().h(px(1.)).bg(rgb(p.line)))
            .child(
                row()
                    .py(px(15.))
                    .child(info("配对码", "仅在 GaGaDown 浏览器插件中使用", false))
                    .child(action("pair", "复制配对码", ic::COPY, |a, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            a.engine.extension_api_token().to_string(),
                        ));
                        a.toast(tr("配对码已复制"), false);
                    })),
            );
        page = page.child(tabs).child(connect).child(
            row()
                .mt(px(25.))
                .mb(px(13.))
                .justify_between()
                .child(heading(tr("安装步骤")).text_size(px(17.)))
                .child(
                    button_content(
                        cx,
                        "copy-url",
                        row()
                            .gap(px(5.))
                            .child(icon(ic::LINK, 16.))
                            .child(tr("复制地址")),
                        move |a, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(url.to_string()));
                            a.toast(tr("地址已复制"), false);
                        },
                    )
                    .bg(rgba(0))
                    .px_0()
                    .text_color(rgb(p.weak)),
                ),
        );
        let mut steps = if store {
            vec![
                tr("在商店页面点击“添加至 Chrome”，并确认添加扩展程序").to_string(),
                tr("在浏览器工具栏的扩展菜单中打开 GaGaDown").to_string(),
            ]
        } else {
            vec![
                trf("在浏览器地址栏粘贴 {} 并回车", &[&browser.page]),
                trf("在扩展页打开“{}”开关", &[&tr("开发人员模式")]),
                trf("点击“{}”", &[&tr("加载解压缩的扩展")]),
                tr("打开插件文件夹，把复制的路径粘贴到地址栏，按回车并选择文件夹。").into(),
            ]
        };
        steps.extend([
            tr("复制配对码，粘贴到插件弹窗并点击“保存配对码”。").to_string(),
            tr("阅读数据处理说明，勾选同意并点击“同意并启用”，确认权限").to_string(),
        ]);
        let mut guide = surface().py(px(16.)).gap(px(14.));
        for (i, step) in steps.into_iter().enumerate() {
            let number = row()
                .size(px(22.))
                .flex_shrink_0()
                .justify_center()
                .rounded_full()
                .bg(rgba(if p.dark { 0xffffff10 } else { 0x0000000b }))
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.weak))
                .line_height(px(22.))
                .child((i + 1).to_string());
            let body = col()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .text_size(px(13.5))
                .line_height(px(22.))
                .child(step)
                .when(!store && i == 3, |d| {
                    d.child(row().child(action(
                        "folder",
                        "打开插件文件夹",
                        ic::FOLDER_OPEN,
                        |a, cx| a.install_extension(cx, usize::MAX),
                    )))
                });
            guide = guide.child(row().items_start().gap(px(12.)).child(number).child(body));
        }
        page.child(guide)
    }
}
