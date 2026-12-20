use crate::config::Settings;
use crate::download::{self, part_path, Shared, PART_EXT};
use crate::error::{DlError, DlResult, ErrorKind};
use crate::lang::{tr, trf};
use crate::limiter::Limiter;
use crate::probe::{sanitize_filename, ProbeInfo};
use crate::request::RequestSpec;
use crate::route::{detect_local_proxies, HostStat, RouteManager};
use crate::task::*;
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use uuid::Uuid;

/// Browser hand-off popups: shown as soon as a download arrives, bound to a task once the
/// probe accepts it, or dropped when the browser keeps the download.
#[derive(Clone, Debug)]
pub enum PopupEvent {
    Pending { key: Uuid, filename: String, size: Option<u64>, host: String },
    Bound { key: Uuid, id: Uuid, existed: bool },
    Dropped { key: Uuid },
    /// Hand-off failed; the browser keeps the download. `reason` is shown to the user.
    Failed { key: Uuid, reason: String },
}

pub struct RunHandle {
    pub shared: Arc<Shared>,
    pub join: Option<tokio::task::JoinHandle<()>>,
}

pub struct TaskEntry {
    pub rec: Mutex<TaskRecord>,
    pub run: Mutex<Option<RunHandle>>,
    operation: tokio::sync::Mutex<()>,
    completed_view: Mutex<Option<Arc<TaskView>>>,
}

impl TaskEntry {
    fn new(rec: TaskRecord) -> Arc<Self> {
        Arc::new(Self {
            rec: Mutex::new(rec),
            run: Mutex::new(None),
            operation: tokio::sync::Mutex::new(()),
            completed_view: Mutex::new(None),
        })
    }

    pub fn with<R>(&self, f: impl FnOnce(&mut TaskRecord) -> R) -> R {
        let mut record = self.rec.lock();
        if record.status == Status::Completed {
            self.completed_view.lock().take();
        }
        f(&mut record)
    }

    pub fn snapshot_record(&self) -> TaskRecord {
        self.rec.lock().clone()
    }

    pub fn log(&self, s: impl Into<String>) {
        let mut r = self.rec.lock();
        if r.status == Status::Completed {
            self.completed_view.lock().take();
        }
        r.log.push(LogLine { at: now_secs(), text: s.into() });
        if r.log.len() > 60 {
            let n = r.log.len() - 60;
            r.log.drain(..n);
        }
    }

    fn shared(&self) -> Option<Arc<Shared>> {
        self.run.lock().as_ref().map(|h| h.shared.clone())
    }

    /// Record with live progress folded in, ready to persist.
    fn persistable(&self) -> TaskRecord {
        let mut r = self.rec.lock().clone();
        if let Some(sh) = self.shared() {
            if let Some(t) = sh.table.lock().as_ref() {
                if r.ranges && !sh.single.load(Ordering::Relaxed) {
                    r.remaining = Some(t.remaining());
                }
                r.downloaded = t.downloaded();
            }
        }
        r
    }
}

