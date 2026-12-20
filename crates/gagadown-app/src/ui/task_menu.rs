use super::*;

use super::menu::{PADDING, ROW_HEIGHT, SEPARATOR, menu_motion};

pub(crate) struct TaskMenu {
    pub(super) id: Uuid,
    position: gpui::Point<gpui::Pixels>,
    focus: gpui::FocusHandle,
    opened: Option<Instant>,
    status: Status,
    missing: bool,
    items: Vec<Item>,
    selected: Option<usize>,
}

#[derive(Clone, Copy)]
enum Command {
    Task(Act),
    CopyPath,
    Details,
    Remove,
}

#[derive(Clone, Copy)]
struct Item {
    command: Command,
    label: &'static str,
    glyph: ic::Icon,
    divider: bool,
}

// Share the status rules with the inline buttons. Chained iterators avoid
// allocating a Vec for every download on every frame.
pub(super) fn quick_actions(v: &TaskView) -> impl Iterator<Item = (&'static str, Act)> {
    let first = match v.status {
        Status::Running | Status::Queued => ("暂停", Act::Pause),
        Status::Paused => ("继续", Act::Resume),
        Status::Failed => ("重试", Act::Resume),
        Status::Completed if v.file_missing => ("重新下载", Act::Redownload),
        Status::Completed => ("打开", Act::Open),
    };
    std::iter::once(first)
        .chain(matches!(first.1, Act::Open).then_some(("打开所在文件夹", Act::Reveal)))
        .chain(v.error.is_some().then_some(("错误详情", Act::ErrorInfo)))
}

fn items(v: &TaskView) -> Vec<Item> {
    let mut items = Vec::with_capacity(8);
    for (label, act) in quick_actions(v) {
        let glyph = match act {
            Act::Open => ic::ARROW_SQUARE_OUT,
            Act::Reveal => ic::FOLDER_OPEN,
            Act::Pause => ic::PAUSE,
            Act::Resume if v.status == Status::Paused => ic::PLAY,
            Act::Resume | Act::Redownload => ic::ARROW_CLOCKWISE,
            Act::ErrorInfo => ic::INFO,
            Act::CopyLink => ic::LINK,
        };
        items.push(Item {
            command: Command::Task(act),
            label: if matches!(act, Act::Open) {
                "打开文件"
            } else {
                label
            },
            glyph,
            divider: false,
        });
    }
    items.push(Item {
        command: Command::Task(Act::CopyLink),
        label: "复制链接",
        glyph: ic::LINK,
        divider: true,
    });
    if v.status == Status::Completed && !v.file_missing && v.path.is_some() {
        items.push(Item {
            command: Command::CopyPath,
            label: "复制路径",
            glyph: ic::COPY,
            divider: false,
        });
    }
    items.push(Item {
        command: Command::Details,
        label: "查看详情",
        glyph: ic::INFO,
        divider: false,
    });
    if v.status == Status::Completed && !v.file_missing {
        items.push(Item {
            command: Command::Task(Act::Redownload),
            label: "重新下载",
            glyph: ic::ARROW_CLOCKWISE,
            divider: false,
        });
    }
    items.push(Item {
        command: Command::Remove,
        label: "移除任务…",
        glyph: ic::TRASH,
        divider: true,
    });
    items
}

impl TaskMenu {
    pub(crate) fn is_current(&self, views: &[Arc<TaskView>]) -> bool {
        views
            .iter()
            .any(|v| v.id == self.id && v.status == self.status && v.file_missing == self.missing)
    }
}

impl Desktop {
    pub(super) fn open_task_menu(
        &mut self,
        id: Uuid,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let Some(v) = self.views.iter().find(|v| v.id == id) else {
            return;
        };
        self.remove_menu = None;
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        self.task_menu = Some(TaskMenu {
            id,
            position,
            focus,
            opened: menu_motion(cx).then(Instant::now),
            status: v.status,
            missing: v.file_missing,
            items: items(v),
            selected: None,
        });
        cx.notify();
    }

