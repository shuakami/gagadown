#![cfg_attr(windows, windows_subsystem = "windows")]
use gagadown_core::config::{ProxyMode, Settings};
use gagadown_core::engine::{CacheKind, CacheReport, Engine, PopupEvent};
use gagadown_core::lang::LangPref;
use gagadown_core::task::{DeletedRecord, Phase, RemoveMode, SegView, Status, TaskView, now_secs};
use parking_lot::Mutex;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

mod strings;
mod update;

use crate::strings::{tr, trf};

static ICON: &[u8] = include_bytes!("../../../assets/icon_256.rgba");
#[cfg(not(windows))]
static CJK_FONT: &[u8] = include_bytes!("../../../packaging/flatpak/NotoSansCJKsc-Regular.ttf");

use gpui::{
    AnyWindowHandle, App, Bounds, ClipboardItem, Context, Div, ElementId, Entity, Focusable, FontWeight, QuitMode,
    SharedString, Stateful, TitlebarOptions, Window, WindowAppearance, WindowBounds, WindowOptions, div, prelude::*,
    px, relative, rgb, rgba, size,
};
use input::TextInput;
use platform::win;
use std::collections::{HashMap, HashSet};
mod anim;
mod diagnostics;
#[cfg(windows)]
mod file_icons;
mod input;
mod platform;
mod settings;
mod ui;
mod windows;
const URL_INPUT_HINT: &str = "粘贴下载链接或搜索";
const URL_INPUT_HINT_DEV: &str = "粘贴下载链接（Dev 可输入任意文本预览）";

/// `GAGADOWN_DEV=1` 开 Dev Mode：更新提示走本地 mock 循环、URL 输入任意文本
/// 生成模拟下载预览。release 构建同样生效，便于在成品包里验证 UI。
pub(crate) fn dev_mode() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("GAGADOWN_DEV").is_some_and(|v| v == "1"))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Downloads,
    Trash,
    Cache,
    Extension,
    Settings,
}
#[derive(Clone, Copy)]
enum Act {
    Pause,
    Resume,
    Redownload,
    Open,
    Reveal,
    CopyLink,
    ErrorInfo,
}

struct MockDownloadPreview {
    id: Uuid,
    label: String,
    started: Instant,
    paused_at: Option<Instant>,
    paused_duration: Duration,
    created_at: u64,
}

impl MockDownloadPreview {
    const DURATION: f32 = 8.0;
    const SIZE: u64 = 64 * 1024 * 1024;

    fn view(&self, now: Instant) -> TaskView {
        let paused_for = self
            .paused_at
            .map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
        let elapsed = now
            .saturating_duration_since(self.started)
            .saturating_sub(self.paused_duration)
            .saturating_sub(paused_for)
            .as_secs_f32();
        let progress = (elapsed / Self::DURATION).clamp(0.0, 1.0);
        let downloaded = (progress * Self::SIZE as f32) as u64;
        let running = progress < 1.0 && self.paused_at.is_none();
        let connections = 8;
        let chunk = Self::SIZE / connections as u64;
        let segments = (0..connections)
            .map(|i| {
                let start = i as u64 * chunk;
                let end = if i + 1 == connections {
                    Self::SIZE
                } else {
                    start + chunk
                };
                SegView {
                    start,
                    done: downloaded.clamp(start, end),
                    end,
                    active: running && downloaded >= start && downloaded < end,
                }
            })
            .collect();
        let speed = if running {
            Self::SIZE as f64 / Self::DURATION as f64
        } else {
            0.0
        };
        TaskView {
            id: self.id,
            filename: trf("模拟下载 · {}.bin", &[&self.label]),
            url: "mock://dev-preview/animation.bin".into(),
            host: "dev-preview.local".into(),
            dir: std::path::PathBuf::new(),
            path: None,
            size: Some(Self::SIZE),
            downloaded,
            speed,
            eta_secs: running.then(|| ((Self::DURATION - elapsed).ceil() as u64).max(1)),
            status: if self.paused_at.is_some() {
                Status::Paused
            } else if running {
                Status::Running
            } else {
                Status::Completed
            },
            phase: running.then_some(Phase::Downloading),
            error: None,
            connections,
            target: connections,
            segments,
            splits: 3,
            history: Vec::new(),
            route: Some("DEV MOCK".into()),
            route_latency_ms: Some(12),
            created_at: self.created_at,
            finished_at: (progress >= 1.0).then_some(self.created_at + elapsed as u64),
            next_retry_at: None,
            file_missing: false,
            ranges: true,
            avg_speed: speed,
            log: Vec::new(),
        }
    }
}

#[derive(Clone)]
struct Pop {
    key: Uuid,
    task: Option<Uuid>,
    existed: bool,
    name: String,
    size: Option<u64>,
    host: String,
    window: Option<AnyWindowHandle>,
    /// Hand-off failed; the browser keeps the download.
    error: Option<String>,
}

#[derive(Clone)]
struct Handoff {
    at: u64,
    name: String,
    reason: String,
}

fn bytes(n: u64) -> String {
    let n = n as f64;
    let k = 1024.0;
    if n < k {
        format!("{n:.0} B")
    } else if n < k * k {
        format!("{:.1} KB", n / k)
    } else if n < k * k * k {
        format!("{:.1} MB", n / k / k)
    } else {
        format!("{:.2} GB", n / k / k / k)
    }
}

fn speed(s: f64) -> String {
    format!("{}/s", bytes(s.max(0.0) as u64))
}

fn dur(s: u64) -> String {
    if s < 60 {
        trf("{} 秒", &[&s])
    } else if s < 3600 {
        trf("{} 分 {} 秒", &[&(s / 60), &(s % 60)])
    } else {
        trf("{} 小时 {} 分", &[&(s / 3600), &(s % 3600 / 60)])
    }
}