#[derive(Clone, Debug)]
pub struct Notice {
    pub at: u64,
    pub text: String,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
struct State {
    tasks: Vec<TaskRecord>,
    deleted: Vec<DeletedRecord>,
}

// Only the running updater owns these downloads. On Windows the installer
// can terminate the app before the final task status reaches disk.
fn is_installer(source: &str, dir: &Path, updates: &Path) -> bool {
    source == "updater" && dir == updates
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheKind {
    Active,
    Deleted,
    Orphan,
}

#[derive(Clone, Debug)]
pub struct CacheItem {
    pub path: PathBuf,
    pub bytes: u64,
    pub kind: CacheKind,
    pub modified: u64,
    pub task: Option<Uuid>,
}

#[derive(Clone, Debug, Default)]
pub struct CacheReport {
    pub items: Vec<CacheItem>,
    pub active_bytes: u64,
    pub deleted_bytes: u64,
    pub orphan_bytes: u64,
    pub missing_files: usize,
    pub free_space: Option<u64>,
}

pub struct Inner {
    pub settings: RwLock<Settings>,
    pub data_dir: PathBuf,
    state_cipher: crate::secure_state::StateCipher,
    api_token: String,
    // Hold for the entire engine lifetime, including background workers.
    _instance_lock: std::fs::File,
    show_requested: std::sync::atomic::AtomicBool,
    pub tasks: RwLock<Vec<Arc<TaskEntry>>>,
    pub deleted: Mutex<Vec<DeletedRecord>>,
    deleted_revision: AtomicU64,
    pub routes: RouteManager,
    pub limiter: Limiter,
    pub conn_budget: Arc<Semaphore>,
    budget_size: Mutex<usize>,
    dirty: AtomicBool,
    save_lock: Mutex<()>,
    schedule_lock: Mutex<()>,
    pub(crate) path_lock: Mutex<()>,
    // A checkpoint during a slow Shell operation must still contain the
    // affected records until the result of the operation is known.
    removing: Mutex<HashMap<Uuid, Arc<TaskEntry>>>,
    slot_available: tokio::sync::Notify,
    shutting_down: AtomicBool,
    pub notices: Mutex<VecDeque<Notice>>,
    popups: Mutex<VecDeque<PopupEvent>>,
    waker: RwLock<Option<Arc<dyn Fn() + Send + Sync>>>,
    detecting: AtomicBool,
    browsers_seen: Mutex<HashMap<String, u64>>,
    /// Tasks are spawned here, so sync calls from non-runtime threads (the UI) work.
    rt: tokio::runtime::Handle,
}

impl Inner {
    pub(crate) fn path_taken(&self, except: Uuid, path: &Path) -> bool {
        let matches = |t: &Arc<TaskEntry>| {
            let r = t.rec.lock();
            r.id != except && r.path.as_deref() == Some(path)
        };
        self.tasks.read().iter().any(matches)
            || self.removing.lock().values().any(matches)
            || self.deleted.lock().iter().any(|d| d.rec.status != Status::Completed && d.rec.path.as_deref() == Some(path))
    }

    pub fn taken_paths(&self, except: Uuid) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = self
            .tasks
            .read()
            .iter()
            .filter_map(|t| {
                let r = t.rec.lock();
                if r.id == except { None } else { r.path.clone() }
            })
            .collect();
        v.extend(self.removing.lock().values().filter_map(|t| t.rec.lock().path.clone()));
        v.extend(self.deleted.lock().iter().filter(|d| d.rec.status != Status::Completed).filter_map(|d| d.rec.path.clone()));
        v
    }

    fn notify(&self, text: impl Into<String>, error: Option<String>) {
        let mut n = self.notices.lock();
        n.push_back(Notice { at: now_secs(), text: text.into(), error });
        while n.len() > 20 {
            n.pop_front();
        }
    }

    fn find(&self, id: Uuid) -> Option<Arc<TaskEntry>> {
        self.tasks.read().iter().find(|t| t.rec.lock().id == id).cloned()
    }

    fn finish(&self, entry: &Arc<TaskEntry>, sh: &Arc<Shared>, res: DlResult<download::Outcome>, started: std::time::Instant) {
        let reason = sh.stop.load(Ordering::Relaxed);
        let live = {
            let t = sh.table.lock();
            t.as_ref().map(|t| (t.remaining(), t.downloaded(), t.splits))
        };
        let mut r = entry.rec.lock();
        r.elapsed_secs += started.elapsed().as_secs_f64();
        r.transfer = std::mem::take(&mut *sh.transfer.lock());
        if let Some((rem, done, splits)) = &live {
            r.splits = *splits;
            if r.ranges && !sh.single.load(Ordering::Relaxed) {
                r.remaining = Some(rem.clone());
            } else {
                r.remaining = None;
            }
            r.downloaded = *done;
        }
        match res {
            Ok(out) => {
                r.status = Status::Completed;
                r.error = None;
                r.remaining = None;
                r.downloaded = out.size;
                r.size = Some(out.size);
                r.path = Some(out.final_path);
                r.finished_at = Some(now_secs());
                r.next_retry_at = None;
                let name = r.filename.clone();
                drop(r);
                self.notify(trf("下载完成 {0}", &[&name]), None);
            }
            Err(e) if e.kind == ErrorKind::Cancelled || reason != StopReason::None as u8 => {
                r.status = if reason == StopReason::Shutdown as u8 { Status::Queued } else { Status::Paused };
            }
            Err(e) => {
                let settings = self.settings.read();
                r.status = Status::Failed;
                r.error = Some(TaskError { kind: e.kind, message: e.message.clone(), at: now_secs(), status: e.status, routes: e.routes.clone() });
                if e.kind.retryable() && r.auto_retries < settings.task_auto_retries {
                    let wait = [15u64, 60, 180, 600, 1800][(r.auto_retries as usize).min(4)];
                    r.next_retry_at = Some(now_secs() + wait);
                } else {
                    r.next_retry_at = None;
                }
                let reason = crate::error::summary(e.kind, e.status, &e.message);
                let line = trf("失败: {0}", &[&reason]);
                r.log.push(LogLine { at: now_secs(), text: line });
                let name = r.filename.clone();
                drop(r);
                self.notify(trf("下载失败 {0}", &[&name]), Some(reason));
            }
        }
        *entry.run.lock() = None;
        self.dirty.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone)]
pub struct Engine {
    pub inner: Arc<Inner>,
}

fn atomic_write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

fn read_json<T: for<'de> Deserialize<'de>>(p: &Path) -> Option<T> {
    let s = std::fs::read(p).ok()?;
    serde_json::from_slice(&s).ok()
}

pub fn default_data_dir() -> PathBuf {
    directories::ProjectDirs::from("dev", "gagadown", "GagaDown")
        .map(|d| d.data_dir().to_path_buf())
        .unwrap_or_else(|| std::env::temp_dir().join("gagadown"))
}

/// Owns the instance lock during the handoff from the UI to the loader.
pub struct EngineStartup {
    data_dir: PathBuf,
    instance_lock: std::fs::File,
    settings: Settings,
}

impl EngineStartup {
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Load the task history and start scheduling inside a Tokio runtime.
    pub fn start(self) -> DlResult<Engine> {
        let Self { data_dir, instance_lock, settings } = self;
        let state_cipher = crate::secure_state::StateCipher::load_or_create()
            .map_err(|e| DlError::new(ErrorKind::Io, trf("无法安全访问系统密钥环，GaGaDown 未读取任务记录：{0}", &[&e])))?;
        let api_token = crate::secure_state::load_or_create_api_token()
            .map_err(|e| DlError::new(ErrorKind::Io, trf("无法创建浏览器插件配对密钥：{0}", &[&e])))?;
        let state_path = data_dir.join("state.json");
        let state: State = if state_path.exists() {
            let stored = std::fs::read(&state_path)?;
            let (plain, encrypted) = state_cipher.decrypt_or_legacy(&stored)
                .map_err(|e| DlError::new(ErrorKind::Io, trf("任务记录解密失败：{0}", &[&e])))?;
            let state: State = serde_json::from_slice(&plain)
                .map_err(|e| DlError::new(ErrorKind::Io, trf("任务记录格式无效：{0}", &[&e])))?;
            if !encrypted {
                let ciphered = state_cipher.encrypt(&plain)
                    .map_err(|e| DlError::new(ErrorKind::Io, trf("无法加密旧任务记录：{0}", &[&e])))?;
                atomic_write(&state_path, &ciphered)?;
            }
            state
        } else {
            State::default()
        };
        let hosts: HashMap<String, HostStat> = read_json(&data_dir.join("hosts.json")).unwrap_or_default();
        let routes = RouteManager::new(settings.proxy.clone())?;
        *routes.hosts.lock() = hosts;
        let updates = data_dir.join("updates");
        let tasks = state
            .tasks
            .into_iter()
            // Older versions persisted in-flight installers as ordinary downloads.
            .filter(|r| !is_installer(&r.source, &r.dir, &updates))
            .map(|mut r| {
                if r.status == Status::Running {
                    r.status = Status::Queued;
                }
                TaskEntry::new(r)
            })
            .collect();
        download::set_cache_dir(settings.cache_dir.clone());
        let total = settings.max_connections_total;
        let inner = Arc::new(Inner {
            limiter: Limiter::new(settings.speed_limit),
            conn_budget: Arc::new(Semaphore::new(total)),
            budget_size: Mutex::new(total),
            settings: RwLock::new(settings),
            data_dir,
            state_cipher,
            api_token,
            _instance_lock: instance_lock,
            show_requested: std::sync::atomic::AtomicBool::new(false),
            tasks: RwLock::new(tasks),
            deleted: Mutex::new(state.deleted),
            deleted_revision: AtomicU64::new(1),
            routes,
            dirty: AtomicBool::new(false),
            save_lock: Mutex::new(()),
            schedule_lock: Mutex::new(()),
            path_lock: Mutex::new(()),
            removing: Default::default(),
            slot_available: tokio::sync::Notify::new(),
            shutting_down: AtomicBool::new(false),
            notices: Mutex::new(VecDeque::new()),
            popups: Mutex::new(VecDeque::new()),
            waker: RwLock::new(None),
            detecting: AtomicBool::new(false),
            browsers_seen: Mutex::new(HashMap::new()),
            rt: tokio::runtime::Handle::current(),
        });
        let engine = Engine { inner };
        engine.spawn_scheduler();
        if engine.settings().proxy.auto_detect {
            engine.detect_proxies();
        }
        Ok(engine)
    }
}

impl Engine {
    /// Must be called inside a tokio runtime.
    pub fn new(data_dir: Option<PathBuf>) -> DlResult<Self> {
        Self::acquire(data_dir)?.start()
    }

