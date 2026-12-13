use super::*;
use ui::{button, col, heading, row};

fn setting(label: &'static str, control: impl IntoElement) -> Div {
    row()
        .min_h(px(48.))
        .border_t_1()
        .border_color(rgba(0x88888825))
        .text_size(px(13.))
        .child(div().w(px(215.)).flex_shrink_0().child(tr(label)))
        .child(row().flex_1().justify_end().child(control))
}

impl Desktop {
    pub(super) fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.dirty = None;
        let previous = self.engine.settings();
        let requested_initial = self.draft.initial_connections;
        let result = self.engine.set_settings(self.draft.clone());
        self.draft = self.engine.settings();
        if let Err(e) = result {
            self.toast(e.to_string(), true);
            return;
        }
        if self.draft.initial_connections != requested_initial {
            // Recreate the field with the value capped by the engine.
            self.fields.remove("初始连接数");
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

    pub(super) fn languages(&self, p: Pal, cx: &Context<Self>) -> Div {
        let mut choices = row().flex_wrap();
        for (i, (value, label)) in lang_options().into_iter().enumerate() {
            choices = choices.child(
                button(cx, ("lang", i), label, move |app, _, cx| {
                    app.language_menu = false;
                    app.draft.language = value;
                    app.save_settings(cx);
                })
                .when(self.draft.language == value, |b| {
                    b.bg(rgb(p.tint)).text_color(rgb(p.accent))
                }),
            );
        }
        choices
    }

    fn edit(
        &mut self,
        p: Pal,
        cx: &mut Context<Self>,
        label: &'static str,
        value: String,
        apply: impl Fn(&mut Settings, &str) -> bool + 'static,
    ) -> Div {
        let field = self.fields.entry(label).or_insert_with(|| {
            let field = cx.new(|cx| TextInput::new(value, "", cx));
            cx.subscribe(&field, move |app, field, _: &input::Edited, cx| {
                let field = field.read(cx);
                if apply(&mut app.draft, &field.content) {
                    app.invalid_fields.remove(label);
                    app.dirty = Some(Instant::now());
                } else {
                    app.invalid_fields.insert(label);
                }
                cx.notify();
            })
            .detach();
            field
        });
        setting(
            label,
            p.field(field)
                .when(self.invalid_fields.contains(label), |d| {
                    d.border_color(rgb(p.red))
                }),
        )
    }

    fn pick_folder(&self, cache: bool) {
        let tx = self.tx.clone();
        let path = if cache {
            self.draft
                .cache_dir
                .as_ref()
                .unwrap_or(&self.draft.download_dir)
        } else {
            &self.draft.download_dir
        }
        .clone();
        self.rt.spawn(async move {
            if let Some(folder) = rfd::AsyncFileDialog::new()
                .set_directory(path)
                .pick_folder()
                .await
            {
                let _ = tx.send(Signal::Folder(cache, folder.path().into())).await;
            }
        });
    }

    pub(super) fn settings(&mut self, p: Pal, cx: &mut Context<Self>) -> Div {
        macro_rules! toggle {
            ($label:literal,$($key:ident).+) => {{
                let enabled=self.draft.$($key).+;
                setting($label,button(cx,$label,"",|a,_,cx|{
                    a.draft.$($key).+ = !a.draft.$($key).+;
                    a.save_settings(cx);
                }).rounded_full().w(px(34.)).h(px(20.)).p_0().relative().bg(rgb(if enabled{p.accent}else{p.weak})).child(div().absolute().left(px(if enabled{17.}else{3.})).size(px(14.)).rounded_full().bg(rgb(0xffffff))))
            }};
        }
        macro_rules! number {
            ($label:literal,$($key:ident).+,$min:expr,$max:expr,$unit:expr) => {{
                let value=(self.draft.$($key).+ as u64/$unit).to_string();
                self.edit(p,cx,$label,value,|settings,text|{
                    let Ok(n)=text.trim().parse::<u64>() else {return false};
                    if !($min..=$max).contains(&n){return false;}
                    settings.$($key).+ =(n*$unit) as _;
                    true
                })
            }};
        }
        let mut general = p
            .card()
            .gap_0()
            .py_1()
            .child(setting("语言", self.languages(p, cx)));
        #[cfg(windows)]
        {
            general = general
                .child(toggle!("开机自启", launch_at_login))
                .child(toggle!("开机时静默启动", start_minimized));
        }
        #[cfg(target_os = "linux")]
        {
            let mut choices = row();
            for (i, (backend, label)) in backend_options().into_iter().enumerate() {
                choices = choices.child(
                    button(cx, ("backend", i), label, move |app, _, cx| {
                        app.draft.display_backend = backend;
                        app.save_settings(cx);
                    })
                    .when(backend == self.draft.display_backend, |b| {
                        b.bg(rgb(p.tint)).text_color(rgb(p.accent))
                    }),
                );
            }
            general = general
                .child(setting("显示后端", choices))
                .child(p.sub(tr("Linux 使用的显示服务器，更改后自动重启生效")));
        }
        let mut downloads = p.card().gap_0().py_1();
        for (cache, label, dir) in [
            (false, "下载目录", Some(&self.draft.download_dir)),
            (true, "缓存目录", self.draft.cache_dir.as_ref()),
        ] {
            let path = dir
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| tr("默认").to_string());
            let mut controls = row()
                .flex_1()
                .child(p.sub(path).truncate().flex_1())
                .child(button(cx, label, tr("更改"), move |a, _, _| {
                    a.pick_folder(cache)
                }));
            if cache && dir.is_some() {
                controls = controls.child(button(cx, "reset-dir", tr("默认"), |app, _, cx| {
                    app.draft.cache_dir = None;
                    app.save_settings(cx);
                }));
            }
            downloads = downloads.child(setting(label, controls));
        }
        downloads = downloads
            .child(number!("同时下载任务", max_concurrent_tasks, 1, 64, 1))
            .child(number!("初始连接数", initial_connections, 1, 256, 1))
            .child(number!(
                "单任务最大连接数",
                max_connections_per_task,
                1,
                256,
                1
            ))
            .child(number!("全局最大连接数", max_connections_total, 1, 4096, 1))
            .child(number!("最小分段 (KB)", min_split_size, 64, 65536, 1024))
            .child(number!("限速 (KB/s)", speed_limit, 0, 10_000_000, 1024))
            .child(p.sub(tr("0 为不限")))
            .child(number!("分段重试次数", segment_retries, 0, 1000, 1))
            .child(number!("任务自动重试次数", task_auto_retries, 0, 100, 1));
        let mut modes = col().gap_1();
        for (i, mode) in ProxyMode::ALL.into_iter().enumerate() {
            modes = modes.child(
                button(cx, ("proxy", i), mode.label(), move |a, _, cx| {
                    a.draft.proxy.mode = mode;
                    a.save_settings(cx);
                })
                .when(self.draft.proxy.mode == mode, |b| {
                    b.bg(rgb(p.tint)).text_color(rgb(p.accent))
                }),
            );
        }
        let found = self.engine.detected_proxies();
        let network = p
            .card()
            .gap_0()
            .py_1()
            .child(setting("代理模式", modes))
            .child(self.edit(
                p,
                cx,
                "代理地址",
                self.draft.proxy.proxies.join(" "),
                |s, text| {
                    s.proxy.proxies = text.split_whitespace().map(str::to_owned).collect();
                    true
                },
            ))
            .child(p.sub(tr("多个代理地址用空格分隔")))
            .child(toggle!("自动探测本机代理", proxy.auto_detect))
            .child(toggle!("使用系统代理", proxy.use_system))
            .child(number!("直连等待 (ms)", proxy.hedge_delay_ms, 0, 30000, 1))
            .child(setting(
                "已发现代理",
                row()
                    .flex_1()
                    .child(p.sub(found.join(", ")).flex_1().truncate())
                    .child(button(
                        cx,
                        "detect",
                        if self.engine.is_detecting() {
                            tr("正在检查…")
                        } else {
                            tr("刷新")
                        },
                        |a, _, _| a.engine.detect_proxies(),
                    )),
            ))
            .child(self.edit(
                p,
                cx,
                "User-Agent",
                self.draft.user_agent.clone(),
                |s, text| {
                    s.user_agent = text.to_owned();
                    true
                },
            ));
        let browser = p
            .card()
            .gap_0()
            .py_1()
            .child(number!(
                "接管最小文件 (KB)",
                takeover_min_size,
                0,
                10_000_000,
                1024
            ))
            .child(number!("本地端口", api_port, 1024, 65535, 1))
            .child(p.sub(tr("重启后生效")));
        let cleanup = p
            .card()
            .gap_0()
            .py_1()
            .child(number!(
                "回收站保留 (天)",
                deleted_retention_days,
                0,
                3650,
                1
            ))
            .child(number!(
                "孤儿文件自动清理 (天)",
                orphan_auto_clean_days,
                0,
                3650,
                1
            ))
            .child(toggle!("完成后刷盘", sync_on_complete));
        let mut about = p.card().child(
            row()
                .child(heading(format!("GaGaDown   v{}", env!("CARGO_PKG_VERSION"))).flex_1())
                .child(button(cx, "check", self.update_label(), |app, _, _| {
                    app.start_update()
                })),
        );
        if let update::Stage::Failed(e) = &*self.update.lock() {
            about = about.child(p.sub(e.clone()).text_color(rgb(p.red)));
        }
        about = about.child(
            row()
                .flex_wrap()
                .child(button(cx, "data", tr("打开数据目录"), |a, _, _| {
                    open_path(a.engine.data_dir())
                }))
                .child(button(cx, "repo", "GitHub", |_, _, cx| {
                    cx.open_url("https://github.com/shuakami/gagadown")
                }))
                .child(button(cx, "privacy", tr("隐私政策"), |_, _, cx| {
                    cx.open_url(
                        "https://github.com/shuakami/gagadown/blob/main/docs/privacy-policy.md",
                    )
                })),
        );
        col()
            .gap_2()
            .max_w(px(760.))
            .child(heading(tr("设置")))
            .flex_shrink_0()
            .child(heading(tr("常规")).text_size(px(14.5)).mt_4())
            .child(general)
            .child(heading(tr("下载")).text_size(px(14.5)).mt_4())
            .child(downloads)
            .child(heading(tr("网络")).text_size(px(14.5)).mt_4())
            .child(network)
            .child(heading(tr("浏览器")).text_size(px(14.5)).mt_4())
            .child(browser)
            .child(heading(tr("清理")).text_size(px(14.5)).mt_4())
            .child(cleanup)
            .child(about)
            .child(button(cx, "quit", tr("退出"), |_, _, cx| cx.quit()))
    }
}