fn ago(ts: u64) -> String {
    let d = now_secs().saturating_sub(ts);
    if d < 60 {
        tr("刚刚").into()
    } else if d < 3600 {
        trf("{} 分钟前", &[&(d / 60)])
    } else if d < 86400 {
        trf("{} 小时前", &[&(d / 3600)])
    } else {
        trf("{} 天前", &[&(d / 86400)])
    }
}

/// Plain-text error report; query strings are masked since they often carry tokens.
fn error_report(v: &TaskView, e: &gagadown_core::task::TaskError) -> String {
    use std::fmt::Write;
    let masked = match v.url.split_once('?') {
        Some((a, _)) => format!("{a}?…"),
        None => v.url.clone(),
    };
    let scrub = |s: &str| s.replace(&v.url, &masked);
    let mut s = String::new();
    let _ = writeln!(s, "{}", trf("文件    {}", &[&v.filename]));
    let _ = writeln!(s, "{}", trf("链接    {}", &[&masked]));
    let _ = writeln!(s, "{}", trf("时间    {}", &[&when(e.at)]));
    let _ = writeln!(s, "{}", trf("类型    {}", &[&format!("{:?}", e.kind)]));
    if let Some(c) = e.status {
        let _ = writeln!(s, "{}", trf("状态码  HTTP {}", &[&c]));
    }
    let _ = writeln!(s, "{}", trf("原始信息  {}", &[&scrub(&e.message)]));
    if !e.routes.is_empty() {
        s.push_str(tr("\n各线路结果\n"));
        for r in &e.routes {
            match r.status {
                Some(c) => {
                    let _ = writeln!(s, "  {}  HTTP {c}", r.route);
                }
                None => {
                    let why = gagadown_core::error::brief(&r.message).unwrap_or(tr("无响应"));
                    let _ = writeln!(s, "  {}  {why}\n    {}", r.route, scrub(&r.message));
                }
            }
        }
    }
    if !v.log.is_empty() {
        s.push_str(tr("\n最近日志\n"));
        for l in v.log.iter().rev().take(12).rev() {
            let _ = writeln!(s, "  {}  {}", when(l.at), scrub(&l.text));
        }
    }
    let _ = write!(s, "\nGaGaDown v{}", env!("CARGO_PKG_VERSION"));
    s
}
fn when(ts: u64) -> String {
    use chrono::{Datelike, Local, TimeZone};
    let Some(t) = Local.timestamp_opt(ts as i64, 0).single() else {
        return String::new();
    };
    let now = Local::now();
    let days = now.date_naive().signed_duration_since(t.date_naive()).num_days();
    match days {
        0 => t.format(tr("今天 %H:%M")).to_string(),
        1 => t.format(tr("昨天 %H:%M")).to_string(),
        _ if t.year() == now.year() => trf("{}月{}日 {}", &[&t.month(), &t.day(), &t.format("%H:%M")]),
        _ => trf("{}年{}月{}日", &[&t.year(), &t.month(), &t.day()]),
    }
}

/// uapis.cn standard source; key is optional (UAPI_KEY env var).
async fn uapi(c: &reqwest::Client, host: &str) -> Option<(String, String)> {
    let mut req = c.get("https://uapis.cn/api/v1/network/ipinfo").query(&[("ip", host)]);
    if let Ok(k) = std::env::var("UAPI_KEY") {
        if k.starts_with("uapi-") {
            req = req.bearer_auth(k);
        }
    }
    let r = req.send().await.ok()?;
    if !r.status().is_success() {
        tracing::debug!("uapis ipinfo {host}: {}", r.status());
        return None;
    }
    let j: serde_json::Value = r.json().await.ok()?;
    let ip = j["ip"].as_str()?.to_string();
    let country = j["region"]
        .as_str()
        .unwrap_or_default()
        .split_whitespace()
        .next()
        .unwrap_or_default();
    Some((ip, country_code(country).unwrap_or_default().to_string()))
}

fn country_code(name: &str) -> Option<&'static str> {
    const T: &[(&str, &str)] = &[
        ("中国", "cn"),
        ("香港", "hk"),
        ("中国香港", "hk"),
        ("澳门", "mo"),
        ("中国澳门", "mo"),
        ("台湾", "tw"),
        ("中国台湾", "tw"),
        ("美国", "us"),
        ("日本", "jp"),
        ("韩国", "kr"),
        ("新加坡", "sg"),
        ("英国", "gb"),
        ("德国", "de"),
        ("法国", "fr"),
        ("荷兰", "nl"),
        ("加拿大", "ca"),
        ("澳大利亚", "au"),
        ("俄罗斯", "ru"),
        ("印度", "in"),
        ("爱尔兰", "ie"),
        ("瑞典", "se"),
        ("瑞士", "ch"),
        ("芬兰", "fi"),
        ("挪威", "no"),
        ("丹麦", "dk"),
        ("意大利", "it"),
        ("西班牙", "es"),
        ("葡萄牙", "pt"),
        ("波兰", "pl"),
        ("比利时", "be"),
        ("奥地利", "at"),
        ("捷克", "cz"),
        ("乌克兰", "ua"),
        ("土耳其", "tr"),
        ("以色列", "il"),
        ("阿联酋", "ae"),
        ("沙特阿拉伯", "sa"),
        ("巴西", "br"),
        ("墨西哥", "mx"),
        ("阿根廷", "ar"),
        ("智利", "cl"),
        ("南非", "za"),
        ("新西兰", "nz"),
        ("马来西亚", "my"),
        ("泰国", "th"),
        ("越南", "vn"),
        ("印度尼西亚", "id"),
        ("菲律宾", "ph"),
        ("卢森堡", "lu"),
        ("罗马尼亚", "ro"),
        ("匈牙利", "hu"),
        ("希腊", "gr"),
        ("保加利亚", "bg"),
        ("立陶宛", "lt"),
        ("拉脱维亚", "lv"),
        ("爱沙尼亚", "ee"),
        ("冰岛", "is"),
        ("哈萨克斯坦", "kz"),
        ("巴基斯坦", "pk"),
        ("孟加拉", "bd"),
        ("埃及", "eg"),
        ("尼日利亚", "ng"),
        ("肯尼亚", "ke"),
    ];
    T.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

