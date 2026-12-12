use super::*;
#[cfg(target_os = "linux")]
use crate::ui::{button, col, row};

/// Each window gets its own render root. The model and Tokio engine live
/// independently of the windows, including while the app is in the tray.
struct Root {
    desktop: Entity<Desktop>,
    popup: Option<Uuid>,
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.desktop.update(cx, |app, cx| {
            let body = app.render(self.popup, window, cx);
            #[cfg(target_os = "linux")]
            if matches!(window.window_decorations(), gpui::Decorations::Client { .. }) {
                // Wayland compositors without server decorations need a draggable
                // area separate from the clickable controls.
                let key = self.popup;
                let drag = div()
                    .flex_1()
                    .pl_3()
                    .child("GaGaDown")
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.start_window_move());
                let title = row()
                    .h(px(38.))
                    .flex_shrink_0()
                    .child(drag)
                    .child(button(cx, "minimize", "−", |_, w, _| w.minimize_window()))
                    .child(button(cx, "zoom", "□", |_, w, _| w.zoom_window()))
                    .child(button(cx, "close-window", "×", move |app, w, cx| {
                        app.closing(key, w, cx);
                        w.remove_window();
                    }));
                let resize = div()
                    .absolute()
                    .bottom_0()
                    .right_0()
                    .size(px(12.))
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                        window.start_window_resize(gpui::ResizeEdge::BottomRight)
                    });
                let p = Pal::new(window, app.accent);
                return col()
                    .relative()
                    .size_full()
                    .bg(rgb(p.panel))
                    .text_color(rgb(p.text))
                    .child(title)
                    .child(div().flex_1().min_h_0().child(body))
                    .child(resize);
            }
            body
        })
    }
}

impl Desktop {
    fn closing(&mut self, popup: Option<Uuid>, window: &Window, cx: &mut Context<Self>) {
        if let Some(key) = popup {
            self.dismiss_popup(key);
        } else {
            self.bounds = Some(window.window_bounds());
            self.main = None;
            if self.dirty.is_some() {
                self.save_settings(cx);
            }
            if self.tray.is_none() {
                cx.quit();
            }
        }
    }

    pub(super) fn show_main(&mut self, cx: &mut Context<Self>) {
        if self.opening {
            return;
        }
        if let Some(handle) = self.main {
            if handle.update(cx, |_, window, _| window.activate_window()).is_ok() {
                return;
            }
        }
        self.opening = true;
        self.open(None, cx);
    }