    /// Check for an existing instance before initializing the window system.
    pub fn acquire(data_dir: Option<PathBuf>) -> DlResult<EngineStartup> {
        let data_dir = data_dir.unwrap_or_else(default_data_dir);
        std::fs::create_dir_all(&data_dir)?;
        // Lock before reading state or spawning the scheduler. GUI autostart,
        // manual launches and CLI serve must never own the same tasks twice.
        let instance_lock = std::fs::OpenOptions::new()
            .create(true).truncate(false).read(true).write(true)
            .open(data_dir.join("engine.lock"))?;
        fs4::FileExt::try_lock(&instance_lock)
            .map_err(|e| DlError::new(ErrorKind::AlreadyRunning, trf("GaGaDown 已在运行：{0}", &[&e])))?;
        let settings: Settings = read_json::<Settings>(&data_dir.join("settings.json")).unwrap_or_default().sanitized();
        crate::lang::set_pref(settings.language);
        Ok(EngineStartup { data_dir, instance_lock, settings })
    }

    pub fn data_dir(&self) -> &Path {
        &self.inner.data_dir
    }

    pub fn extension_api_token(&self) -> &str {
        &self.inner.api_token
    }

    /// Records a ping from the browser extension running in `kind` (`chrome`, `edge`).
    pub fn browser_seen(&self, kind: &str) {
        self.inner.browsers_seen.lock().insert(kind.to_string(), now_secs());
    }

    /// Unix time of the extension's last ping from `kind`.
    pub fn browser_last_seen(&self, kind: &str) -> Option<u64> {
        self.inner.browsers_seen.lock().get(kind).copied()
    }

    pub fn settings(&self) -> Settings {
        self.inner.settings.read().clone()
    }

    pub fn set_settings(&self, s: Settings) -> DlResult<()> {
        let s = s.sanitized();
        crate::lang::set_pref(s.language);
        download::set_cache_dir(s.cache_dir.clone());
        let old = self.settings();
        self.inner.limiter.set_rate(s.speed_limit);
        if old.proxy.proxies != s.proxy.proxies || old.proxy.mode != s.proxy.mode || old.proxy.use_system != s.proxy.use_system || old.proxy.auto_detect != s.proxy.auto_detect || old.proxy.hedge_delay_ms != s.proxy.hedge_delay_ms {
            self.inner.routes.update_settings(s.proxy.clone())?;
        }
        {
            let mut size = self.inner.budget_size.lock();
            if s.max_connections_total > *size {
                self.inner.conn_budget.add_permits(s.max_connections_total - *size);
            } else if s.max_connections_total < *size {
                self.inner.conn_budget.forget_permits(*size - s.max_connections_total);
            }
            *size = s.max_connections_total;
        }
        *self.inner.settings.write() = s.clone();
        let data = serde_json::to_vec_pretty(&s).unwrap_or_default();
        atomic_write(&self.inner.data_dir.join("settings.json"), &data)?;
        Ok(())
    }

    pub fn detect_proxies(&self) {
        if self.inner.detecting.swap(true, Ordering::AcqRel) {
            return;
        }
        let inner = self.inner.clone();
        self.inner.rt.spawn(async move {
            let found = detect_local_proxies().await;
            let _ = inner.routes.set_detected(found);
            inner.detecting.store(false, Ordering::Release);
        });
    }

    pub fn is_detecting(&self) -> bool {
        self.inner.detecting.load(Ordering::Relaxed)
    }

    pub fn detected_proxies(&self) -> Vec<String> {
        self.inner.routes.detected()
    }

    pub fn route_names(&self) -> Vec<String> {
        self.inner.routes.ordered(None).iter().map(|r| r.name.clone()).collect()
    }

    /// Called from any thread whenever the UI has something new to show.
    pub fn set_waker(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.inner.waker.write() = Some(Arc::new(f));
    }

    pub fn push_popup(&self, ev: PopupEvent) {
        self.inner.popups.lock().push_back(ev);
        if let Some(w) = self.inner.waker.read().clone() {
            w();
        }
    }

    /// A second launch asks the running instance to bring its window forward.
    pub fn request_show(&self) {
        self.inner.show_requested.store(true, Ordering::SeqCst);
        if let Some(wake) = self.inner.waker.read().clone() {
            wake();
        }
    }

    pub fn take_show_request(&self) -> bool {
        self.inner.show_requested.swap(false, Ordering::SeqCst)
    }

    pub fn take_popups(&self) -> Vec<PopupEvent> {
        self.inner.popups.lock().drain(..).collect()
    }

    pub fn take_notices(&self) -> Vec<Notice> {
        self.inner.notices.lock().drain(..).collect()
    }