fn lang_options() -> [(LangPref, &'static str); 3] {
    [
        (LangPref::Auto, tr("跟随系统")),
        (LangPref::Zh, "简体中文"),
        (LangPref::En, "English"),
    ]
}

#[cfg(target_os = "linux")]
fn backend_options() -> [(gagadown_core::config::DisplayBackend, &'static str); 2] {
    use gagadown_core::config::DisplayBackend as B;
    [(B::X11, "X11 (XWayland)"), (B::Wayland, "Wayland")]
}

const EXTENSION: &[(&str, &[u8])] = &[
    ("manifest.json", include_bytes!("../../../extension/manifest.json")),
    ("background.js", include_bytes!("../../../extension/background.js")),
    ("popup.html", include_bytes!("../../../extension/popup.html")),
    ("popup.js", include_bytes!("../../../extension/popup.js")),
    ("icons/16.png", include_bytes!("../../../extension/icons/16.png")),
    ("icons/32.png", include_bytes!("../../../extension/icons/32.png")),
    ("icons/48.png", include_bytes!("../../../extension/icons/48.png")),
    ("icons/128.png", include_bytes!("../../../extension/icons/128.png")),
];

/// Browsers with a published listing install through their store page.
const CHROME_STORE_URL: &str = "https://chromewebstore.google.com/detail/dchaceihdgmmblaalchfafmnalhjpiip";

struct ExtGuide {
    browser: usize,
    since: u64,
}

#[derive(Clone)]
struct Browser {
    key: &'static str,
    name: &'static str,
    exe: Option<std::path::PathBuf>,
    page: &'static str,
    store_url: Option<&'static str>,
}

fn browsers() -> Vec<Browser> {
    let choices = [
        (
            "chrome",
            "Google Chrome",
            "chrome.exe",
            "chrome://extensions",
            Some(CHROME_STORE_URL),
        ),
        ("edge", "Microsoft Edge", "msedge.exe", "edge://extensions", None),
    ];
    let flatpak = std::env::var_os("FLATPAK_ID").is_some();
    choices
        .into_iter()
        .filter_map(|(key, name, exe, page, store_url)| {
            let path = win::app_path(exe);
            (flatpak || path.is_some()).then_some(Browser {
                key,
                name,
                exe: path,
                page,
                store_url,
            })
        })
        .collect()
}

fn launch_browser(browser: &Browser, uri: &str) -> std::io::Result<()> {
    if std::env::var_os("FLATPAK_ID").is_some() {
        // xdg-open delegates to the host desktop portal, which opens the URI in
        // the user's chosen browser without exposing host executables to the sandbox.
        std::process::Command::new("xdg-open").arg(uri).spawn().map(|_| ())
    } else if let Some(exe) = &browser.exe {
        std::process::Command::new(exe).arg(uri).spawn().map(|_| ())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "browser executable not found",
        ))
    }
}

/// Writes the bundled extension into `<data>/extension`, touching only files that changed.
fn unpack_extension(data: &Path) -> std::io::Result<std::path::PathBuf> {
    let root = data.join("extension");
    for (name, bytes) in EXTENSION {
        let p = root.join(name);
        if std::fs::read(&p).ok().as_deref() != Some(*bytes) {
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::write(&p, bytes)?;
        }
    }
    Ok(root)
}

mod shell;
#[cfg(windows)]
mod shell_worker;

fn frac(v: &TaskView) -> f32 {
    match (v.status, v.size) {
        (Status::Completed, _) => 1.0,
        (_, Some(s)) if s > 0 => (v.downloaded as f64 / s as f64).clamp(0.0, 1.0) as f32,
        _ => 0.0,
    }
}

fn of(v: &TaskView) -> String {
    match v.size {
        Some(s) => format!("{} / {}", bytes(v.downloaded), bytes(s)),
        None => bytes(v.downloaded),
    }
}

fn meta_line(v: &TaskView, p: &Pal) -> (String, u32) {
    match v.status {
        Status::Queued if v.downloaded > 0 => (trf("排队中   {}", &[&of(v)]), p.weak),
        Status::Queued => (tr("排队中").into(), p.weak),
        Status::Paused => (trf("已暂停   {}", &[&of(v)]), p.weak),
        Status::Running => match v.phase {
            Some(Phase::Downloading) | None => {
                let mut s = format!("{}   {}", of(v), speed(v.speed));
                if let Some(e) = v.eta_secs {
                    s += &trf("   剩余 {}", &[&dur(e)]);
                }
                (s, p.weak)
            }
            Some(Phase::Connecting) => (tr("连接中").into(), p.weak),
            Some(Phase::Finalizing) => (tr("写入中").into(), p.weak),
            Some(Phase::Verifying) => (tr("校验中").into(), p.weak),
        },
        Status::Completed if v.file_missing => (tr("文件已被移动或删除").into(), p.orange),
        Status::Completed => {
            let mut s = v.size.map(bytes).unwrap_or_default();
            if v.avg_speed > 0.0 {
                s += &trf("   平均 {}", &[&speed(v.avg_speed)]);
            }
            (s, p.weak)
        }
        Status::Failed => {
            let mut s = match &v.error {
                Some(e) => e.summary(),
                None => tr("失败").into(),
            };
            if let Some(t) = v.next_retry_at {
                s += &trf("，{} 后自动重试", &[&dur(t.saturating_sub(now_secs()))]);
            }
            (s, p.red)
        }
    }
}