    fn open(&mut self, popup: Option<Uuid>, cx: &mut Context<Self>) {
        let main = popup.is_none();
        let bounds = if main {
            self.bounds
                .unwrap_or_else(|| WindowBounds::Windowed(Bounds::centered(None, size(px(1020.), px(690.)), cx)))
        } else {
            let mut rect = Bounds::centered(None, size(px(540.), px(252.)), cx);
            let offset = px((self.popups.len().saturating_sub(1) % 6) as f32 * 24.);
            rect.origin.x += offset;
            rect.origin.y += offset;
            WindowBounds::Windowed(rect)
        };
        let options = WindowOptions {
            window_bounds: Some(bounds),
            window_decorations: Some(gpui::WindowDecorations::Server),
            window_min_size: Some(if main {
                size(px(760.), px(490.))
            } else {
                size(px(510.), px(235.))
            }),
            // GPUI's PopUp style sets WS_EX_TOPMOST on Windows.
            kind: gpui::WindowKind::Normal,
            focus: main,
            titlebar: Some(TitlebarOptions {
                title: Some("GaGaDown".into()),
                ..Default::default()
            }),
            app_id: Some(update::APP_ID.into()),
            icon: image::RgbaImage::from_raw(256, 256, ICON.to_vec()).map(Arc::new),
            ..Default::default()
        };
        let desktop = cx.entity();
        let opening = cx.open_window(options, move |window, cx| {
            let handle = window.window_handle();
            desktop.update(cx, |app, cx| {
                if let Some(key) = popup {
                    if let Some(pop) = app.popups.iter_mut().find(|p| p.key == key) {
                        pop.window = Some(handle);
                    } else {
                        window.remove_window();
                    }
                } else {
                    app.main = Some(handle);
                    app.opening = false;
                    if app.page == Page::Downloads {
                        window.focus(&app.input.focus_handle(cx), cx);
                    }
                }
                app.refresh(cx);
            });
            let closing = desktop.clone();
            window.on_window_should_close(cx, move |window, cx| {
                closing.update(cx, |app, cx| app.closing(popup, window, cx));
                true
            });
            cx.new(|cx| {
                cx.observe(&desktop, |_, _, cx| cx.notify()).detach();
                Root { desktop, popup }
            })
        });
        cx.spawn(async move |this, cx| {
            if let Err(error) = opening.await {
                let _ = this.update(cx, |app, cx| {
                    tracing::error!(target:"gagadown_ui","Window creation failed: {error}");
                    if let Some(key) = popup {
                        app.dismiss_popup(key);
                        app.show_main(cx);
                    } else {
                        app.opening = false;
                        rfd::MessageDialog::new()
                            .set_title("GaGaDown")
                            .set_description(error.to_string())
                            .show();
                        cx.quit();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn dismiss_popup(&mut self, key: Uuid) {
        if let Some(i) = self.popups.iter().position(|p| p.key == key) {
            let pop = self.popups.remove(i);
            if pop.task.is_none() && pop.error.is_none() {
                self.dismissed.insert(key);
            }
        }
    }

    pub(super) fn cancel_popup(&mut self, key: Uuid) {
        // Binding can finish between rendering the pending button and clicking it.
        if let Some(pop) = self.popups.iter().find(|pop| pop.key == key)
            && !pop.existed
            && pop.error.is_none()
        {
            if let Some(id) = pop.task {
                if !self.views.iter().any(|v| v.id == id && v.status == Status::Completed) {
                    self.remove(id, RemoveMode::DeleteFiles);
                }
            } else {
                self.cancelled.insert(key);
            }
        }
        self.dismiss_popup(key);
    }

    fn close_popup(&mut self, key: Uuid, cx: &mut App) {
        if let Some(i) = self.popups.iter().position(|p| p.key == key) {
            if let Some(handle) = self.popups.remove(i).window {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
        }
    }

    pub(super) fn close_missing_popups(&mut self, cx: &mut App) {
        let missing: Vec<_> = self
            .popups
            .iter()
            .filter(|p| p.task.is_some_and(|id| !self.views.iter().any(|v| v.id == id)))
            .map(|p| p.key)
            .collect();
        for key in missing {
            self.close_popup(key, cx);
        }
    }

    pub(super) fn popup_events(&mut self, cx: &mut Context<Self>) {
        for event in self.engine.take_popups() {
            match event {
                PopupEvent::Pending {
                    key,
                    filename,
                    size,
                    host,
                } => {
                    if !self.popups.iter().any(|p| p.key == key) {
                        self.popups.push(Pop {
                            key,
                            task: None,
                            existed: false,
                            name: filename,
                            size,
                            host,
                            window: None,
                            error: None,
                        });
                        self.open(Some(key), cx);
                    }
                }
                PopupEvent::Bound { key, id, existed } => {
                    if self.dismissed.remove(&key) {
                        // Closing a window only hides it. Explicit cancellation
                        // may remove a newly created task, never a duplicate.
                        if self.cancelled.remove(&key) && !existed {
                            self.remove(id, RemoveMode::DeleteFiles);
                        }
                    } else if let Some(p) = self.popups.iter_mut().find(|p| p.key == key) {
                        p.task = Some(id);
                        p.existed = existed;
                    } else if !self.popups.iter().any(|p| p.task == Some(id)) {
                        self.popups.push(Pop {
                            key,
                            task: Some(id),
                            existed,
                            name: String::new(),
                            size: None,
                            host: String::new(),
                            window: None,
                            error: None,
                        });
                        self.open(Some(key), cx);
                    }
                }
                PopupEvent::Failed { key, reason } => {
                    self.dismissed.remove(&key);
                    self.cancelled.remove(&key);
                    if let Some(p) = self.popups.iter_mut().find(|p| p.key == key) {
                        p.error = Some(reason.clone());
                        self.handoff_fails.insert(
                            0,
                            Handoff {
                                at: now_secs(),
                                name: p.name.clone(),
                                reason,
                            },
                        );
                        self.handoff_fails.truncate(50);
                    }
                }
                PopupEvent::Dropped { key } => {
                    self.dismissed.remove(&key);
                    self.cancelled.remove(&key);
                    self.close_popup(key, cx);
                }
            }
        }
    }
}