    fn spawn_scheduler(&self) {
        let eng = self.clone();
        self.inner.rt.spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(400));
            let mut n: u64 = 0;
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut maintenance: Option<tokio::task::JoinHandle<()>> = None;
            let mut checkpoint: Option<tokio::task::JoinHandle<()>> = None;
            loop {
                tokio::select! {
                    _ = eng.inner.slot_available.notified() => {
                        if eng.inner.shutting_down.load(Ordering::Acquire) {
                            break;
                        }
                        eng.schedule();
                        continue;
                    }
                    _ = tick.tick() => {}
                }
                n += 1;
                eng.schedule();
                if n % 5 == 0 && checkpoint.as_ref().is_none_or(|j| j.is_finished()) {
                    let running = eng.inner.tasks.read().iter().any(|t| t.run.lock().is_some());
                    if eng.inner.dirty.swap(false, Ordering::Relaxed) || running {
                        let writer = eng.clone();
                        checkpoint = Some(tokio::task::spawn_blocking(move || {
                            if let Err(error) = writer.save() {
                                writer.inner.dirty.store(true, Ordering::Relaxed);
                                tracing::warn!("checkpoint failed: {error}");
                            }
                        }));
                    }
                }
                // Defer the first directory walk until after the startup burst.
                if n % 150 == 15 && maintenance.as_ref().is_none_or(|j| j.is_finished()) {
                    let worker = eng.clone();
                    maintenance = Some(tokio::task::spawn_blocking(move || worker.housekeeping()));
                }
            }
        });
    }

    fn schedule(&self) {
        // A simultaneous add, resume or task completion cannot reserve
        // the same free slots twice.
        let _scheduling = self.inner.schedule_lock.lock();
        if self.inner.shutting_down.load(Ordering::Acquire) { return; }
        let max = self.inner.settings.read().max_concurrent_tasks;
        let now = now_secs();
        let tasks = self.inner.tasks.read();
        let mut running = 0;
        let mut queued = Vec::new();
        for t in tasks.iter() {
            if t.run.lock().is_some() {
                running += 1;
                continue;
            }
            let mut r = t.rec.lock();
            if r.status == Status::Failed {
                if let Some(at) = r.next_retry_at {
                    if at <= now {
                        r.next_retry_at = None;
                        r.auto_retries += 1;
                        r.status = Status::Queued;
                        let line = trf("自动重试（第 {0} 次）", &[&r.auto_retries]);
                        r.log.push(LogLine { at: now, text: line });
                    }
                }
            }
            if r.status == Status::Queued && queued.len() < max {
                queued.push(t.clone());
            }
        }
        for t in queued.into_iter().take(max.saturating_sub(running)) {
            self.start(t);
        }
    }

    fn start(&self, entry: Arc<TaskEntry>) {
        let Ok(_operation) = entry.operation.try_lock() else { return };
        if entry.rec.lock().status != Status::Queued || entry.run.lock().is_some() {
            return;
        }
        let sh = Arc::new(Shared::new());
        entry.with(|r| {
            r.status = Status::Running;
            r.error = None;
        });
        let inner = self.inner.clone();
        let e = entry.clone();
        let s = sh.clone();
        let mut run = entry.run.lock();
        *run = Some(RunHandle { shared: sh, join: None });
        let join = self.inner.rt.spawn(async move {
            let started = std::time::Instant::now();
            let res = download::run(inner.clone(), e.clone(), s.clone()).await;
            inner.finish(&e, &s, res, started);
            inner.slot_available.notify_one();
            if let Some(wake) = inner.waker.read().clone() {
                wake();
            }
        });
        if let Some(h) = run.as_mut() {
            h.join = Some(join);
        }
    }

    pub fn save(&self) -> DlResult<()> {
        // Snapshot and rename as a unit. Concurrent removals and checkpoints
        // must never race over the same temporary file or publish stale data.
        let _save = self.inner.save_lock.lock();
        let updates = self.data_dir().join("updates");
        let live = self.inner.tasks.read();
        let pending = self.inner.removing.lock();
        let tasks: Vec<TaskRecord> = live.iter().chain(pending.values())
            .map(|t| t.persistable())
            .filter(|r| !is_installer(&r.source, &r.dir, &updates))
            .collect();
        let deleted = self.inner.deleted.lock().clone();
        drop(pending);
        drop(live);
        let st = State { tasks, deleted };
        let plain = serde_json::to_vec(&st).map_err(|e| DlError::new(ErrorKind::Io, e.to_string()))?;
        let data = self.inner.state_cipher.encrypt(&plain)
            .map_err(|e| DlError::new(ErrorKind::Io, trf("任务记录加密失败：{0}", &[&e])))?;
        atomic_write(&self.inner.data_dir.join("state.json"), &data)?;
        let hosts = self.inner.routes.hosts.lock().clone();
        let data = serde_json::to_vec(&hosts).unwrap_or_default();
        atomic_write(&self.inner.data_dir.join("hosts.json"), &data)?;
        Ok(())
    }

    fn housekeeping(&self) {
        let s = self.settings();
        let now = now_secs();
        let expired: Vec<Uuid> = self
            .inner
            .deleted
            .lock()
            .iter()
            .filter(|d| now.saturating_sub(d.deleted_at) > s.deleted_retention_days * 86400)
            .map(|d| d.rec.id)
            .collect();
        for id in expired {
            self.purge_deleted(Some(id));
        }
        if s.orphan_auto_clean_days > 0 {
            let rep = self.scan_cache(false);
            for it in rep.items.iter().filter(|i| i.kind == CacheKind::Orphan) {
                if now.saturating_sub(it.modified) > s.orphan_auto_clean_days * 86400 {
                    let _ = std::fs::remove_file(&it.path);
                }
            }
        }
    }

    // ---- task operations ----

    pub async fn probe(&self, spec: &RequestSpec) -> DlResult<ProbeInfo> {
        let ua = self.inner.settings.read().user_agent.clone();
        let (r, info, response) = self.inner.routes.resolve_stream(spec, &spec.url, &ua, None).await?;
        self.inner.routes.stash(spec, &ua, &r, &info, response);
        Ok(info)
    }

    fn prepare(&self, req: AddRequest, probe: Option<&ProbeInfo>) -> DlResult<TaskRecord> {
        let url = if req.url.len() == req.url.trim().len() { req.url } else { req.url.trim().to_owned() };
        let parsed = url::Url::parse(&url).map_err(|e| DlError::new(ErrorKind::Other, trf("链接无效: {0}", &[&e])))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(DlError::new(ErrorKind::Other, tr("只支持 http/https 链接")));
        }
        let filename = req
            .filename
            .filter(|s| !s.trim().is_empty())
            .or_else(|| probe.and_then(|p| p.filename.clone()))
            .map(|s| sanitize_filename(&s))
            .unwrap_or_default();
        let spec = RequestSpec {
            url,
            mirrors: req.mirrors,
            headers: req.headers,
            cookies: req.cookies,
            referrer: req.referrer,
            user_agent: req.user_agent,
        };

        Ok(TaskRecord {
            id: Uuid::new_v4(),
            spec,
            dir: req.dir.unwrap_or_else(|| self.inner.settings.read().download_dir.clone()),
            filename,
            path: None,
            // Size is only a hint until the download starts.
            size: None,
            ranges: probe.map(|p| p.ranges).unwrap_or(false),
            etag: None,
            last_modified: None,
            content_type: probe.and_then(|p| p.content_type.clone()),
            final_url: None,
            status: if req.start_paused { Status::Paused } else { Status::Queued },
            error: None,
            auto_retries: 0,
            next_retry_at: None,
            remaining: None,
            downloaded: 0,
            created_at: now_secs(),
            finished_at: None,
            sha256: req.sha256,
            route: probe.map(|p| p.route.clone()),
            route_latency_ms: probe.map(|p| p.latency_ms),
            elapsed_secs: 0.0,
            transfer: Vec::new(),
            splits: 0,
            source: req.source.unwrap_or_else(|| "manual".into()),
            log: Vec::new(),
        })
    }

    /// Parse pasted links before locking the list, index existing live tasks
    /// once, and dispatch the resulting queue in a single scheduler pass.
    pub fn add_urls(&self, urls: &[&str], start_paused: bool) -> Vec<DlResult<AddOutcome>> {
        if urls.is_empty() { return Vec::new(); }
        if let [url] = urls && !start_paused {
            return vec![self.add(AddRequest { url: (*url).to_owned(), ..Default::default() }, None)];
        }
        let prepared: Vec<_> = urls.iter().map(|url| {
            self.prepare(AddRequest { url: (*url).to_owned(), start_paused, ..Default::default() }, None)
        }).collect();
        let mut tasks = self.inner.tasks.write();
        let updates = self.data_dir().join("updates");
        let mut live = HashMap::new();
        for t in tasks.iter() {
            let r = t.rec.lock();
            if r.status != Status::Completed && !is_installer(&r.source, &r.dir, &updates) {
                live.entry(r.spec.url.clone()).or_insert_with(|| t.clone());
            }
        }
        let mut added = Vec::new();
        let mut changed = false;
        let results = prepared.into_iter().map(|rec| {
            let rec = rec?;
            if let Some(entry) = live.get(&rec.spec.url) {
                let mut r = entry.rec.lock();
                if r.status != Status::Completed {
                    if !start_paused && matches!(r.status, Status::Failed | Status::Paused) {
                        r.spec = rec.spec;
                        r.status = Status::Queued;
                        r.error = None;
                        r.next_retry_at = None;
                        changed = true;
                    }
                    return Ok(AddOutcome { id: r.id, existed: true, refreshed: false, filename: r.filename.clone() });
                }
            }
            let outcome = AddOutcome { id: rec.id, existed: false, refreshed: false, filename: rec.filename.clone() };
            let url = rec.spec.url.clone();
            let entry = TaskEntry::new(rec);
            live.insert(url, entry.clone());
            added.push(entry);
            changed = true;
            Ok(outcome)
        }).collect();
        tasks.splice(..0, added);
        drop(tasks);
        if changed {
            self.inner.dirty.store(true, Ordering::Relaxed);
            if !start_paused { self.schedule(); }
        }
        results
    }

    pub fn add(&self, req: AddRequest, probe: Option<&ProbeInfo>) -> DlResult<AddOutcome> {
        let allow_refresh = req.allow_refresh;
        let size = probe.and_then(|p| p.size).or(req.size_hint);
        let rec = self.prepare(req, probe)?;
        let mut tasks = self.inner.tasks.write();
        let updates = self.data_dir().join("updates");
        let installer = is_installer(&rec.source, &rec.dir, &updates);
        for t in tasks.iter() {
            let mut r = t.rec.lock();
            if installer != is_installer(&r.source, &r.dir, &updates) {
                continue;
            }
            if r.spec.url == rec.spec.url && r.status != Status::Completed {
                if matches!(r.status, Status::Failed | Status::Paused) {
                    r.spec = rec.spec;
                    r.status = Status::Queued;
                    r.error = None;
                }
                if r.status == Status::Queued {
                    self.inner.dirty.store(true, Ordering::Relaxed);
                    self.inner.slot_available.notify_one();
                }
                return Ok(AddOutcome { id: r.id, existed: true, refreshed: false, filename: r.filename.clone() });
            }
        }
        if allow_refresh && !installer && !rec.filename.is_empty() {
            for t in tasks.iter() {
                let mut r = t.rec.lock();
                if is_installer(&r.source, &r.dir, &updates) {
                    continue;
                }
                let stuck = r.status == Status::Failed || r.status == Status::Paused;
                let same_size = match (r.size, size) {
                    (Some(a), Some(b)) => a == b,
                    _ => false,
                };
                if stuck && same_size && r.filename.eq_ignore_ascii_case(&rec.filename) {
                    r.spec = rec.spec;
                    r.status = Status::Queued;
                    r.error = None;
                    r.auto_retries = 0;
                    r.log.push(LogLine { at: now_secs(), text: tr("已从浏览器续上新链接").into() });
                    self.inner.dirty.store(true, Ordering::Relaxed);
                    self.inner.slot_available.notify_one();
                    return Ok(AddOutcome { id: r.id, existed: true, refreshed: true, filename: r.filename.clone() });
                }
            }
        }

        let id = rec.id;
        let filename = rec.filename.clone();
        tasks.insert(0, TaskEntry::new(rec));
        drop(tasks);
        self.inner.dirty.store(true, Ordering::Relaxed);
        self.schedule();
        Ok(AddOutcome { id, existed: false, refreshed: false, filename })
    }

    fn pause_entry(t: &TaskEntry) {
        if let Some(sh) = t.shared() {
            sh.stop.store(StopReason::Pause as u8, Ordering::Relaxed);
            sh.cancel.cancel();
        }
        let mut r = t.rec.lock();
        if matches!(r.status, Status::Queued | Status::Running | Status::Failed) {
            r.status = Status::Paused;
            r.next_retry_at = None;
        }
    }

    pub fn pause(&self, id: Uuid) {
        if let Some(t) = self.inner.find(id) {
            Self::pause_entry(&t);
            self.inner.dirty.store(true, Ordering::Relaxed);
        }
    }

    fn queue_entry(t: &TaskEntry, failed_only: bool) -> bool {
        let Ok(_operation) = t.operation.try_lock() else { return false };
        let mut r = t.rec.lock();
        if r.status != Status::Failed && (failed_only || r.status != Status::Paused) {
            return false;
        }
        r.status = Status::Queued;
        r.error = None;
        r.next_retry_at = None;
        r.auto_retries = 0;
        true
    }

    pub fn resume(&self, id: Uuid) {
        if let Some(t) = self.inner.find(id) {
            Self::queue_entry(&t, false);
            self.schedule();
        }
    }

    pub fn pause_all(&self) {
        for t in self.inner.tasks.read().iter() {
            Self::pause_entry(t);
        }
        self.inner.dirty.store(true, Ordering::Relaxed);
    }

    fn queue_all(&self, failed_only: bool) {
        let mut changed = false;
        for t in self.inner.tasks.read().iter() {
            changed |= Self::queue_entry(t, failed_only);
        }
        if changed {
            self.inner.dirty.store(true, Ordering::Relaxed);
            self.schedule();
        }
    }

    pub fn resume_all(&self) {
        self.queue_all(false);
    }

    /// Restart from zero, discarding partial data.
    pub async fn redownload(&self, id: Uuid) {
        let Some(t) = self.inner.find(id) else { return };
        let _operation = t.operation.lock().await;
        if !self.stop_and_wait(&t, StopReason::Pause).await {
            return;
        }
        let path = t.rec.lock().path.clone();
        if let Some(path) = path {
            let _ = tokio::task::spawn_blocking(move || std::fs::remove_file(part_path(&path))).await;
        }
        t.with(|r| {
            if r.status == Status::Completed {
                r.path = None;
            }
            r.remaining = None;
            r.downloaded = 0;
            r.status = Status::Queued;
            r.error = None;
            r.finished_at = None;
            r.elapsed_secs = 0.0;
            r.transfer.clear();
            r.splits = 0;
        });
        drop(_operation);
        self.schedule();
    }

    async fn stop_and_wait(&self, t: &Arc<TaskEntry>, reason: StopReason) -> bool {
        // Prevent queued/failed tasks from restarting while their files are removed.
        t.with(|r| {
            if r.status != Status::Completed {
                r.status = Status::Paused;
            }
            r.next_retry_at = None;
        });
        let join = {
            let mut g = t.run.lock();
            g.as_mut().map(|h| {
                h.shared.stop.store(reason as u8, Ordering::Relaxed);
                h.shared.cancel.cancel();
                h.join.take()
            })
        };
        if let Some(Some(mut j)) = join {
            // Never detach a run and then unlink its open file. Preallocation
            // and blocking writes must finish before Windows can reclaim it.
            if tokio::time::timeout(Duration::from_secs(10), &mut j).await.is_err() {
                self.inner.notify(tr("正在等待磁盘操作结束，结束后将自动继续；无需再次点击"), None);
                let _ = j.await;
            }
        }
        // Another operation may already be waiting for this run. Never unlink
        // its files while it still owns them.
        t.run.lock().is_none()
    }

    pub async fn remove(&self, id: Uuid, mode: RemoveMode) {
        self.remove_many(&[id], mode).await;
    }

    pub async fn remove_many(&self, ids: &[Uuid], mode: RemoveMode) {
        let requested: std::collections::HashSet<_> = ids.iter().copied().collect();
        let mut detached = Vec::new();
        {
            let mut tasks = self.inner.tasks.write();
            let mut pending = self.inner.removing.lock();
            let mut slot = 0;
            tasks.retain(|t| {
                let id = t.rec.lock().id;
                let take = requested.contains(&id);
                if take {
                    pending.insert(id, t.clone());
                    detached.push((t.clone(), slot));
                }
                slot += 1;
                !take
            });
        }
        if detached.is_empty() {
            return;
        }
        // Stop all selected transfers promptly even when one writer is slow.
        for (t, _) in &detached {
            if let Some(sh) = t.shared() {
                sh.stop.store(StopReason::Remove as u8, Ordering::Relaxed);
                sh.cancel.cancel();
            }
        }
        let mut removed = Vec::new();
        let mut finished = Vec::new();
        for (t, slot) in detached {
            let id = t.rec.lock().id;
            if let Ok(record) = self.remove_detached(t, slot, mode).await {
                finished.push(id);
                removed.extend(record);
            }
        }
        {
            let mut pending = self.inner.removing.lock();
            for id in &finished {
                pending.remove(id);
            }
            if !removed.is_empty() {
                self.inner.deleted.lock().splice(..0, removed);
                self.inner.deleted_revision.fetch_add(1, Ordering::Release);
            }
        }
        let writer = self.clone();
        let saved = tokio::task::spawn_blocking(move || writer.save()).await;
        if !matches!(saved, Ok(Ok(()))) {
            self.inner.dirty.store(true, Ordering::Relaxed);
        }
    }

    async fn remove_detached(&self, t: Arc<TaskEntry>, slot: usize, mode: RemoveMode) -> Result<Option<DeletedRecord>, ()> {
        let reattach = |why: String| {
            t.log(trf("删除失败，已恢复任务以便重试: {0}", &[&why]));
            self.inner.notify(tr("删除失败"), Some(why.to_string()));
            let mut tasks = self.inner.tasks.write();
            self.inner.removing.lock().remove(&t.rec.lock().id);
            let i = slot.min(tasks.len());
            tasks.insert(i, t.clone());
            drop(tasks);
            self.inner.dirty.store(true, Ordering::Relaxed);
        };
        let _operation = t.operation.lock().await;
        if !self.stop_and_wait(&t, StopReason::Remove).await {
            reattach(tr("任务仍在运行").into());
            return Err(());
        }
        let rec = t.persistable();
        if mode == RemoveMode::KeepFiles {
            return Ok(Some(DeletedRecord { rec, deleted_at: now_secs(), mode }));
        }
        let path = rec.path.clone();
        let complete = rec.status == Status::Completed;
        let cleanup = tokio::task::spawn_blocking(move || -> Result<(), String> {
            if let Some(p) = &path {
                match mode {
                    RemoveMode::KeepFiles => {}
                    RemoveMode::TrashFiles => {
                        // Incomplete downloads have only a partial file. Do not
                        // leave it behind until the user deletes the record again.
                        let path = if complete { p.clone() } else { part_path(p) };
                        if path.try_exists().map_err(|e| e.to_string())? {
                            trash::delete(&path).map_err(|e| e.to_string())?;
                        }
                    }
                    RemoveMode::DeleteFiles => {
                        for path in [part_path(p), p.clone()] {
                            match std::fs::remove_file(&path) {
                                Ok(()) => {}
                                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                                Err(e) => return Err(format!("{}: {e}", path.display())),
                            }
                        }
                    }
                }
            }
            Ok(())
        }).await.unwrap_or_else(|e| Err(e.to_string()));
        if let Err(e) = cleanup {
            reattach(e);
            return Err(());
        }
        Ok((mode != RemoveMode::DeleteFiles).then(|| DeletedRecord { rec, deleted_at: now_secs(), mode }))
    }

    pub fn restore(&self, id: Uuid) -> bool {
        let rec = {
            let mut d = self.inner.deleted.lock();
            let Some(i) = d.iter().position(|x| x.rec.id == id) else { return false };
            self.inner.deleted_revision.fetch_add(1, Ordering::Release);
            d.remove(i).rec
        };
        let mut rec = rec;
        let part_ok = rec.path.as_ref().map(|p| part_path(p).exists()).unwrap_or(false);
        let file_ok = rec.path.as_ref().map(|p| p.exists()).unwrap_or(false);
        if rec.status == Status::Completed {
            if !file_ok {
                rec.status = Status::Paused;
                rec.path = None;
                rec.remaining = None;
                rec.downloaded = 0;
                rec.finished_at = None;
            }
        } else {
            if !part_ok {
                rec.remaining = None;
                rec.downloaded = 0;
                rec.path = None;
            }
            rec.status = Status::Paused;
        }
        rec.log.push(LogLine { at: now_secs(), text: tr("已从最近删除恢复").into() });
        self.inner.tasks.write().insert(0, TaskEntry::new(rec));
        self.inner.dirty.store(true, Ordering::Relaxed);
        true
    }

    /// Empty the recently-deleted list; `mode` decides what happens to files still on disk.
    pub fn clear_deleted(&self, mode: RemoveMode) {
        if mode != RemoveMode::KeepFiles {
            let files: Vec<PathBuf> = self.inner.deleted.lock().iter().filter_map(|d| d.rec.path.clone()).collect();
            for p in files.into_iter().filter(|p| p.is_file()) {
                if self.inner.tasks.read().iter().any(|t| t.rec.lock().path.as_ref() == Some(&p)) {
                    continue;
                }
                // Never escalate a failed recycle request to permanent deletion.
                let result = match mode {
                    RemoveMode::TrashFiles => trash::delete(&p).map_err(|e| e.to_string()),
                    RemoveMode::DeleteFiles => std::fs::remove_file(&p).map_err(|e| e.to_string()),
                    RemoveMode::KeepFiles => continue,
                };
                if let Err(error) = result {
                    self.inner.notify(tr("删除失败"), Some(error.to_string()));
                    return;
                }
            }
        }
        self.purge_deleted(None);
        let _ = self.save();
    }

    /// Drop deleted records for good, removing their leftover partial files.
    pub fn purge_deleted(&self, id: Option<Uuid>) {
        let gone: Vec<DeletedRecord> = {
            let mut d = self.inner.deleted.lock();
            let (gone, keep): (Vec<_>, Vec<_>) = d.drain(..).partition(|x| id.map(|i| i == x.rec.id).unwrap_or(true));
            *d = keep;
            if !gone.is_empty() { self.inner.deleted_revision.fetch_add(1, Ordering::Release); }
            gone
        };
        for g in gone {
            if let Some(p) = &g.rec.path {
                let part = part_path(p);
                let still_used = self.inner.tasks.read().iter().any(|t| t.rec.lock().path.as_ref() == Some(p));
                if !still_used {
                    let _ = std::fs::remove_file(part);
                }
            }
        }
        self.inner.dirty.store(true, Ordering::Relaxed);
    }

    pub fn set_filename(&self, id: Uuid, name: &str) {
        let Some(t) = self.inner.find(id) else { return };
        t.with(|r| {
            if r.path.is_none() {
                r.filename = sanitize_filename(name);
            }
        });
    }

    pub fn retry_failed(&self) {
        self.queue_all(true);
    }

    pub async fn shutdown(&self) {
        self.inner.shutting_down.store(true, Ordering::Release);
        self.inner.slot_available.notify_one();
        let tasks = self.inner.tasks.read().clone();
        let mut joins = Vec::new();
        for t in &tasks {
            let mut g = t.run.lock();
            if let Some(h) = g.as_mut() {
                h.shared.stop.store(StopReason::Shutdown as u8, Ordering::Relaxed);
                h.shared.cancel.cancel();
                if let Some(j) = h.join.take() {
                    joins.push(j);
                }
            }
        }
        for j in joins {
            let _ = tokio::time::timeout(Duration::from_secs(5), j).await;
        }
        let _ = self.save();
    }

    // ---- views ----

    pub fn view(&self, id: Uuid, seg_detail: usize) -> Option<TaskView> {
        self.inner.find(id).map(|t| view_of(&t, seg_detail, true))
    }

    pub fn views(&self, seg_detail: usize) -> Vec<TaskView> {
        let tasks = self.inner.tasks.read().clone();
        tasks.iter().map(|t| view_of(t, seg_detail, true)).collect()
    }

    /// Snapshot for the desktop. The caller checks completed files separately
    /// so a disconnected volume cannot delay live progress or the first frame.
    pub fn progress_views(&self, seg_detail: usize) -> Vec<TaskView> {
        let tasks = self.inner.tasks.read().clone();
        tasks.iter().map(|t| view_of(t, seg_detail, false)).collect()
    }

    /// Reuse immutable history across progress frames. The file check runs
    /// separately so an unavailable drive never blocks this snapshot.
    pub fn desktop_views(&self, seg_detail: usize, missing: &HashMap<Uuid, PathBuf>) -> Vec<Arc<TaskView>> {
        let tasks = self.inner.tasks.read().clone();
        tasks.iter().map(|t| {
            let r = t.rec.lock();
            if r.status != Status::Completed {
                drop(r);
                return Arc::new(view_of(t, seg_detail, false));
            }
            let mut cache = t.completed_view.lock();
            let v = cache.get_or_insert_with(|| Arc::new(record_view(&r, 0)));
            let gone = r.path.as_ref().is_none_or(|p| missing.get(&r.id) == Some(p));
            if gone != v.file_missing {
                Arc::make_mut(v).file_missing = gone;
            }
            v.clone()
        }).collect()
    }

    pub fn deleted_revision(&self) -> u64 {
        self.inner.deleted_revision.load(Ordering::Acquire)
    }

    pub fn deleted(&self) -> Vec<DeletedRecord> {
        self.inner.deleted.lock().clone()
    }

    pub fn cache_report(&self) -> CacheReport {
        self.scan_cache(true)
    }

    fn scan_cache(&self, check_missing: bool) -> CacheReport {
        let settings = self.settings();
        let mut rep = CacheReport::default();
        let mut active: HashMap<PathBuf, Uuid> = HashMap::new();
        let mut dirs: Vec<PathBuf> = vec![settings.download_dir.clone()];
        dirs.extend(settings.cache_dir.clone());
        let mut completed = Vec::new();
        for t in self.inner.tasks.read().iter() {
            let r = t.rec.lock();
            if !dirs.contains(&r.dir) {
                dirs.push(r.dir.clone());
            }
            if let Some(p) = &r.path {
                if r.status == Status::Completed {
                    if check_missing { completed.push(p.clone()); }
                } else {
                    active.insert(part_path(p), r.id);
                }
            }
        }
        // Filesystem probes can block on offline drives. Keep them outside
        // both the task list lock and each task record lock.
        rep.missing_files = completed.iter().filter(|p| !p.exists()).count();
        for t in self.inner.removing.lock().values() {
            let r = t.rec.lock();
            if let Some(p) = &r.path {
                active.insert(part_path(p), r.id);
            }
        }
        let mut deleted: HashMap<PathBuf, Uuid> = HashMap::new();
        for d in self.inner.deleted.lock().iter() {
            if !dirs.contains(&d.rec.dir) {
                dirs.push(d.rec.dir.clone());
            }
            if let Some(p) = &d.rec.path {
                deleted.insert(part_path(p), d.rec.id);
            }
        }
        for dir in dirs {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == PART_EXT).unwrap_or(false) {
                    let md = e.metadata().ok();
                    let bytes = md.as_ref().map(allocated_bytes).unwrap_or(0);
                    let modified = md
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    let (kind, task) = if let Some(id) = active.get(&p) {
                        (CacheKind::Active, Some(*id))
                    } else if let Some(id) = deleted.get(&p) {
                        (CacheKind::Deleted, Some(*id))
                    } else {
                        (CacheKind::Orphan, None)
                    };
                    match kind {
                        CacheKind::Active => rep.active_bytes += bytes,
                        CacheKind::Deleted => rep.deleted_bytes += bytes,
                        CacheKind::Orphan => rep.orphan_bytes += bytes,
                    }
                    rep.items.push(CacheItem { path: p, bytes, kind, modified, task });
                }
            }
        }
        rep.free_space = fs4::available_space(&settings.download_dir).ok();
        rep.items.sort_by(|a, b| b.bytes.cmp(&a.bytes));
        rep
    }

    pub fn clean_cache(&self, orphans: bool, deleted: bool) -> u64 {
        let rep = self.cache_report();
        let mut freed = 0;
        for it in rep.items {
            if (orphans && it.kind == CacheKind::Orphan) || (deleted && it.kind == CacheKind::Deleted) {
                if std::fs::remove_file(&it.path).is_ok() {
                    freed += it.bytes;
                }
            }
        }
        if deleted {
            self.purge_deleted(None);
        }
        freed
    }

    /// Remove completed tasks whose file has been moved or deleted outside the app.
    pub fn prune_missing(&self) -> usize {
        let mut missing = HashMap::new();
        let tasks = self.inner.tasks.read().clone();
        for t in tasks {
            let (id, path) = {
                let r = t.rec.lock();
                if r.status != Status::Completed { continue; }
                (r.id, r.path.clone())
            };
            if path.as_ref().is_none_or(|p| matches!(p.try_exists(), Ok(false))) {
                missing.insert(id, path);
            }
        }
        if missing.is_empty() {
            return 0;
        }
        let mut tasks = self.inner.tasks.write();
        let before = tasks.len();
        tasks.retain(|t| {
            let r = t.rec.lock();
            r.status != Status::Completed || missing.get(&r.id) != Some(&r.path)
        });
        self.inner.dirty.store(true, Ordering::Relaxed);
        before - tasks.len()
    }

    pub fn clear_completed(&self) {
        self.inner.tasks.write().retain(|t| t.rec.lock().status != Status::Completed);
        self.inner.dirty.store(true, Ordering::Relaxed);
    }

    pub fn total_speed(&self) -> f64 {
        self.inner.tasks.read().iter().filter_map(|t| t.shared()).map(|s| s.speed()).sum()
    }
}