use ui::Pal;
enum Signal {
    Show,
    Quit,
    Refresh,
    RestoreFailed,
    OpenFailed(std::io::Error),
    Cache(CacheReport),
    Folder(bool, std::path::PathBuf),
    Geo(String, Option<(String, String)>),
}

struct ErrorReport {
    name: String,
    summary: String,
    text: String,
}

#[derive(Default)]
struct ProgressStats {
    running: usize,
    queued: usize,
    done: u64,
    total: u64,
    speed: f64,
}

struct Desktop {
    rt: tokio::runtime::Handle,
    engine: Engine,
    tx: async_channel::Sender<Signal>,
    tray: Option<Box<dyn std::any::Any>>,
    main: Option<AnyWindowHandle>,
    opening: bool,
    bounds: Option<WindowBounds>,
    popups: Vec<Pop>,
    dismissed: HashSet<Uuid>,
    cancelled: HashSet<Uuid>,
    handoff_fails: Vec<Handoff>,
    views: Vec<Arc<TaskView>>,
    rows: std::cell::RefCell<Option<ui::DownloadRows>>,
    loading_views: bool,
    checking_files: bool,
    checked_files_at: Option<Instant>,
    missing_files: Arc<HashMap<Uuid, std::path::PathBuf>>,
    refresh_pending: bool,
    stats: ProgressStats,
    deleted_revision: u64,
    deleted: Vec<DeletedRecord>,
    page: Page,
    selected: Option<Uuid>,
    collapsed: [bool; 3],
    browser_tab: usize,
    language_menu: bool,
    controls: settings::Controls,
    detail_width: f32,
    resizing: bool,
    anim: anim::Animator,
    downloads_scroll: gpui::ScrollHandle,
    trash_scroll: gpui::ScrollHandle,
    cache_scroll: gpui::ScrollHandle,
    input: Entity<TextInput>,
    mock_preview: Option<MockDownloadPreview>,
    dev_warning: bool,
    report: Option<ErrorReport>,
    removing: Option<Uuid>,
    remove_focus: gpui::FocusHandle,
    remove_mode: RemoveMode,
    remove_menu: Option<ui::RemoveMenu>,
    task_menu: Option<ui::TaskMenu>,
    #[cfg(windows)]
    file_icons: file_icons::FileIcons,
    #[cfg(windows)]
    shell_worker: std::cell::LazyCell<Option<shell_worker::Worker>>,
    toasts: Vec<(u64, Instant, String, bool)>,
    toast_seq: u64,
    toast_scheduled: u64,
    browsers: std::cell::LazyCell<Vec<Browser>>,
    ext_guide: Option<ExtGuide>,
    update: update::State,
    api_error: Arc<Mutex<Option<String>>>,
    cache: Option<CacheReport>,
    loading_cache: bool,
    draft: Settings,
    fields: HashMap<&'static str, Entity<TextInput>>,
    dirty: Option<Instant>,
    geo: HashMap<String, Option<(String, String)>>,
    speed_history: HashMap<Uuid, Vec<f32>>,
    accent: u32,
}

fn input_hint() -> &'static str {
    tr(if dev_mode() { URL_INPUT_HINT_DEV } else { URL_INPUT_HINT })
}

impl Desktop {
    fn new(
        engine: Engine,
        api_error: Arc<Mutex<Option<String>>>,
        tx: async_channel::Sender<Signal>,
        cx: &mut Context<Self>,
    ) -> Self {
        let rt = tokio::runtime::Handle::current();
        let draft = engine.settings();
        let update = update::new_state();
        let state = update.clone();
        rt.spawn(async move {
            update::check(&state).await;
        });
        let tray = win::tray(tx.clone(), platform::tray_rgba());
        let input = cx.new(|cx| TextInput::new(String::new(), input_hint(), cx));
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        Self {
            rt,
            engine,
            tx,
            tray,
            draft,
            update,
            input,
            api_error,
            main: None,
            opening: false,
            bounds: None,
            popups: Vec::new(),
            dismissed: HashSet::new(),
            cancelled: HashSet::new(),
            handoff_fails: Vec::new(),
            views: Vec::new(),
            rows: Default::default(),
            loading_views: false,
            checking_files: false,
            checked_files_at: None,
            missing_files: Default::default(),
            refresh_pending: false,
            stats: Default::default(),
            deleted_revision: 0,
            deleted: Vec::new(),
            page: Page::Downloads,
            selected: None,
            collapsed: [false; 3],
            browser_tab: 0,
            language_menu: false,
            controls: settings::Controls::default(),
            detail_width: 320.,
            resizing: false,
            anim: anim::Animator::new(),
            downloads_scroll: gpui::ScrollHandle::new(),
            trash_scroll: gpui::ScrollHandle::new(),
            cache_scroll: gpui::ScrollHandle::new(),
            mock_preview: None,
            dev_warning: dev_mode(),
            report: None,
            removing: None,
            remove_focus: cx.focus_handle(),
            remove_mode: RemoveMode::TrashFiles,
            remove_menu: None,
            task_menu: None,
            #[cfg(windows)]
            file_icons: Default::default(),
            #[cfg(windows)]
            shell_worker: std::cell::LazyCell::new(shell_worker::Worker::new),
            toasts: Vec::new(),
            toast_seq: 0,
            toast_scheduled: 0,
            browsers: std::cell::LazyCell::new(browsers),
            ext_guide: None,
            cache: None,
            loading_cache: false,
            fields: HashMap::new(),
            dirty: None,
            geo: HashMap::new(),
            speed_history: HashMap::new(),
            accent: win::accent().unwrap_or(0x007acc),
        }
    }

