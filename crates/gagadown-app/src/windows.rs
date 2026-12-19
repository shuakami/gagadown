use super::*;
/// Each window gets its own render root. The model and Tokio engine live
/// independently of the windows, including while the app is in the tray.
struct Root {
    desktop: Entity<Desktop>,
    popup: Option<Uuid>,
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.desktop
            .update(cx, |app, cx| app.render(self.popup, window, cx))
    }
}

// HWND_TOP alone can leave a background process behind the foreground app.
// Cross into the topmost band and immediately leave it without activating.
#[cfg(windows)]
fn raise_popup_once(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(raw) = handle.as_raw() else {
        return;
    };
    for after in [HWND_TOPMOST, HWND_NOTOPMOST] {
        // SAFETY: the borrowed HWND belongs to this live GPUI window.
        let ok = unsafe {
            SetWindowPos(
                raw.hwnd.get() as _,
                after,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            )
        };
        if ok == 0 {
            tracing::warn!(
                "Could not change download window order: {}",
                std::io::Error::last_os_error()
            );
        }
    }
}

impl Desktop {
    pub(super) fn closing(&mut self, popup: Option<Uuid>, window: &Window, cx: &mut Context<Self>) {
        if let Some(key) = popup {
            self.dismiss_popup(key);
        } else {
            self.bounds = Some(window.window_bounds());
            self.main = None;
            self.remove_menu = None;
            self.task_menu = None;
            self.finish_number(true, cx);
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
            if handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
            {
                return;
            }
        }
        self.opening = true;
        self.open(None, cx);
    }

    fn open(&mut self, popup: Option<Uuid>, cx: &mut Context<Self>) {
        let main = popup.is_none();
        let bounds = if main {
            self.bounds.unwrap_or_else(|| {
                WindowBounds::Windowed(Bounds::centered(None, size(px(1120.), px(720.)), cx))
            })
        } else {
            let mut rect = Bounds::centered(None, size(px(440.), px(196.)), cx);
            let offset = px((self.popups.len().saturating_sub(1) % 6) as f32 * 24.);
            rect.origin.x += offset;
            rect.origin.y += offset;
            WindowBounds::Windowed(rect)
        };
        static WINDOW_ICON: std::sync::LazyLock<Option<Arc<image::RgbaImage>>> =
            std::sync::LazyLock::new(|| image::RgbaImage::from_raw(256, 256, ICON.to_vec()).map(Arc::new));
        let options = WindowOptions {
            window_bounds: Some(bounds),
            window_min_size: Some(if main {
                size(px(760.), px(490.))
            } else {
                size(px(440.), px(196.))
            }),
            // GPUI's PopUp style sets WS_EX_TOPMOST on Windows.
            kind: gpui::WindowKind::Normal,
            focus: main,
            window_decorations: Some(gpui::WindowDecorations::Client),
            titlebar: Some(TitlebarOptions {
                appears_transparent: true,
                title: Some("GaGaDown".into()),
                ..Default::default()
            }),
            app_id: Some(update::APP_ID.into()),
            icon: WINDOW_ICON.clone(),
            ..Default::default()
        };
        let desktop = cx.entity();
        let opening = cx.open_window(options, move |window, cx| {
            let handle = window.window_handle();
            desktop.update(cx, |app, cx| {
                if let Some(key) = popup {
                    if let Some(pop) = app.popups.iter_mut().find(|p| p.key == key) {
                        pop.window = Some(handle);
                        #[cfg(windows)]
                        raise_popup_once(window);
                    } else {
                        window.remove_window();
                    }
                } else {
                    app.main = Some(handle);
                    cx.observe_window_activation(window, |app, w, cx| {
                        if !w.is_window_active() && app.task_menu.take().is_some() {
                            cx.notify();
                        }
                    })
                    .detach();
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
        self.anim.drop_popup(key);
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
                if !self
                    .views
                    .iter()
                    .any(|v| v.id == id && v.status == Status::Completed)
                {
                    self.remove(id, RemoveMode::DeleteFiles);
                }
            } else {
                self.cancelled.insert(key);
            }
        }
        self.dismiss_popup(key);
    }

    fn close_popup(&mut self, key: Uuid, cx: &mut App) {
        self.anim.drop_popup(key);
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
            .filter(|p| {
                p.task
                    .is_some_and(|id| !self.views.iter().any(|v| v.id == id))
            })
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
                        self.anim.mark_popup_pending(key);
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