#[cfg(unix)]
fn allocated_bytes(m: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    (m.blocks() * 512).min(m.len().max(m.blocks() * 512))
}

#[cfg(not(unix))]
fn allocated_bytes(m: &std::fs::Metadata) -> u64 {
    m.len()
}

fn record_view(r: &TaskRecord, seg_detail: usize) -> TaskView {
    let mut v = TaskView {
        id: r.id,
        filename: if r.filename.is_empty() { r.spec.url.clone() } else { r.filename.clone() },
        url: r.spec.url.clone(),
        // The server after redirects may differ from the original link we copy.
        host: r.final_url.as_deref().and_then(|url| reqwest::Url::parse(url).ok())
            .and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_else(|| r.spec.host()),
        dir: r.dir.clone(),
        path: r.path.clone(),
        size: r.size,
        downloaded: r.downloaded,
        speed: 0.0,
        eta_secs: None,
        status: r.status,
        phase: None,
        error: r.error.clone(),
        connections: 0,
        target: 0,
        segments: Vec::new(),
        splits: r.splits,
        transfer: r.transfer.clone(),
        history: Vec::new(),
        route: r.route.clone(),
        route_latency_ms: r.route_latency_ms,
        created_at: r.created_at,
        finished_at: r.finished_at,
        next_retry_at: r.next_retry_at,
        file_missing: false,
        ranges: r.ranges,
        avg_speed: if r.elapsed_secs > 0.5 { r.downloaded as f64 / r.elapsed_secs } else { 0.0 },
        elapsed_secs: r.elapsed_secs,
        log: r.log.clone(),
    };
    if let (Some(rem), Some(size)) = (&r.remaining, r.size) {
        if seg_detail > 0 && r.status != Status::Completed {
            let mut cur = 0;
            for (a, b) in rem {
                if *a > cur {
                    v.segments.push(SegView { start: cur, done: *a, end: *a, active: false });
                }
                v.segments.push(SegView { start: *a, done: *a, end: *b, active: false });
                cur = *b;
            }
            if cur < size {
                v.segments.push(SegView { start: cur, done: size, end: size, active: false });
            }
        }
    }
    v
}