    fn snapshot(engine: &Engine, missing: &HashMap<Uuid, std::path::PathBuf>) -> Vec<Arc<TaskView>> {
        let mut views = engine.desktop_views(120, missing);
        views.sort_by_key(|v| std::cmp::Reverse(v.finished_at.unwrap_or(v.created_at)));
        views
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.engine.take_show_request() {
            self.show_main(cx);
        }
        self.popup_events(cx);
        if self.dirty.is_some_and(|at| at.elapsed() >= Duration::from_millis(500)) {
            self.save_settings(cx);
        }
        if self.main.is_none() && self.popups.is_empty() {
            return;
        }
        if self.loading_views {
            self.refresh_pending = true;
            return;
        }
        self.anim.sync_preferences(cx);
        // Keep only one progress snapshot in flight.
        self.loading_views = true;
        let engine = self.engine.clone();
        let missing = self.missing_files.clone();
        let trash_revision = (self.page == Page::Trash).then_some(self.deleted_revision);
        let read = self.rt.spawn_blocking(move || {
            let views = Self::snapshot(&engine, &missing);
            let deleted = trash_revision.and_then(|previous| {
                let revision = engine.deleted_revision();
                if previous == revision { return None; }
                let mut rows = engine.deleted();
                rows.sort_by_key(|d| std::cmp::Reverse(d.deleted_at));
                Some((revision, rows))
            });
            (views, deleted)
        });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            let _ = this.update(cx, |app, cx| {
                app.loading_views = false;
                match result {
                    Ok((views, deleted)) => app.apply_views(views, deleted, cx),
                    Err(error) => tracing::error!(target:"gagadown_ui","Refresh failed: {error}"),
                }
                if std::mem::take(&mut app.refresh_pending) {
                    app.refresh(cx);
                }
            });
        })
        .detach();
    }

    fn apply_views(
        &mut self,
        mut views: Vec<Arc<TaskView>>,
        deleted: Option<(u64, Vec<DeletedRecord>)>,
        cx: &mut Context<Self>,
    ) {
        if !self.checking_files
            && self.checked_files_at.is_none_or(|at| at.elapsed() >= Duration::from_secs(1))
            && views.iter().any(|v| v.status == Status::Completed)
        {
            let paths: Vec<_> = views.iter()
                .filter(|v| v.status == Status::Completed)
                .filter_map(|v| Some((v.id, v.path.clone()?)))
                .collect();
            self.checking_files = true;
            let check = self.rt.spawn_blocking(move || {
                paths.into_iter().filter(|(_, path)| !path.exists()).collect::<HashMap<_, _>>()
            });
            cx.spawn(async move |this, cx| {
                let result = check.await;
                let _ = this.update(cx, |app, cx| {
                    app.checking_files = false;
                    app.checked_files_at = Some(Instant::now());
                    if let Ok(missing) = result && missing != *app.missing_files {
                        app.missing_files = Arc::new(missing);
                        app.refresh(cx);
                    }
                });
            }).detach();
        }
        if let Some(mock) = &self.mock_preview {
            views.insert(0, Arc::new(mock.view(Instant::now())));
        }
        let mut stats = ProgressStats::default();
        for v in &mut views {
            match v.status {
                Status::Completed => continue,
                Status::Running => {
                    stats.running += 1;
                    stats.speed += v.speed;
                    if let Some(size) = v.size {
                        stats.total += size;
                        stats.done += v.downloaded;
                    }
                }
                Status::Queued => stats.queued += 1,
                _ => {}
            }
            if !v.history.is_empty() {
                self.speed_history.insert(v.id, v.history.clone());
            } else if v.status == Status::Paused
                && let Some(cached) = self.speed_history.get(&v.id)
            {
                Arc::make_mut(v).history = cached.clone();
            }
        }
        self.stats = stats;
        let rows_changed = self.views.len() != views.len() || self.views.iter().zip(&views).any(|(a, b)| {
            !Arc::ptr_eq(a, b) && (a.id != b.id || a.status != b.status || a.filename != b.filename
                || a.host != b.host || a.finished_at != b.finished_at || a.created_at != b.created_at)
        });
        #[cfg(windows)]
        let icons_changed = rows_changed || deleted.is_some() || self.views.iter().zip(&views).any(|(a, b)| {
            !Arc::ptr_eq(a, b) && (a.path != b.path || a.file_missing != b.file_missing)
        });
        self.views = views;
        if rows_changed {
            self.rows.get_mut().take();
            let live_ids: HashSet<Uuid> = self.views.iter().map(|v| v.id).collect();
            self.anim.prune_tasks(&live_ids);
            self.speed_history.retain(|id, _| live_ids.contains(id));
            for v in self.views.iter().filter(|v| v.status == Status::Completed) {
                self.speed_history.remove(&v.id);
            }
        }
        if self.task_menu.as_ref().is_some_and(|m| !m.is_current(&self.views)) {
            self.task_menu = None;
        }
        self.anim
            .check_welcome_transition(!self.views.is_empty() || !self.handoff_fails.is_empty());
        // A popup may have been bound after this snapshot started.
        if !self.refresh_pending {
            self.close_missing_popups(cx);
        }
        if self.page != Page::Trash {
            self.deleted_revision = 0;
        } else if let Some((revision, rows)) = deleted {
            self.deleted_revision = revision;
            self.deleted = rows;
        }
        #[cfg(windows)]
        if icons_changed {
            self.sync_file_icons(cx);
        }
        self.toasts
            .retain(|(_, at, _, _)| at.elapsed().as_secs_f32() < 4.0);
        for n in self.engine.take_notices() {
            self.toast(n.text, false);
        }
        let api_error = self.api_error.lock().take();
        if let Some(error) = api_error {
            self.toast(error, true);
        }
        cx.notify();
    }

    fn select(&mut self, id: Uuid) {
        self.downloads_scroll.set_offset(Default::default());
        self.selected = Some(id);
        if let Some(v) = self.views.iter().find(|v| v.id == id) {
            let host = v.host.clone();
            if !self.geo.contains_key(&host) && !v.url.starts_with("mock:") {
                self.geo.insert(host.clone(), None);
                let tx = self.tx.clone();
                self.rt.spawn(async move {
                    static CLIENT: std::sync::LazyLock<Option<reqwest::Client>> = std::sync::LazyLock::new(|| {
                        reqwest::Client::builder().timeout(Duration::from_secs(8)).build().ok()
                    });
                    let result = match CLIENT.as_ref() {
                        Some(c) => uapi(c, &host).await,
                        None => None,
                    };
                    let _ = tx.send(Signal::Geo(host, result)).await;
                });
            }
        }
    }

    fn remove(&mut self, id: Uuid, mode: RemoveMode) {
        if self.mock_preview.as_ref().is_some_and(|m| m.id == id) {
            self.mock_preview = None;
        } else {
            let engine = self.engine.clone();
            let tx = self.tx.clone();
            self.rt.spawn(async move {
                engine.remove(id, mode).await;
                let _ = tx.send(Signal::Refresh).await;
            });
        }
        if self.selected == Some(id) {
            self.selected = None;
        }
    }

    fn load_cache(&mut self, clean: Option<CacheKind>) {
        if self.loading_cache {
            return;
        }
        self.loading_cache = true;
        let engine = self.engine.clone();
        let tx = self.tx.clone();
        self.rt.spawn_blocking(move || {
            match clean {
                Some(CacheKind::Orphan) => {
                    engine.clean_cache(true, false);
                }
                Some(CacheKind::Deleted) => {
                    engine.clean_cache(false, true);
                }
                Some(CacheKind::Active) => {
                    engine.prune_missing();
                }
                None => {}
            }
            let _ = tx.try_send(Signal::Cache(engine.cache_report()));
        });
    }
    fn install_extension(&mut self, ctx: &mut App, i: usize) {
        let b = self.browsers.get(i).cloned();
        if let Some((b, url)) = b.as_ref().and_then(|b| Some((b, b.store_url?))) {
            match launch_browser(b, url) {
                Ok(_) => {
                    self.ext_guide = Some(ExtGuide {
                        browser: i,
                        since: gagadown_core::task::now_secs(),
                    });
                    let target = if std::env::var_os("FLATPAK_ID").is_some() {
                        tr("系统默认浏览器")
                    } else {
                        b.name
                    };
                    self.toast(trf("已请求 {} 打开插件商店页面", &[&target]), false);
                }
                Err(e) => self.toast(
                    trf("打开 {} 失败：{}，请复制下方商店地址手动打开", &[&b.name, &e]),
                    true,
                ),
            }
            return;
        }
        let dir = match unpack_extension(self.engine.data_dir()) {
            Ok(d) => d,
            Err(e) => return self.toast(trf("解压插件失败：{}", &[&e]), true),
        };
        match b {
            Some(b) => {
                ctx.write_to_clipboard(ClipboardItem::new_string(b.page.to_string()));
                match launch_browser(&b, b.page) {
                    Ok(_) => {
                        self.ext_guide = Some(ExtGuide {
                            browser: i,
                            since: gagadown_core::task::now_secs(),
                        })
                    }
                    Err(e) => self.toast(trf("打开 {} 失败：{}", &[&b.name, &e]), true),
                }
            }
            None => {
                ctx.write_to_clipboard(ClipboardItem::new_string(dir.display().to_string()));
                self.open_path(&dir);
                self.toast(tr("插件文件夹路径已复制"), false);
            }
        }
    }

    fn ext_connected(&self, key: &str) -> bool {
        self.engine
            .browser_last_seen(key)
            .is_some_and(|t| gagadown_core::task::now_secs().saturating_sub(t) < 150)
    }

    fn toast(&mut self, s: impl Into<String>, bad: bool) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        self.toasts
            .push((self.toast_seq, Instant::now(), s.into(), bad));
        if self.toasts.len() > 4 {
            let excess = self.toasts.len() - 4;
            self.toasts.drain(..excess);
        }
    }

    fn add_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).content.to_string();
        if self.input.read(cx).composing() {
            return;
        }
        let mut added = 0;
        let urls: Vec<_> = text.split_whitespace().filter(|u| u.contains("://")).collect();
        for outcome in self.engine.add_urls(&urls, false) {
            match outcome {
                Ok(o) if o.existed => self.toast(trf("已在列表中：{}", &[&o.filename]), false),
                Ok(_) => added += 1,
                Err(e) => self.toast(format!("{e}"), true),
            }
        }
        let was_empty = self.views.is_empty() && self.handoff_fails.is_empty();
        if added == 0 && !text.contains("://") {
            if dev_mode() && !text.trim().is_empty() {
                let label: String = text.trim().chars().take(24).collect();
                let preview = MockDownloadPreview {
                    id: Uuid::new_v4(),
                    label,
                    started: Instant::now(),
                    paused_at: None,
                    paused_duration: Duration::ZERO,
                    created_at: now_secs(),
                };
                if was_empty {
                    self.anim.mark_welcome_transition();
                } else {
                    self.anim.start_page_transition(self.page, Page::Downloads);
                }
                self.page = Page::Downloads;
                self.mock_preview = Some(preview);
                self.input.update(cx, |field, cx| field.reset(window, cx));
                self.toast(tr("开发预览：模拟下载已开始，不会写入文件"), false);

                return;
            }
            return;
        }
        if added > 0 || text.contains("://") {
            self.downloads_scroll.set_offset(Default::default());
            self.input.update(cx, |field, cx| field.reset(window, cx));
            if was_empty {
                self.anim.mark_welcome_transition();
            } else {
                self.anim.start_page_transition(self.page, Page::Downloads);
            }
            self.page = Page::Downloads;
        }
    }

    fn act(&mut self, ctx: &mut App, v: &TaskView, a: Act) {
        let id = v.id;
        if self.mock_preview.as_ref().is_some_and(|preview| preview.id == id) {
            match a {
                Act::Pause => {
                    if let Some(preview) = self.mock_preview.as_mut() {
                        preview.paused_at = Some(Instant::now());
                    }
                }
                Act::Resume => {
                    if let Some(preview) = self.mock_preview.as_mut()
                        && let Some(paused_at) = preview.paused_at.take()
                    {
                        preview.paused_duration += Instant::now().saturating_duration_since(paused_at);
                    }
                }
                Act::Redownload => {
                    if let Some(preview) = self.mock_preview.as_mut() {
                        preview.started = Instant::now();
                        preview.paused_at = None;
                        preview.paused_duration = Duration::ZERO;
                    }
                }
                Act::Open | Act::Reveal => self.toast(tr("开发预览没有实际下载文件"), false),
                Act::CopyLink => self.toast(tr("开发预览没有真实下载链接"), false),
                Act::ErrorInfo => {}
            }

            return;
        }
        match a {
            Act::Pause => self.engine.pause(id),
            Act::Resume => self.engine.resume(id),
            Act::Redownload => {
                self.speed_history.remove(&id);
                let e = self.engine.clone();
                self.rt.spawn(async move { e.redownload(id).await });
            }
            Act::Open => self.open_path(v.path.as_deref().unwrap_or(&v.dir)),
            Act::Reveal => self.reveal(v.path.as_deref().unwrap_or(&v.dir)),
            Act::CopyLink => {
                ctx.write_to_clipboard(ClipboardItem::new_string(v.url.clone()));
                self.toast(tr("链接已复制"), false);
            }
            Act::ErrorInfo => {
                self.report = v.error.as_ref().map(|e| ErrorReport {
                    name: v.filename.clone(),
                    summary: e.summary(),
                    text: error_report(v, e),
                });
                if self.report.is_some() {
                    self.anim.modal_open();
                }
            }
        }
    }
    /// 更新器入口，按 update::Stage 推进：未在跑 → 检查；Found → 自装（不支持
    /// 的环境打开发布页）；Installed → 重启进新版。
    fn start_update(&mut self) {
        let stage = self.update.lock().clone();
        match stage {
            update::Stage::Idle | update::Stage::UpToDate | update::Stage::Failed(_) => {
                let st = self.update.clone();
                self.rt.spawn(async move { update::check(&st).await });
            }
            update::Stage::Found(tag, url) => {
                if url.starts_with("mock://") || update::can_self_install() {
                    let st = self.update.clone();
                    let e = self.engine.clone();
                    self.rt.spawn(async move { update::apply(&st, &e, tag, url).await });
                } else {
                    self.open_path(Path::new(&url));
                    *self.update.lock() = update::Stage::Idle;
                }
            }
            update::Stage::Installed => {
                if update::mock_active() {
                    let st = self.update.clone();
                    self.rt.spawn(async move { update::check(&st).await });
                } else {
                    #[cfg(target_os = "linux")]
                    update::restart();
                }
            }
            _ => {}
        }
    }
}