    fn run_menu_item(&mut self, command: Command, w: &mut Window, cx: &mut Cx) {
        let Some(menu) = self.task_menu.take() else {
            return;
        };
        cx.notify();
        let id = menu.id;
        let Some(v) = self.views.iter().find(|v| v.id == id) else {
            return;
        };
        match command {
            Command::Details => self.select(id),
            Command::CopyPath => {
                if let Some(path) = &v.path {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        path.to_string_lossy().into_owned(),
                    ));
                    self.toast(tr("路径已复制"), false);
                }
            }
            Command::Remove => self.confirm_remove(id, w, cx),
            Command::Task(act) => {
                self.act(cx, &v.clone(), act);
                if matches!(act, Act::Pause | Act::Resume | Act::Redownload) {
                    self.refresh(cx);
                }
            }
        }
    }

    fn menu_key(&mut self, e: &gpui::KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let Some(menu) = self.task_menu.as_mut() else {
            return;
        };
        menu.opened = None;
        let n = menu.items.len();
        let mods = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        cx.stop_propagation();
        if mods.control && !mods.alt && !mods.platform && key == "c" {
            if let Some(&item) = menu.items.iter().find(|item| match item.command {
                Command::Task(Act::CopyLink) => !mods.shift,
                Command::CopyPath => mods.shift,
                _ => false,
            }) {
                self.run_menu_item(item.command, w, cx);
            }
            return;
        }
        if mods.modified() {
            return;
        }
        match key {
            "up" => menu.selected = Some((menu.selected.unwrap_or(0) + n - 1) % n),
            "down" => menu.selected = Some((menu.selected.unwrap_or(n - 1) + 1) % n),
            "home" => menu.selected = Some(0),
            "end" => menu.selected = Some(n - 1),
            "enter" if !e.is_held => {
                let cmd = menu.items[menu.selected.unwrap_or(0)].command;
                return self.run_menu_item(cmd, w, cx);
            }
            "delete" if !e.is_held => return self.run_menu_item(Command::Remove, w, cx),
            "escape" | "tab" => self.task_menu = None,
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn task_menu(
        &self,
        menu: &TaskMenu,
        p: Pal,
        window: &mut Window,
        cx: &Cx,
    ) -> impl IntoElement + use<> {
        let style = MenuStyle::new(p);
        let width = if tr("打开").is_ascii() { 224. } else { 204. };
        let t = MenuStyle::progress(menu.opened, window);
        let mut list = style
            .panel("task-menu", width, t, Some(menu.position))
            .track_focus(&menu.focus)
            .on_mouse_down_out(cx.listener(|app, e: &gpui::MouseDownEvent, _, cx| {
                if e.button == gpui::MouseButton::Left {
                    cx.stop_propagation();
                }
                app.task_menu = None;
                cx.notify();
            }))
            .on_key_down(cx.listener(Self::menu_key))
            .on_mouse_move(cx.listener(|app, _, _, cx| {
                if app
                    .task_menu
                    .as_mut()
                    .and_then(|m| m.selected.take())
                    .is_some()
                {
                    cx.notify();
                }
            }));
        for (index, &item) in menu.items.iter().enumerate() {
            if item.divider {
                list = list.child(style.divider());
            }
            let remove = matches!(item.command, Command::Remove);
            let keys = match item.command {
                Command::Task(Act::CopyLink) => "Ctrl+C",
                Command::CopyPath => "Ctrl+Shift+C",
                Command::Remove => "Del",
                _ => "",
            };
            list = list.child(
                style
                    .item(
                        ("task-menu-item", index),
                        remove,
                        menu.selected.map(|i| i == index),
                    )
                    .child(icon(item.glyph, 16.).text_color(rgb(if remove {
                        style.danger
                    } else {
                        style.glyph
                    })))
                    .child(div().flex_1().child(tr(item.label)))
                    .when(!keys.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(style.hint))
                                .child(keys),
                        )
                    })
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.run_menu_item(item.command, w, cx);
                    })),
            );
        }
        let height = PADDING * 2. + ROW_HEIGHT * menu.items.len() as f32 + SEPARATOR * 2.;
        let right = menu.position.x + px(width + 8.) > window.viewport_size().width;
        let up = menu.position.y + px(height + 8.) > window.viewport_size().height;
        let anchor = match (right, up) {
            (true, true) => gpui::Anchor::BottomRight,
            (false, true) => gpui::Anchor::BottomLeft,
            (true, false) => gpui::Anchor::TopRight,
            (false, false) => gpui::Anchor::TopLeft,
        };
        gpui::deferred(
            gpui::anchored()
                .anchor(anchor)
                .position(menu.position)
                .offset(gpui::point(px(if right { -2. } else { 2. }), px(0.)))
                .snap_to_window_with_margin(px(8.))
                .child(list),
        )
        .priority(3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_matches_task_state_and_available_file() {
        let preview = MockDownloadPreview {
            id: Uuid::nil(),
            label: "test".into(),
            started: Instant::now(),
            paused_at: None,
            paused_duration: Duration::ZERO,
            created_at: 0,
        };
        let mut task = preview.view(Instant::now());
        task.status = Status::Running;
        assert!(matches!(items(&task)[0].command, Command::Task(Act::Pause)));
        task.status = Status::Paused;
        assert!(matches!(
            items(&task)[0].command,
            Command::Task(Act::Resume)
        ));
        task.status = Status::Completed;
        task.path = Some("demo.zip".into());
        let ready = items(&task);
        assert!(matches!(ready[0].command, Command::Task(Act::Open)));
        assert!(ready.iter().any(|i| matches!(i.command, Command::CopyPath)));
        task.file_missing = true;
        let missing = items(&task);
        assert!(matches!(missing[0].command, Command::Task(Act::Redownload)));
        assert!(!missing.iter().any(|i| matches!(
            i.command,
            Command::CopyPath | Command::Task(Act::Open | Act::Reveal)
        )));
    }

    #[test]
    fn visible_rows_include_viewport_after_scroll_or_filter() {
        assert!(visible_rows(85, 1200., 720., TASK_HEIGHT).len() < 25);
        for count in [0, 1, 20, 85, 1000] {
            for top in [-300., 0., 55., 1200., 5000.] {
                let visible = visible_rows(count, top, 720., TASK_HEIGHT);
                assert!(visible.start <= visible.end && visible.end <= count);
                for i in 0..count {
                    let y = i as f32 * TASK_HEIGHT - top;
                    if y < 720. && y + TASK_HEIGHT > 0. {
                        assert!(visible.contains(&i));
                    }
                }
            }
        }
    }
}
