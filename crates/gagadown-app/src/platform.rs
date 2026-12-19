#[cfg(target_os = "linux")]
use super::*;
#[cfg(windows)]
pub mod win {

    pub fn tray(ctx: async_channel::Sender<crate::Signal>, rgba: Vec<u8>) -> Option<Box<dyn std::any::Any>> {
        use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
        use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
        let menu = Menu::new();
        let show = MenuItem::new(crate::strings::tr("显示主界面"), true, None);
        let exit = MenuItem::new(crate::strings::tr("退出"), true, None);
        menu.append_items(&[&show, &PredefinedMenuItem::separator(), &exit])
            .ok()?;
        let (show_id, exit_id) = (show.id().clone(), exit.id().clone());
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("GaGaDown")
            .with_icon(Icon::from_rgba(rgba, 32, 32).ok()?)
            .build()
            .ok()?;
        let reveal = {
            let ctx = ctx.clone();
            move || {
                let _ = ctx.try_send(crate::Signal::Show);
            }
        };
        let on_click = reveal.clone();
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                on_click();
            }
        }));
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            if e.id == show_id {
                reveal();
            } else if e.id == exit_id {
                let _ = ctx.try_send(crate::Signal::Quit);
            }
        }));
        Some(Box::new(tray))
    }
    pub fn app_path(exe: &str) -> Option<std::path::PathBuf> {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        let sub = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
        [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
            .into_iter()
            .find_map(|h| {
                RegKey::predef(h)
                    .open_subkey(&sub)
                    .ok()?
                    .get_value::<String, _>("")
                    .ok()
            })
            .map(|s| std::path::PathBuf::from(s.trim_matches('"')))
            .filter(|p| p.exists())
    }

    pub fn set_autostart(on: bool) {
        let root = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
        let desired = if on {
            let Ok(exe) = std::env::current_exe() else { return };
            Some(format!("\"{}\" --autostart", exe.display()))
        } else {
            None
        };
        if root.open_subkey(RUN).and_then(|k| k.get_value::<String, _>("GaGaDown")).ok() == desired {
            return;
        }
        if let Ok((k, _)) = root.create_subkey(RUN) {
            if let Some(value) = desired {
                let _ = k.set_value("GaGaDown", &value);
            } else {
                let _ = k.delete_value("GaGaDown");
            }
        }
    }

    pub fn accent() -> Option<u32> {
        let k = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\DWM")
            .ok()?;
        let v: u32 = k.get_value("AccentColor").ok()?;
        Some(((v & 255) << 16) | (v & 0xff00) | ((v >> 16) & 255))
    }
}
#[cfg(not(windows))]
pub mod win {
    pub fn set_autostart(_on: bool) {}

    pub fn app_path(exe: &str) -> Option<std::path::PathBuf> {
        #[cfg(target_os = "linux")]
        {
            use std::path::PathBuf;

            // Browser integration is intentionally registry-based on Windows. On Linux,
            // discover the executable from PATH instead; this covers distro packages,
            // Chromium, and the usual Snap launchers (which live in /snap/bin).
            let candidates: &[&str] = match exe {
                "chrome.exe" => &["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"],
                "msedge.exe" => &["microsoft-edge", "microsoft-edge-stable"],
                _ => &[],
            };
            let path = std::env::var_os("PATH")?;
            for dir in std::env::split_paths(&path) {
                for candidate in candidates {
                    let p = dir.join(candidate);
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }

            // Some official packages install the browser under /opt without a PATH
            // launcher (or have a customized PATH when started from a desktop entry).
            let fixed: &[&str] = match exe {
                "chrome.exe" => &["/opt/google/chrome/google-chrome", "/snap/bin/chromium"],
                "msedge.exe" => &["/opt/microsoft/msedge/microsoft-edge", "/snap/bin/microsoft-edge"],
                _ => &[],
            };
            fixed.iter().map(PathBuf::from).find(|p| p.is_file())
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = exe;
            None
        }
    }

    pub fn accent() -> Option<u32> {
        None
    }
    #[cfg(target_os = "linux")]
    pub fn tray(ctx: async_channel::Sender<crate::Signal>, rgba: Vec<u8>) -> Option<Box<dyn std::any::Any>> {
        use super::GaGaTray;
        use ksni::blocking::TrayMethods;
        let mut pixels = Vec::with_capacity(rgba.len());
        for px in rgba.chunks_exact(4) {
            pixels.extend_from_slice(&[px[3], px[0], px[1], px[2]]);
        }
        let tray = GaGaTray {
            ctx,
            icon: ksni::Icon {
                width: 32,
                height: 32,
                data: pixels,
            },
        }
        .disable_dbus_name(true)
        .assume_sni_available(true)
        .spawn()
        .ok()?;
        Some(Box::new(tray))
    }
    #[cfg(not(target_os = "linux"))]
    pub fn tray(_ctx: async_channel::Sender<crate::Signal>, _rgba: Vec<u8>) -> Option<Box<dyn std::any::Any>> {
        None
    }
}
#[cfg(target_os = "linux")]
struct GaGaTray {
    ctx: async_channel::Sender<crate::Signal>,
    icon: ksni::Icon,
}

#[cfg(target_os = "linux")]
impl GaGaTray {
    fn show_window(&self) {
        let _ = self.ctx.try_send(Signal::Show);
    }
}

#[cfg(target_os = "linux")]
impl ksni::Tray for GaGaTray {
    fn id(&self) -> String {
        "io.github.shuakami.GaGaDown".into()
    }
    fn title(&self) -> String {
        "GaGaDown".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![self.icon.clone()]
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        self.show_window();
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{MenuItem, StandardItem};
        let mut show = StandardItem {
            label: tr("显示主界面").into(),
            ..Default::default()
        };
        show.activate = Box::new(|tray: &mut GaGaTray| tray.show_window());
        let mut exit = StandardItem {
            label: tr("退出").into(),
            ..Default::default()
        };
        exit.activate = Box::new(|tray: &mut GaGaTray| {
            let _ = tray.ctx.try_send(Signal::Quit);
        });
        vec![show.into(), MenuItem::Separator, exit.into()]
    }
}

pub fn tray_rgba() -> Vec<u8> {
    include_bytes!(concat!(env!("OUT_DIR"), "/tray.rgba")).to_vec()
}