fn application(_settings: &Settings) -> gpui::Application {
    #[cfg(target_os = "linux")]
    {
        use gagadown_core::config::DisplayBackend;
        let mut env = gpui::GraphicalEnvironment::detect();
        let force_x11 = std::env::var_os("GAGADOWN_FORCE_X11").is_some();
        let force_wayland = std::env::var_os("GAGADOWN_FORCE_WAYLAND").is_some();
        if env.x11_display.is_some()
            && (force_x11 || (!force_wayland && _settings.display_backend == DisplayBackend::X11))
        {
            env.wayland_display = None;
        }
        gpui_platform::linux(gpui::WindowingModes::X11 | gpui::WindowingModes::WAYLAND)
            .with_windowing(gpui::WindowingRequest::Windowed(env))
    }
    #[cfg(windows)]
    {
        let platform = gpui_platform_windows::WindowsPlatform::new(false).expect("initialize GPUI for Windows");
        gpui::Application::with_platform(std::rc::Rc::new(platform))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    gpui_platform::application()
}

fn main() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    // UI-thread calls into the engine may spawn tokio tasks.
    let _rt_guard = rt.enter();
    // A replacement process must wait until the old engine releases its lock.
    let restarting = std::env::args().any(|a| a == "--restart-after");
    let deadline = Instant::now() + Duration::from_secs(10);
    let startup = loop {
        let result = Engine::acquire(None);
        if restarting
            && Instant::now() < deadline
            && result
                .as_ref()
                .is_err_and(|e| e.kind == gagadown_core::error::ErrorKind::AlreadyRunning)
        {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        break result;
    };
    let startup = match startup {
        Ok(e) => e,
        Err(e) if e.kind == gagadown_core::error::ErrorKind::AlreadyRunning => {
            let port = std::fs::read(gagadown_core::engine::default_data_dir().join("settings.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .and_then(|v| v.get("api_port")?.as_u64())
                .unwrap_or(18765);
            let url = format!("http://127.0.0.1:{port}/api/show");
            let shown = rt.block_on(async {
                let token = gagadown_core::secure_state::load_or_create_api_token().ok()?;
                reqwest::Client::builder()
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                    .ok()?
                    .post(url)
                    .header("x-gagadown-token", token)
                    .timeout(Duration::from_secs(3))
                    .send()
                    .await
                    .ok()?
                    .error_for_status()
                    .ok()
            });
            std::process::exit(if shown.is_some() { 0 } else { 1 });
        }
        Err(e) => {
            let _ = rfd::MessageDialog::new()
                .set_title("GaGaDown")
                .set_description(format!("{e}"))
                .show();
            std::process::exit(1);
        }
    };
    let st = startup.settings().clone();
    let silent = st.launch_at_login && st.start_minimized && std::env::args().any(|a| a == "--autostart");
    // Keep GPUI on the main thread while a blocking worker reads history.
    // A second invocation has already taken the /api/show path above.
    let (initial_tx, initial_rx) = std::sync::mpsc::channel();
    let load = rt.spawn_blocking(move || {
        let engine = startup.start()?;
        if !silent {
            let source = engine.clone();
            tokio::task::spawn_blocking(move || {
                let _ = initial_tx.send(Desktop::snapshot(&source, &HashMap::new()));
            });
        }
        Ok::<_, gagadown_core::error::DlError>(engine)
    });
    let app = application(&st);
    let engine = match rt.block_on(load).expect("engine loader") {
        Ok(engine) => engine,
        Err(e) => {
            let _ = rfd::MessageDialog::new()
                .set_title("GaGaDown")
                .set_description(format!("{e}"))
                .show();
            std::process::exit(1);
        }
    };
    diagnostics::install_diagnostics(engine.data_dir().to_path_buf());
    win::set_autostart(st.launch_at_login);
    let api_error = Arc::new(Mutex::new(None));
    {
        let e = engine.clone();
        let port = e.settings().api_port;
        let ae = api_error.clone();
        rt.spawn(async move {
            if let Err(x) = gagadown_core::api::serve(e, port).await {
                *ae.lock() = Some(trf("浏览器插件端口 {} 不可用：{}", &[&port, &x]));
            }
        });
    }
    let (tx, rx) = async_channel::unbounded();
    let wake = tx.clone();
    engine.set_waker(move || {
        let _ = wake.try_send(Signal::Refresh);
    });
    let app_engine = engine.clone();
    let engine_dir = engine.data_dir().to_owned();
    app.with_quit_mode(QuitMode::Explicit).run(move |cx| {
        for (name, bytes) in [
            ("Inter", include_bytes!("../../../assets/Inter.ttf").as_slice()),
            // Keep a dummy U+006D ('m') glyph in Phosphor.ttf: GPUI's Linux CosmicTextSystem
            // skips any primary font face whose charmap lacks 'm'.
            ("Phosphor", include_bytes!("../../../assets/Phosphor.ttf").as_slice()),
        ] {
            if let Err(err) = cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(bytes)]) {
                tracing::warn!("Failed to load {name}: {err}");
            }
        }
        input::bind_keys(cx);
        #[cfg(not(windows))]
        if let Err(err) = cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(CJK_FONT)]) {
            tracing::warn!("CJK fallback: {err}");
        }
        let model = cx.new(|cx| Desktop::new(app_engine, api_error, tx, cx));
        let mut loaded = false;
        model.update(cx, |app, cx| {
            if !silent || app.tray.is_none() {
                if let Ok(views) = initial_rx.try_recv() {
                    app.apply_views(views, None, cx);
                    loaded = true;
                }
                app.show_main(cx);
            }
        });
        let ticker = model.clone();
        let watchdog = diagnostics::watchdog(engine_dir);
        cx.spawn(async move |cx| {
            loop {
                let _ = watchdog.try_send(());
                let delay = cx.update(|cx| {
                    ticker.update(cx, |app, cx| {
                        // Avoid requesting the initial snapshot up to three
                        // times while the first window and ticker start.
                        if !std::mem::take(&mut loaded) && !app.loading_views {
                            app.refresh(cx);
                        }
                        if (app.main.is_some() || !app.popups.is_empty())
                            && app.views.iter().any(|v| v.status == Status::Running)
                        {
                            66
                        } else {
                            600
                        }
                    })
                });
                cx.background_executor().timer(Duration::from_millis(delay)).await;
            }
        })
        .detach();
        let on_quit = model.clone();
        cx.on_app_quit(move |cx| {
            on_quit.update(cx, |app, cx| {
                if app.dirty.is_some() {
                    app.save_settings(cx)
                }
            });
            async {}
        })
        .detach();
        // The Tokio engine and tray can wake GPUI even with zero open windows.
        cx.spawn(async move |cx| {
            while let Ok(signal) = rx.recv().await {
                cx.update(|cx| {
                    model.update(cx, |app, cx| {
                        match signal {
                            Signal::Quit => {
                                cx.quit();
                                return;
                            }
                            Signal::Show => app.show_main(cx),
                            Signal::Refresh => {}
                            Signal::RestoreFailed => app.toast(tr("无法恢复"), true),
                            Signal::OpenFailed(error) => {
                                app.toast(trf("打开失败：{}", &[&error]), true);
                                if app.main.is_none() {
                                    app.show_main(cx);
                                }
                            }
                            Signal::Cache(report) => {
                                app.cache = Some(report);
                                app.loading_cache = false;
                            }
                            Signal::Folder(cache, path) => {
                                if cache {
                                    app.draft.cache_dir = Some(path);
                                } else {
                                    app.draft.download_dir = path;
                                }
                                app.save_settings(cx);
                            }
                            Signal::Geo(host, geo) => {
                                app.geo.insert(host, geo);
                            }
                        }
                        app.refresh(cx);
                    })
                });
            }
        })
        .detach();
    });
    rt.block_on(engine.shutdown());
}