pub(crate) fn view_of(t: &Arc<TaskEntry>, seg_detail: usize, check_path: bool) -> TaskView {
    let sh = t.shared();
    let mut v = record_view(&t.rec.lock(), seg_detail);
    // Filesystem calls can block on disconnected shares. Never hold the
    // task lock while checking a path.
    v.file_missing = v.status == Status::Completed && v.path.as_ref().is_none_or(|p| check_path && !p.exists());
    if let Some(sh) = sh {
        v.phase = Some(Phase::from_u8(sh.phase.load(Ordering::Relaxed)));
        v.speed = sh.speed();
        v.connections = sh.active.load(Ordering::Relaxed);
        v.target = sh.target.load(Ordering::Relaxed);
        v.history = sh.history.lock().iter().copied().collect();
        if seg_detail > 0 { v.transfer = sh.transfer.lock().clone(); }
        if let Some(rt) = sh.route.read().as_ref() {
            v.route = Some(rt.name.clone());
        }
        if let Some(tb) = sh.table.lock().as_ref() {
            v.downloaded = tb.downloaded();
            v.splits = tb.splits;
            v.size = Some(tb.size);
            if seg_detail > 0 {
                v.segments = tb.view(seg_detail).into_iter().map(|(s, d, e, a)| SegView { start: s, done: d, end: e, active: a }).collect();
            }
        } else if sh.single.load(Ordering::Relaxed) {
            v.downloaded = sh.stream_done.load(Ordering::Relaxed);
        }
        if let Some(size) = v.size {
            if v.speed > 1.0 {
                v.eta_secs = Some(((size.saturating_sub(v.downloaded)) as f64 / v.speed) as u64);
            }
        }
    }
    v
}
