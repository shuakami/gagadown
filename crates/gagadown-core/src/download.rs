//! One task's download run: route resolution, preallocation, worker pool with
//! work-stealing segments, hill-climbing concurrency control, straggler eviction,
//! mid-flight route failover, finalisation.
use crate::engine::{Inner, TaskEntry};
use crate::error::{DlError, DlResult, ErrorKind};
use crate::lang::{tr, trf};
use crate::probe::{parse_content_range, retry_after, sanitize_filename};
use crate::request::{is_baidu_pcs_host, is_baidu_pcs_url};
use crate::route::Route;
use crate::segments::Table;
use crate::task::{Phase, StopReason};
use futures_util::StreamExt;
use parking_lot::{Mutex, RwLock};
use std::collections::VecDeque;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

pub const PART_EXT: &str = "fdpart";
const WRITEBACK_INTERVAL: u64 = 128 << 20;
const FLUSH_AT: usize = 4 * 1024 * 1024;
const CHUNK_TIMEOUT: Duration = Duration::from_secs(15);
const STALL_TIMEOUT: Duration = Duration::from_secs(20);

/// Live state of a running task, shared by workers, controller and UI snapshots.
pub struct Shared {
    pub table: Mutex<Option<Table>>,
    pub target: AtomicUsize,
    pub active: AtomicUsize,
    pub cancel: CancellationToken,
    pub stop: AtomicU8,
    pub phase: AtomicU8,
    pub fatal: Mutex<Option<DlError>>,
    pub route: RwLock<Option<Arc<Route>>>,
    pub route_errors: AtomicU32,
    pub throttles: AtomicU32,
    pub received: AtomicU64,
    pub speed: AtomicU64,
    pub history: Mutex<VecDeque<f32>>,
    pub transfer: Mutex<Vec<[u64; 3]>>,
    pub single: AtomicBool,
    /// Bytes written in single-stream mode (no table).
    pub stream_done: AtomicU64,
    pub retries: AtomicU32,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            table: Mutex::new(None),
            target: AtomicUsize::new(0),
            active: AtomicUsize::new(0),
            cancel: CancellationToken::new(),
            stop: AtomicU8::new(StopReason::None as u8),
            phase: AtomicU8::new(Phase::Connecting as u8),
            fatal: Mutex::new(None),
            route: RwLock::new(None),
            route_errors: AtomicU32::new(0),
            throttles: AtomicU32::new(0),
            received: AtomicU64::new(0),
            speed: AtomicU64::new(0),
            history: Mutex::new(VecDeque::with_capacity(120)),
            transfer: Mutex::new(Vec::new()),
            single: AtomicBool::new(false),
            stream_done: AtomicU64::new(0),
            retries: AtomicU32::new(0),
        }
    }

    pub fn set_phase(&self, p: Phase) {
        if p != Phase::Downloading {
            self.speed.store(0, Ordering::Relaxed);
        }
        self.phase.store(p as u8, Ordering::Relaxed);
    }

    pub fn speed(&self) -> f64 {
        f64::from_bits(self.speed.load(Ordering::Relaxed))
    }

    fn fail(&self, e: DlError) {
        let mut f = self.fatal.lock();
        if f.is_none() {
            *f = Some(e);
        }
        self.cancel.cancel();
    }
}

pub struct Outcome {
    pub final_path: PathBuf,
    pub size: u64,
}

#[cfg(windows)]
fn set_sparse(f: &File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;
    let mut ret = 0u32;
    // SAFETY: valid open handle; FSCTL_SET_SPARSE without an input buffer sets the flag.
    let ok = unsafe { DeviceIoControl(f.as_raw_handle() as _, FSCTL_SET_SPARSE, std::ptr::null(), 0, std::ptr::null_mut(), 0, &mut ret, std::ptr::null_mut()) };
    if ok == 0 {
        tracing::warn!("FSCTL_SET_SPARSE failed: {}", std::io::Error::last_os_error());
    }
}

#[cfg(not(windows))]
fn set_sparse(_: &File) {}

fn write_all_at(f: &File, mut buf: &[u8], mut off: u64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        while !buf.is_empty() {
            let n = f.write_at(buf, off)?;
            if n == 0 {
                return Err(std::io::ErrorKind::WriteZero.into());
            }
            buf = &buf[n..];
            off += n as u64;
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        while !buf.is_empty() {
            let n = f.seek_write(buf, off)?;
            if n == 0 {
                return Err(std::io::ErrorKind::WriteZero.into());
            }
            buf = &buf[n..];
            off += n as u64;
        }
    }
    Ok(())
}

static CACHE_DIR: parking_lot::RwLock<Option<PathBuf>> = parking_lot::RwLock::new(None);

pub fn set_cache_dir(d: Option<PathBuf>) {
    *CACHE_DIR.write() = d;
}

pub fn cache_dir() -> Option<PathBuf> {
    CACHE_DIR.read().clone()
}

pub fn part_path(final_path: &Path) -> PathBuf {
    if let Some(d) = cache_dir() {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        final_path.hash(&mut h);
        let name = final_path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        return d.join(format!("{name}-{:016x}.{PART_EXT}", h.finish()));
    }
    let mut s = final_path.as_os_str().to_owned();
    s.push(".");
    s.push(PART_EXT);
    PathBuf::from(s)
}

/// `name.ext` -> `name (1).ext` until nothing on disk or in `taken` collides.
pub fn unique_path(dir: &Path, name: &str, taken: &[PathBuf]) -> PathBuf {
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| name.to_string());
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut i = 0;
    loop {
        let cand = if i == 0 { dir.join(name) } else { dir.join(format!("{stem} ({i}){ext}")) };
        if !taken.contains(&cand) && !cand.exists() && !part_path(&cand).exists() {
            return cand;
        }
        i += 1;
    }
}

// Disk probes may take seconds on an offline volume. Only serialize the
// in-memory name reservation, never the filesystem work or a whole record.
fn reserve_path(inner: &Inner, entry: &TaskEntry, dir: &Path, name: &str) -> PathBuf {
    let id = entry.rec.lock().id;
    let mut taken = Vec::new();
    loop {
        let path = unique_path(dir, name, &taken);
        let _reservation = inner.path_lock.lock();
        if inner.path_taken(id, &path) {
            taken = inner.taken_paths(id);
            continue;
        }
        entry.with(|r| {
            r.filename = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            r.path = Some(path.clone());
        });
        return path;
    }
}

fn backoff(attempt: u32, hint: Option<Duration>) -> Duration {
    if let Some(h) = hint {
        return h.max(Duration::from_millis(200));
    }
    let base = 400u64 * (1u64 << attempt.min(6));
    Duration::from_millis(fastrand::u64(base / 2..=base).min(30_000))
}

struct Ctx {
    inner: Arc<Inner>,
    entry: Arc<TaskEntry>,
    sh: Arc<Shared>,
    file: Arc<File>,
    urls: Vec<String>,
    headers: reqwest::header::HeaderMap,
    spec: crate::request::RequestSpec,
    ua: String,
    validator: Option<String>,
    min_split: u64,
    latency_ms: u64,
    retries: u32,
    finished: CancellationToken,
    /// Largest byte range one request may ask for; the rest of the segment is re-requested.
    max_req: Option<u64>,
}

impl Ctx {
    // Keep a bounded timeline even for multi-hour downloads. Sample off
    // the hot path, and halve the resolution as the timeline grows.
    async fn sample_transfer(&self, base: u64, initial_rx: u64) {
        let started = Instant::now();
        let mut period = Duration::from_millis(150);
        *self.sh.transfer.lock() = vec![[0, base, base]];
        loop {
            let last = tokio::select! {
                _ = self.finished.cancelled() => true,
                _ = tokio::time::sleep(period) => false,
            };
            let written = self.sh.table.lock().as_ref().map(Table::downloaded)
                .unwrap_or_else(|| self.sh.stream_done.load(Ordering::Relaxed));
            let received = self.sh.received.load(Ordering::Relaxed).saturating_sub(initial_rx);
            let mut points = self.sh.transfer.lock();
            if points.len() >= 129 {
                for i in 1..=64 { points[i] = points[i * 2]; }
                points.truncate(65);
                period *= 2;
            }
            let ms = started.elapsed().as_millis() as u64;
            let sample = [ms, base.saturating_add(received), written];
            if let Some(prev) = points.last_mut() && prev[0] == ms {
                *prev = sample;
            } else {
                points.push(sample);
            }
            if last { break; }
        }
    }

    fn headers(&self) -> reqwest::header::HeaderMap {
        self.headers.clone()
    }

    fn log(&self, s: impl Into<String>) {
        self.entry.log(s);
    }

    async fn allow_chunk(&self, len: usize) -> bool {
        if self.inner.limiter.rate() == 0 { return true; }
        tokio::select! {
            _ = self.sh.cancel.cancelled() => false,
            _ = self.inner.limiter.acquire(len) => true,
        }
    }

    fn flush_at(&self) -> usize {
        ((32 << 20) / self.sh.target.load(Ordering::Relaxed).max(1)).clamp(512 << 10, FLUSH_AT).next_power_of_two()
    }

    async fn sync_part(file: Arc<File>) -> DlResult<()> {
        tokio::task::spawn_blocking(move || file.sync_data())
            .await
            .map_err(|e| DlError::new(ErrorKind::Io, e.to_string()))??;
        Ok(())
    }

    // Large cached writes on Windows can otherwise block the last write or
    // final FlushFileBuffers for seconds. Drain them during the transfer.
    async fn writeback(&self, handle: Option<File>) -> DlResult<()> {
        let Some(handle) = handle else { return Ok(()) };
        let file = Arc::new(handle);
        let mut last = self.sh.received.load(Ordering::Relaxed);
        loop {
            tokio::select! {
                _ = self.finished.cancelled() => return Ok(()),
                _ = self.sh.cancel.cancelled() => return Ok(()),
                _ = tokio::time::sleep(Duration::from_millis(250)) => {}
            }
            let received = self.sh.received.load(Ordering::Relaxed);
            if received.saturating_sub(last) >= WRITEBACK_INTERVAL {
                last = received;
                if let Err(error) = Self::sync_part(file.clone()).await {
                    self.sh.fail(error.clone());
                    return Err(error);
                }
            }
        }
    }

    fn eff_min_split(&self) -> u64 {
        // Endgame: as the tail shrinks, allow finer splits so no connection idles.
        let left = self.sh.table.lock().as_ref().map(|t| t.segs.iter().map(|s| s.left()).sum::<u64>()).unwrap_or(0);
        let target = self.sh.target.load(Ordering::Relaxed).max(1) as u64;
        let base = (left / (target * 4)).clamp(64 * 1024, self.min_split);
        // Avoid handing a fast worker's last bytes to a connection that will
        // still be waiting for its headers when the original would finish.
        let per_stream = self.sh.speed() / self.sh.active.load(Ordering::Relaxed).max(1) as f64;
        let flight = per_stream * self.latency_ms.clamp(25, 1000) as f64 / 1000.0;
        base.max((flight as u64).min(4 << 20))
    }
}

pub async fn run(inner: Arc<Inner>, entry: Arc<TaskEntry>, sh: Arc<Shared>) -> DlResult<Outcome> {
    let mut force_single = false;
    loop {
        match run_once(&inner, &entry, &sh, force_single).await {
            Err(e) if e.kind == ErrorKind::RangeUnsupported && !force_single && !sh.cancel.is_cancelled() => {
                entry.log(tr("服务器分段异常，切换单线程"));
                force_single = true;
                *sh.fatal.lock() = None;
                entry.with(|r| {
                    r.ranges = false;
                    r.remaining = None;
                });
            }
            Err(e) if e.kind == ErrorKind::ResourceChanged && !sh.cancel.is_cancelled() && sh.retries.fetch_add(1, Ordering::Relaxed) < 2 => {
                entry.log(tr("远端文件已变化，重新下载"));
                *sh.fatal.lock() = None;
                entry.with(|r| {
                    r.remaining = None;
                    r.etag = None;
                    r.last_modified = None;
                });
            }
            other => return other,
        }
    }
}

async fn run_once(inner: &Arc<Inner>, entry: &Arc<TaskEntry>, sh: &Arc<Shared>, force_single: bool) -> DlResult<Outcome> {
    sh.set_phase(Phase::Connecting);
    let settings = inner.settings.read().clone();
    let rec = entry.snapshot_record();
    let spec = rec.spec.clone();
    let ua = settings.user_agent.clone();

    let (route, info, response) = tokio::select! {
        r = inner.routes.resolve_stream(&spec, &spec.url, &ua, None) => r?,
        _ = sh.cancel.cancelled() => return Err(DlError::cancelled()),
    };
    *sh.route.write() = Some(route.clone());
    entry.with(|r| r.route_latency_ms = Some(info.latency_ms));
    entry.log(trf("线路 {0}，响应 {1} ms", &[&route.name, &info.latency_ms]));
    if rec.size.is_none() && is_web_page(&info) {
        return Err(DlError { status: Some(info.status), ..DlError::new(ErrorKind::NotDownload, tr("服务器返回的是网页，不是文件")) });
    }

    let ranges = info.ranges && !force_single && info.size.unwrap_or(0) > 0;
    let changed = rec.size.is_some()
        && (rec.size != info.size
            || (rec.etag.is_some() && info.etag.is_some() && rec.etag != info.etag)
            || (rec.etag.is_none() && rec.last_modified.is_some() && info.last_modified.is_some() && rec.last_modified != info.last_modified));

    let target = entry.clone();
    let engine = inner.clone();
    let suggested = info.filename.clone();
    let (final_path, part, has_partial) = tokio::task::spawn_blocking(move || -> std::io::Result<_> {
        let (path, dir, name, resuming) = {
            let r = target.rec.lock();
            let name = if r.filename.is_empty() { suggested.as_deref().unwrap_or("download") } else { &r.filename };
            (r.path.clone(), r.dir.clone(), sanitize_filename(name), r.remaining.is_some())
        };
        let path = path.unwrap_or_else(|| reserve_path(&engine, &target, &dir, &name));
        let part = part_path(&path);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if let Some(cache) = part.parent().filter(|p| Some(*p) != path.parent()) {
            std::fs::create_dir_all(cache)?;
        }
        let has_partial = resuming && ranges && !changed && part.try_exists()?;
        Ok((path, part, has_partial))
    }).await.map_err(|e| DlError::new(ErrorKind::Io, e.to_string()))??;
    let remaining = entry.with(|r| {
        if !has_partial {
            r.remaining = None;
        }
        r.size = info.size;
        r.ranges = ranges;
        r.etag = info.etag.clone();
        r.last_modified = info.last_modified.clone();
        r.content_type = info.content_type.clone();
        r.final_url = Some(info.final_url.clone());
        r.route = Some(route.name.clone());
        r.remaining.clone()
    });
    if changed {
        entry.log(tr("远端文件已变化，从头下载"));
    }
    let need = match (&remaining, info.size) {
        (Some(rem), _) => rem.iter().map(|(a, b)| b - a).sum(),
        (None, Some(s)) => s,
        _ => 0,
    };
    let fresh = remaining.is_none();
    // Large preallocations can block for minutes. Keep them off Tokio's worker
    // threads, and await their completion even after cancellation so remove()
    // cannot unlink a file that is still being allocated.
    let part_for_open = part.clone();
    let allocation_size = info.size;
    let writeback = cfg!(windows) && settings.sync_on_complete && allocation_size.is_none_or(|n| n > WRITEBACK_INTERVAL);
    let disk_dir = final_path.parent().map(Path::to_path_buf);
    let (file, sync_handle) = tokio::task::spawn_blocking(move || -> DlResult<_> {
        if let Some(dir) = disk_dir.as_deref() {
            if let Ok(avail) = fs4::available_space(dir) {
                if avail < need + 16 * 1024 * 1024 {
                    return Err(DlError::new(ErrorKind::DiskFull, trf("需要 {0} MB，可用 {1} MB", &[&(need >> 20), &(avail >> 20)])));
                }
            }
        }
        let file = std::fs::OpenOptions::new().create(true).read(true).write(true).truncate(fresh).open(&part_for_open)?;
        if fresh {
            set_sparse(&file);
        }
        if let Some(size) = allocation_size {
            if file.metadata()?.len() != size && ranges {
                file.set_len(size)?;
            }
            // On NTFS a write past the valid data length zero-fills everything before it,
            // so a segment near the end of a 90 GB file blocks for minutes and writes 90 GB.
            // Sparse files skip that; reserving the space would bring it back.
            if fresh && ranges && size > 0 && cfg!(not(windows)) {
                fs4::FileExt::allocate(&file, size)?;
            }
        }
        // Synchronous Windows handles serialize writes with FlushFileBuffers.
        // An independent open lets the workers continue receiving and writing
        // during checkpoints. The final sync always uses the original handle.
        let sync_handle = if writeback {
            std::fs::OpenOptions::new().write(true).open(&part_for_open).ok()
        } else {
            None
        };
        Ok((file, sync_handle))
    })
    .await
    .map_err(|e| DlError::new(ErrorKind::Io, e.to_string()))??;
    if sh.cancel.is_cancelled() {
        return Err(DlError::new(ErrorKind::Cancelled, tr("下载已停止")));
    }
    let file = Arc::new(file);
    let validator = info.etag.clone().or(info.last_modified.clone());

    let ctx = Arc::new(Ctx {
        inner: inner.clone(),
        entry: entry.clone(),
        sh: sh.clone(),
        file: file.clone(),
        urls: {
            let mut u = vec![info.final_url.clone()];
            for m in spec.mirrors.iter() {
                if !u.contains(m) {
                    u.push(m.clone());
                }
            }
            u
        },
        headers: spec.header_map(&ua),
        spec,
        ua,
        validator,
        min_split: settings.min_split_size,
        latency_ms: info.latency_ms,
        retries: settings.segment_retries,
        finished: CancellationToken::new(),
        // Baidu PCS answers 403 (31326) to ranges above ~8 MB for non-member clients.
        max_req: [info.final_url.as_str(), rec.spec.url.as_str()]
            .iter()
            .any(|u| is_baidu_pcs_url(u))
            .then_some(4 << 20),
    });

    let transfer = async {
        let _finished = ctx.finished.clone().drop_guard();
        let size = if ranges {
            let size = info.size.unwrap_or(0);
            let host = rec.spec.host();
            let learned = inner.routes.hosts.lock().get(&host).cloned().unwrap_or_default();
            let mut cap = settings.max_connections_per_task;
            if let Some(c) = learned.ceiling {
                cap = cap.min(c.max(1));
            }
            // Baidu PCS blacklists accounts that open many parallel ranges on one file.
            if is_baidu_pcs_host(&host) {
                cap = cap.min(8);
            }
            // Use smaller first ranges on short, low-latency transfers. Cap the
            // fan-out for small files and keep configured and learned ceilings.
            let unit = if info.latency_ms < 80 && size <= 4 << 20 {
                (settings.min_split_size / 2).max(128 << 10)
            } else {
                settings.min_split_size.max(512 << 10)
            };
            let by_size = ((size / unit) as usize).max(1);
            // A historical peak may come from a brief burst with too many sockets.
            let start = settings.initial_connections.min(cap).min(by_size);
            sh.target.store(start.max(1), Ordering::Relaxed);
            sh.single.store(false, Ordering::Relaxed);
            {
                let t = match &remaining {
                    Some(rem) => Table::from_remaining(size, rem),
                    None => Table::fresh(size, start, settings.min_split_size.min(unit)),
                };
                *sh.table.lock() = Some(t);
            }
            sh.set_phase(Phase::Downloading);
            segmented(ctx.clone(), cap, host, learned.best_speed).await?;
            size
        } else {
            sh.single.store(true, Ordering::Relaxed);
            sh.target.store(1, Ordering::Relaxed);
            sh.set_phase(Phase::Downloading);
            if info.size.is_some() {
                *sh.table.lock() = Some(Table::fresh(info.size.unwrap(), 1, u64::MAX / 4));
            }
            single_stream(ctx.clone(), info.size, response).await?
        };

        sh.set_phase(Phase::Finalizing);
        Ok::<_, DlError>(size)
    };
    // Join even on pause/remove so no background sync outlives the file.
    let base = info.size.unwrap_or_default().saturating_sub(need);
    let initial_rx = sh.received.load(Ordering::Relaxed);
    let (result, writeback, _) = tokio::join!(
        transfer, ctx.writeback(sync_handle), ctx.sample_transfer(base, initial_rx)
    );
    writeback?;
    let size = result?;
    if settings.sync_on_complete {
        Ctx::sync_part(file.clone()).await?;
    }
    drop(ctx);
    drop(file);
    let engine = inner.clone();
    let target = entry.clone();
    let final_path = tokio::task::spawn_blocking(move || -> std::io::Result<_> {
        let mut path = final_path;
        if path.try_exists()? {
            let dir = path.parent().unwrap_or(Path::new(""));
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            path = reserve_path(&engine, &target, dir, &name);
        }
        if std::fs::rename(&part, &path).is_err() {
            std::fs::copy(&part, &path)?;
            let _ = std::fs::remove_file(&part);
        }
        Ok(path)
    }).await.map_err(|e| DlError::new(ErrorKind::Io, e.to_string()))??;

    if let Some(expect) = rec.sha256.clone().filter(|s| !s.is_empty()) {
        sh.set_phase(Phase::Verifying);
        let p = final_path.clone();
        let got = tokio::task::spawn_blocking(move || sha256_file(&p)).await.map_err(|e| DlError::new(ErrorKind::Io, e.to_string()))??;
        if !got.eq_ignore_ascii_case(expect.trim()) {
            entry.log(trf("SHA-256 不一致: {0}", &[&got]));
            let _ = std::fs::remove_file(&final_path);
            return Err(DlError::new(ErrorKind::ResourceChanged, tr("校验失败")));
        }
        entry.log(tr("SHA-256 校验通过"));
    }
    Ok(Outcome { final_path, size })
}

pub fn sha256_file(p: &Path) -> DlResult<String> {
    use sha2::Digest;
    use std::io::Read;
    let mut f = File::open(p)?;
    let mut h = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

struct Controller {
    cap: usize,
    slow_start: bool,
    last: f64,
    best: f64,
    best_target: usize,
    probing: Option<usize>,
    windows: u32,
    throttles_seen: u32,
}

impl Controller {
    fn new(cap: usize, start: usize) -> Self {
        Self { cap, slow_start: true, last: 0.0, best: 0.0, best_target: start, probing: None, windows: 0, throttles_seen: 0 }
    }

    /// Grow quickly when far from the previous rate, then try smaller probes.
    /// Reject probes below an 8% gain and back off immediately on throttling.
    fn step(&mut self, sh: &Shared, speed: f64, throttles: u32, previous_speed: f64) -> usize {
        let cur = sh.target.load(Ordering::Relaxed);
        self.windows += 1;
        if throttles > self.throttles_seen {
            self.throttles_seen = throttles;
            let n = ((cur as f64) * 0.6).floor().max(1.0) as usize;
            self.cap = self.cap.min(cur.max(2));
            self.slow_start = false;
            self.probing = None;
            self.best_target = n;
            return n;
        }
        if let Some(prev) = self.probing.take() {
            if speed < self.last * 1.08 {
                self.slow_start = false;
                return prev;
            }
        }
        if speed > self.best {
            self.best = speed;
            self.best_target = cur;
        }
        self.last = speed;
        if cur >= self.cap || (previous_speed > 0.0 && speed >= previous_speed * 0.6) {
            self.slow_start = false;
        }
        let below_peak = speed < previous_speed.max(self.best) * 0.85;
        if self.slow_start || (self.windows % 3 == 0 && cur < self.cap && below_peak) {
            self.probing = Some(cur);
            let step = if self.slow_start {
                // Big jumps are costly on links already delivering several
                // MiB/s per socket. Retiring a live range takes time.
                if speed / cur as f64 >= (2 << 20) as f64 { (cur / 4).max(1) } else { cur }
            } else {
                (cur / 8).max(2)
            };
            return (cur + step).min(self.cap);
        }
        cur
    }
}

async fn segmented(ctx: Arc<Ctx>, cap: usize, host: String, previous_speed: f64) -> DlResult<()> {
    let sh = ctx.sh.clone();
    let mut workers = tokio::task::JoinSet::new();
    let mut next_wid: u32 = 0;
    let mut ctl = Controller::new(cap, sh.target.load(Ordering::Relaxed));
    // Sample several round trips before scaling up on higher latency links.
    let ramp = Duration::from_millis(ctx.latency_ms.saturating_mul(2).clamp(150, 1200));
    let mut tick = tokio::time::interval(ramp.min(Duration::from_millis(50)));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_fast = Instant::now();
    let mut last_fast_rx = sh.received.load(Ordering::Relaxed);
    let mut last_sample = Instant::now();
    let mut last_received = sh.received.load(Ordering::Relaxed);
    let mut window_rx = last_received;
    let mut window_start = Instant::now();
    let mut peak_per_stream = 0.0_f64;
    let mut warmed = false;
    let mut stalled_since: Option<Instant> = None;
    let mut ewma = 0.0f64;

    loop {
        // Spawn up to target.
        let min = if sh.active.load(Ordering::Relaxed) < sh.target.load(Ordering::Relaxed) {
            ctx.eff_min_split()
        } else {
            ctx.min_split
        };
        loop {
            let active = sh.active.load(Ordering::Relaxed);
            if sh.cancel.is_cancelled() || active >= sh.target.load(Ordering::Relaxed) {
                break;
            }
            let has_work = sh.table.lock().as_ref().map(|t| t.has_work(min)).unwrap_or(false);
            if !has_work {
                break;
            }
            let Ok(permit) = ctx.inner.conn_budget.clone().try_acquire_owned() else { break };
            sh.active.fetch_add(1, Ordering::Relaxed);
            let c = ctx.clone();
            let wid = next_wid;
            next_wid += 1;
            workers.spawn(async move {
                if !worker(c.clone(), wid).await {
                    c.sh.active.fetch_sub(1, Ordering::Relaxed);
                }
                drop(permit);
            });
        }

        tokio::select! {
            _ = tick.tick() => {}
            Some(_) = workers.join_next(), if !workers.is_empty() => {}
        }

        let (done, received_all) = sh.table.lock().as_ref()
            .map(|t| (t.complete(), t.segs.iter().all(|s| s.left() == 0)))
            .unwrap_or((true, true));
        if done {
            // All bytes committed. Wake workers sleeping in retry backoff.
            ctx.finished.cancel();
            while workers.join_next().await.is_some() {}
            break;
        }
        if sh.cancel.is_cancelled() {
            while workers.join_next().await.is_some() {}
            break;
        }
        if received_all {
            sh.set_phase(Phase::Finalizing);
            continue;
        }
        if workers.is_empty() {
            let has_work = sh.table.lock().as_ref().map(|t| t.has_work(64 * 1024)).unwrap_or(false);
            if !has_work {
                break;
            }
        }

        // Publish the first nonzero sample early; smooth subsequent updates.
        if last_fast.elapsed() >= Duration::from_millis(if ewma == 0.0 { 50 } else { 250 }) {
            let fdt = last_fast.elapsed().as_secs_f64();
            last_fast = Instant::now();
            let rx = sh.received.load(Ordering::Relaxed);
            let fast_inst = rx.saturating_sub(last_fast_rx) as f64 / fdt;
            last_fast_rx = rx;
            ewma = if ewma == 0.0 { fast_inst } else { ewma * 0.55 + fast_inst * 0.45 };
            sh.speed.store(ewma.to_bits(), Ordering::Relaxed);
        }

        // 1 s sampling: history, segment speeds, straggler eviction.
        if last_sample.elapsed() >= Duration::from_secs(1) {
            let dt = last_sample.elapsed().as_secs_f64();
            last_sample = Instant::now();
            let rx = sh.received.load(Ordering::Relaxed);
            let inst = (rx - last_received) as f64 / dt;
            last_received = rx;
            {
                let mut h = sh.history.lock();
                if h.len() >= 120 {
                    h.pop_front();
                }
                h.push_back(inst as f32);
            }
            // Short transfers can lose all peers before the first tuning window.
            peak_per_stream = peak_per_stream.max(inst / sh.target.load(Ordering::Relaxed).max(1) as f64);
            evict_stragglers(&ctx, dt, peak_per_stream);

            if inst < 1.0 {
                let since = *stalled_since.get_or_insert_with(Instant::now);
                if since.elapsed() > Duration::from_secs(8) && sh.route_errors.load(Ordering::Relaxed) >= 3 {
                    stalled_since = None;
                    failover(&ctx).await;
                }
            } else {
                stalled_since = None;
                sh.route_errors.store(0, Ordering::Relaxed);
            }
        }

        // Read byte counters independently of the one-second chart samples.
        let window = if ctl.slow_start { ramp } else { Duration::from_secs(2) };
        let throttles = sh.throttles.load(Ordering::Relaxed);
        let limited = ctx.inner.limiter.rate() != 0;
        if window_start.elapsed() + Duration::from_millis(2) >= window || throttles > ctl.throttles_seen {
            let rx = sh.received.load(Ordering::Relaxed);
            let speed = rx.saturating_sub(window_rx) as f64 / window_start.elapsed().as_secs_f64().max(0.001);
            window_rx = rx;
            window_start = Instant::now();
            let target = sh.target.load(Ordering::Relaxed);
            let ready = sh.table.lock().as_ref().is_some_and(|t| {
                let flowing = t.segs.iter().filter(|s| s.worker.is_some() && (s.window > 0 || s.speed > 0.0)).count();
                let queued: u64 = t.segs.iter().map(|s| s.pos - s.done).sum();
                let left = t.left_total().saturating_sub(queued);
                flowing * 4 >= target * 3 && queued < 32 << 20 && left as f64 > speed * 1.5
            });
            // Exclude connection setup from the baseline and each probe.
            if throttles > ctl.throttles_seen || (ready && warmed && !limited && speed > 0.0) {
                let n = ctl.step(&sh, speed, throttles, previous_speed);
                sh.target.store(n.max(1), Ordering::Relaxed);
                warmed = n == target;
            } else {
                warmed = ready;
            }
        }
    }

    let mut hosts = ctx.inner.routes.hosts.lock();
    let st = hosts.entry(host).or_default();
    if ctl.best > 0.0 {
        st.best_conns = ctl.best_target.max(1);
        st.best_speed = ctl.best;
    }
    if ctl.cap < ctx.inner.settings.read().max_connections_per_task {
        st.ceiling = Some(ctl.cap);
    }
    drop(hosts);

    if let Some(e) = sh.fatal.lock().clone() {
        return Err(e);
    }
    if sh.cancel.is_cancelled() {
        return Err(DlError::cancelled());
    }
    let complete = sh.table.lock().as_ref().map(|t| t.complete()).unwrap_or(false);
    if !complete {
        return Err(DlError::new(ErrorKind::Network, tr("部分分段未完成")));
    }
    Ok(())
}

fn evict_stragglers(ctx: &Ctx, dt: f64, recent_rate: f64) {
    let mut g = ctx.sh.table.lock();
    let Some(t) = g.as_mut() else { return };
    let mut speeds = Vec::new();
    for s in &mut t.segs {
        if s.worker.is_some() && s.left() > 0 {
            let inst = s.window as f64 / dt;
            s.speed = if s.speed == 0.0 { inst } else { (s.speed + inst) * 0.5 };
            speeds.push(s.speed);
        }
    }
    speeds.sort_by(f64::total_cmp);
    let median = speeds.get(speeds.len() / 2).copied().unwrap_or_default();
    let limited = ctx.inner.limiter.rate() != 0;
    let tail = speeds.len() <= 2 && ctx.sh.target.load(Ordering::Relaxed) > speeds.len();
    let grace = Duration::from_millis(ctx.latency_ms.saturating_mul(4).clamp(1200, 5000));
    for s in &mut t.segs {
        let inst = std::mem::take(&mut s.window) as f64 / dt;
        let age = s.claimed_at.map(|c| c.elapsed()).unwrap_or_default();
        if s.worker.is_none() || s.left() == 0 || s.reassigned || age < grace || limited || s.pos - s.done >= ctx.flush_at() as u64 {
            continue;
        }
        let stalled = inst == 0.0 && median > 64.0 * 1024.0;
        let slow = age > Duration::from_secs(3) && s.speed < median * 0.20 && s.left() > 4 * ctx.min_split;
        // A last straggler has no live peers to compare against.
        let trailing = tail && recent_rate > 0.0 && inst < recent_rate * 0.15
            && s.left() as f64 > inst * grace.as_secs_f64();
        if stalled || slow || trailing {
            s.reassigned = true;
            s.interrupt.cancel();
        }
    }
}

async fn failover(ctx: &Ctx) {
    let cur = ctx.sh.route.read().as_ref().map(|r| r.name.clone()).unwrap_or_default();
    let url = ctx.urls[0].clone();
    if let Ok((r, _)) = ctx.inner.routes.resolve(&ctx.spec, &url, &ctx.ua, Some(&cur)).await {
        if r.name != cur {
            ctx.log(trf("线路切换 {0} -> {1}", &[&cur, &r.name]));
            ctx.entry.with(|rec| rec.route = Some(r.name.clone()));
            *ctx.sh.route.write() = Some(r);
            ctx.sh.route_errors.store(0, Ordering::Relaxed);
        }
    }
}

/// Returns true when the worker retired itself (and already decremented `active`).
async fn worker(ctx: Arc<Ctx>, wid: u32) -> bool {
    let sh = &ctx.sh;
    let mut attempt = 0u32;
    let mut buf = Vec::new();
    loop {
        if sh.cancel.is_cancelled() {
            return false;
        }
        let a = sh.active.load(Ordering::Relaxed);
        if a > sh.target.load(Ordering::Relaxed) && sh.active.compare_exchange(a, a - 1, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            return true;
        }
        let min = ctx.eff_min_split();
        let idx = {
            let mut g = sh.table.lock();
            match g.as_mut().and_then(|t| t.claim(wid, min)) {
                Some(i) => i,
                None => return false,
            }
        };
        let res = segment(&ctx, idx, wid, &mut buf).await;
        if let Some(t) = sh.table.lock().as_mut() {
            t.release(idx);
        }
        match res {
            Ok(()) => attempt = 0,
            Err(e) if e.kind == ErrorKind::Cancelled => return false,
            Err(e) => {
                attempt += 1;
                tracing::debug!("worker {wid} segment error: {e}");
                match e.kind {
                    ErrorKind::RangeUnsupported | ErrorKind::ResourceChanged | ErrorKind::DiskFull | ErrorKind::Io | ErrorKind::NotFound => {
                        sh.fail(e);
                        return false;
                    }
                    ErrorKind::Auth => {
                        // Some CDNs 403 on connection floods; only fatal if it keeps happening.
                        sh.throttles.fetch_add(1, Ordering::Relaxed);
                        if attempt >= 3 {
                            sh.fail(e);
                            return false;
                        }
                    }
                    ErrorKind::ServerBusy => {
                        sh.throttles.fetch_add(1, Ordering::Relaxed);
                    }
                    k if k.route_related() => {
                        sh.route_errors.fetch_add(1, Ordering::Relaxed);
                    }
                    _ => {}
                }
                if attempt > ctx.retries {
                    if sh.active.load(Ordering::Relaxed) <= 1 {
                        sh.fail(e);
                    }
                    return false;
                }
                ctx.log(trf("连接 #{0} {1}，第 {2} 次重试", &[&wid, &e.kind.label(), &attempt]));
                tokio::select! {
                    _ = tokio::time::sleep(backoff(attempt, e.retry_after)) => {}
                    _ = sh.cancel.cancelled() => return false,
                    _ = ctx.finished.cancelled() => return false,
                }
            }
        }
    }
}

// Only borrow extra buffers when the previous write hasn't finished. This
// budget is shared across all transfers, in 64 KiB units, and never blocks
// a writer. Exhaustion falls back to the usual two-buffer backpressure.
static WRITE_BACKLOG: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(160 * 16);

type WriteHandle = tokio::task::JoinHandle<DlResult<Vec<u8>>>;
type PendingWrite = Option<WriteHandle>;

async fn join_write(handle: WriteHandle) -> DlResult<Vec<u8>> {
    handle.await.map_err(|e| DlError::new(ErrorKind::Io, e.to_string()))?
}

fn start_write(file: Arc<File>, sh: Arc<Shared>, idx: usize, off: u64, data: Vec<u8>) -> WriteHandle {
    tokio::task::spawn_blocking(move || {
        write_all_at(&file, &data, off).map_err(|e| DlError::from_io(&e))?;
        let single = sh.single.load(Ordering::Relaxed);
        if single {
            sh.stream_done.store(off + data.len() as u64, Ordering::Relaxed);
        }
        if let Some(t) = sh.table.lock().as_mut() {
            if single { t.reserve(idx, data.len()); }
            t.commit(idx, data.len() as u64);
        }
        Ok(data)
    })
}

async fn flush_bg(
    ctx: &Ctx,
    idx: usize,
    buf: &mut Vec<u8>,
    pending: &mut PendingWrite,
    off: &mut u64,
) -> DlResult<()> {
    if buf.is_empty() {
        return Ok(());
    }
    let write_off = *off;
    *off += buf.len() as u64;
    let file = ctx.file.clone();
    let sh = ctx.sh.clone();
    if let Some(prev) = pending.take() {
        if !prev.is_finished() {
            let units = buf.capacity().div_ceil(64 << 10) as u32;
            if let Ok(permit) = WRITE_BACKLOG.try_acquire_many(units) {
                let data = std::mem::take(buf);
                // Never let a later write advance the resume offset past a
                // failed or unfinished write on this range.
                *pending = Some(tokio::spawn(async move {
                    let _permit = permit;
                    drop(join_write(prev).await?);
                    join_write(start_write(file, sh, idx, write_off, data)).await
                }));
                return Ok(());
            }
        }
        let mut spare = join_write(prev).await?;
        spare.clear();
        std::mem::swap(buf, &mut spare);
        *pending = Some(start_write(file, sh, idx, write_off, spare));
    } else {
        *pending = Some(start_write(file, sh, idx, write_off, std::mem::take(buf)));
    }
    Ok(())
}

async fn flush_all(
    ctx: &Ctx,
    idx: usize,
    buf: &mut Vec<u8>,
    pending: &mut PendingWrite,
    off: &mut u64,
) -> DlResult<()> {
    flush_bg(ctx, idx, buf, pending, off).await?;
    if let Some(handle) = pending.take() {
        *buf = join_write(handle).await?;
        buf.clear();
    }
    Ok(())
}

// Keep writes aligned even when a network chunk crosses a buffer boundary.
async fn buffer_chunk(
    ctx: &Ctx, idx: usize, buf: &mut Vec<u8>, pending: &mut PendingWrite,
    off: &mut u64, end: u64, flush_at: usize, mut data: &[u8],
) -> DlResult<()> {
    while !data.is_empty() {
        let n = (flush_at - buf.len()).min(data.len());
        buf.extend_from_slice(&data[..n]);
        data = &data[n..];
        if buf.len() == flush_at {
            flush_bg(ctx, idx, buf, pending, off).await?;
            buf.reserve(end.saturating_sub(*off).min(flush_at as u64) as usize);
        }
    }
    Ok(())
}

async fn segment(ctx: &Ctx, idx: usize, wid: u32, buf: &mut Vec<u8>) -> DlResult<()> {
    let sh = &ctx.sh;
    let (start, end, interrupt) = {
        let g = sh.table.lock();
        let s = &g.as_ref().unwrap().segs[idx];
        (s.pos, s.end, s.interrupt.clone())
    };
    if start >= end {
        return Ok(());
    }
    let route = sh.route.read().clone().ok_or_else(|| DlError::new(ErrorKind::Network, "no route"))?;
    let url = &ctx.urls[wid as usize % ctx.urls.len()];
    let req_end = ctx.max_req.map_or(end, |m| end.min(start + m));
    let mut req = route.client.get(url).headers(ctx.headers()).header(reqwest::header::RANGE, format!("bytes={start}-{}", req_end - 1));
    if let Some(v) = &ctx.validator {
        req = req.header(reqwest::header::IF_RANGE, v.as_str());
    }
    let resp = tokio::select! {
        _ = interrupt.cancelled() => return Ok(()),
        r = tokio::time::timeout(Duration::from_secs(25), req.send()) => match r {
            Ok(r) => r?,
            Err(_) => return Err(DlError::new(ErrorKind::Timeout, tr("等待响应超时"))),
        },
        _ = sh.cancel.cancelled() => return Err(DlError::cancelled()),
    };
    let status = resp.status().as_u16();
    match status {
        206 => {
            let cr = resp.headers().get(reqwest::header::CONTENT_RANGE).and_then(|v| v.to_str().ok()).and_then(parse_content_range);
            if let Some((a, _, _)) = cr {
                if a != start {
                    return Err(DlError::new(ErrorKind::RangeUnsupported, trf("Content-Range 起点 {0} != {1}", &[&a, &start])));
                }
            }
        }
        200 => {
            return Err(if ctx.validator.is_some() {
                DlError::new(ErrorKind::ResourceChanged, tr("If-Range 未命中"))
            } else {
                DlError::new(ErrorKind::RangeUnsupported, tr("服务器忽略 Range"))
            });
        }
        s => return Err(DlError::from_status(s, retry_after(resp.headers()))),
    }

    let mut stream = resp.bytes_stream();
    let mut off = start;
    let mut pending: PendingWrite = None;
    let sleep = tokio::time::sleep(STALL_TIMEOUT);
    tokio::pin!(sleep);
    buf.clear();
    let flush_at = ctx.flush_at();
    buf.reserve((req_end - start).min(flush_at as u64) as usize);
    loop {
        sleep.as_mut().reset(tokio::time::Instant::now() + STALL_TIMEOUT);
        let chunk = tokio::select! {
            biased;
            _ = sh.cancel.cancelled() => {
                flush_all(ctx, idx, buf, &mut pending, &mut off).await?;
                return Err(DlError::cancelled());
            }
            _ = interrupt.cancelled() => {
                flush_all(ctx, idx, buf, &mut pending, &mut off).await?;
                return Ok(());
            }
            next = stream.next() => match next {
                None => {
                    flush_all(ctx, idx, buf, &mut pending, &mut off).await?;
                    let complete = sh.table.lock().as_ref().map(|t| t.segs[idx].finished()).unwrap_or(false);
                    return if complete || (req_end < end && off >= req_end) { Ok(()) } else { Err(DlError::new(ErrorKind::Network, tr("连接提前关闭"))) };
                }
                Some(Err(e)) => {
                    flush_all(ctx, idx, buf, &mut pending, &mut off).await?;
                    return Err(DlError::from_reqwest(&e));
                }
                Some(Ok(b)) => b,
            },
            _ = &mut sleep => {
                flush_all(ctx, idx, buf, &mut pending, &mut off).await?;
                return Err(DlError::new(ErrorKind::Timeout, tr("读取超时")));
            }
        };
        if !ctx.allow_chunk(chunk.len()).await {
            flush_all(ctx, idx, buf, &mut pending, &mut off).await?;
            return Err(DlError::cancelled());
        }
        let r = {
            let mut g = sh.table.lock();
            g.as_mut().unwrap().reserve(idx, chunk.len())
        };
        sh.received.fetch_add(r.take as u64, Ordering::Relaxed);
        buffer_chunk(ctx, idx, buf, &mut pending, &mut off, req_end, flush_at, &chunk[..r.take]).await?;
        if r.complete || r.abort {
            flush_all(ctx, idx, buf, &mut pending, &mut off).await?;
            return Ok(());
        }
    }
}

async fn single_stream(ctx: Arc<Ctx>, size: Option<u64>, mut response: Option<reqwest::Response>) -> DlResult<u64> {
    let sh = &ctx.sh;
    let stop = sh.cancel.child_token();
    let _guard = stop.clone().drop_guard();
    {
        let sh = sh.clone();
        let stop = stop.clone();
        let mut last = sh.received.load(Ordering::Relaxed);
        let mut sampled = Instant::now();
        tokio::spawn(async move {
            let mut history_rx = last;
            let mut history_at = sampled;
            let mut tick = tokio::time::interval(Duration::from_millis(100));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            tick.tick().await;
            loop {
                tokio::select! {
                    biased;
                    _ = stop.cancelled() => return,
                    _ = tick.tick() => {}
                }
                let now = Instant::now();
                let rx = sh.received.load(Ordering::Relaxed);
                let dt = now.duration_since(sampled);
                let prev = sh.speed();
                if prev == 0.0 || dt >= Duration::from_millis(250) {
                    let sp = rx.saturating_sub(last) as f64 / dt.as_secs_f64().max(0.001);
                    let v = if prev == 0.0 { sp } else { prev * 0.6 + sp * 0.4 };
                    sh.speed.store(v.to_bits(), Ordering::Relaxed);
                    sampled = now;
                    last = rx;
                }
                let interval = now.duration_since(history_at);
                if interval >= Duration::from_secs(1) {
                    let sp = rx.saturating_sub(history_rx) as f64 / interval.as_secs_f64();
                    let mut h = sh.history.lock();
                    if h.len() >= 120 { h.pop_front(); }
                    h.push_back(sp as f32);
                    history_at = now;
                    history_rx = rx;
                }
            }
        });
    }
    let mut attempt = 0u32;
    // Bytes already on disk from earlier attempts; resumed with a Range request when possible.
    let mut have = 0u64;
    loop {
        let route = sh.route.read().clone().ok_or_else(|| DlError::new(ErrorKind::Network, "no route"))?;
        let reused = response.is_some();
        let res: DlResult<u64> = async {
            let resp = if let Some(resp) = response.take() {
                resp
            } else {
                let mut req = route.client.get(&ctx.urls[0]).headers(ctx.headers());
                if have > 0 {
                    req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
                    if let Some(v) = &ctx.validator {
                        req = req.header(reqwest::header::IF_RANGE, v.as_str());
                    }
                }
                tokio::select! {
                    _ = sh.cancel.cancelled() => return Err(DlError::cancelled()),
                    r = tokio::time::timeout(STALL_TIMEOUT, req.send()) => {
                        r.map_err(|_| DlError::new(ErrorKind::Timeout, tr("等待响应超时")))??
                    }
                }
            };
            let st = resp.status().as_u16();
            if !(200..300).contains(&st) {
                return Err(DlError::from_status(st, retry_after(resp.headers())));
            }
            let resumed = have > 0
                && st == 206
                && resp.headers().get(reqwest::header::CONTENT_RANGE).and_then(|v| v.to_str().ok()).and_then(parse_content_range).is_some_and(|(a, _, _)| a == have);
            if have > 0 {
                ctx.log(if resumed { trf("从 {0} MB 处续传", &[&format!("{:.1}", have as f64 / 1048576.0)]) } else { tr("服务器不支持续传，从头下载").into() });
            }
            if !resumed {
                // The initial open already truncated a fresh part file.
                if have > 0 {
                    let file = ctx.file.clone();
                    tokio::task::spawn_blocking(move || file.set_len(0))
                        .await.map_err(|e| DlError::new(ErrorKind::Io, e.to_string()))??;
                    have = 0;
                }
                if let Some(t) = sh.table.lock().as_mut() {
                    *t = Table::fresh(t.size, 1, u64::MAX / 4);
                }
            }
            sh.stream_done.store(have, Ordering::Relaxed);
            if let Some(t) = sh.table.lock().as_mut() {
                t.claim(0, u64::MAX / 4);
            }
            let mut stream = resp.bytes_stream();
            let limit = size.unwrap_or(u64::MAX);
            let mut buf = Vec::with_capacity(limit.saturating_sub(have).min(FLUSH_AT as u64) as usize);
            let mut pending = None;
            let mut offset = have;
            let end = loop {
                let next = tokio::select! {
                    n = tokio::time::timeout(CHUNK_TIMEOUT, stream.next()) => n,
                    _ = sh.cancel.cancelled() => break Err(DlError::cancelled()),
                };
                let chunk = match next {
                    Err(_) => break Err(DlError::new(ErrorKind::Timeout, tr("读取超时"))),
                    Ok(None) => break Ok(()),
                    Ok(Some(Err(e))) => break Err(DlError::from_reqwest(&e)),
                    Ok(Some(Ok(b))) => b,
                };
                if !ctx.allow_chunk(chunk.len()).await { break Err(DlError::cancelled()); }
                sh.received.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                buffer_chunk(&ctx, 0, &mut buf, &mut pending, &mut offset, limit, FLUSH_AT, &chunk).await?;
            };
            if end.is_ok() && size.is_none_or(|n| n == offset + buf.len() as u64) {
                stop.cancel();
                sh.set_phase(Phase::Finalizing);
            }
            // Reconnect only after all earlier writes have succeeded, and
            // only from their committed byte offset.
            flush_all(&ctx, 0, &mut buf, &mut pending, &mut offset).await?;
            have = offset;
            end?;
            let off = have;
            if let Some(s) = size {
                if off != s {
                    return Err(DlError::new(ErrorKind::Network, trf("长度不符 {0}/{1}", &[&off, &s])));
                }
            }
            if let Some(t) = sh.table.lock().as_mut() {
                for s in t.segs.iter_mut() {
                    s.done = s.end;
                    s.pos = s.end;
                }
            }
            Ok(off)
        }
        .await;
        match res {
            Ok(n) => {
                ctx.entry.with(|r| r.size = Some(n));
                return Ok(n);
            }
            Err(e) if e.kind == ErrorKind::Cancelled => return Err(e),
            // Some servers send a full-file header but immediately close the
            // probe connection. Fall back once without spending a retry.
            Err(e) if reused && have == 0 && matches!(e.kind, ErrorKind::Network | ErrorKind::Timeout) => continue,
            Err(e) if e.kind.retryable() && attempt < ctx.retries => {
                attempt += 1;
                if e.kind.route_related() && attempt % 2 == 0 {
                    failover(&ctx).await;
                }
                ctx.log(trf("{0}，第 {1} 次重试", &[&e.kind.label(), &attempt]));
                tokio::select! {
                    _ = tokio::time::sleep(backoff(attempt, e.retry_after)) => {}
                    _ = sh.cancel.cancelled() => return Err(DlError::cancelled()),
                }
            }
            Err(e) => return Err(e),
        }
    }
}

/// A plain HTML response without an attachment filename is a web page, not a download.
pub fn is_web_page(info: &crate::probe::ProbeInfo) -> bool {
    info.filename.is_none() && info.content_type.as_deref().is_some_and(|t| t.trim_start().to_ascii_lowercase().starts_with("text/html"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expansion_requires_a_real_gain_and_honors_throttling() {
        let sh = Shared::new();
        let mut ctl = Controller::new(64, 8);
        sh.target.store(8, Ordering::Relaxed);
        assert_eq!(ctl.step(&sh, 10e6, 0, 0.0), 16);
        sh.target.store(16, Ordering::Relaxed);
        assert_eq!(ctl.step(&sh, 10.2e6, 0, 0.0), 8);
        assert_eq!(ctl.best_target, 8);
        sh.target.store(8, Ordering::Relaxed);
        assert_eq!(ctl.step(&sh, 10e6, 1, 0.0), 4);
    }

    #[tokio::test]
    async fn simultaneous_probes_reserve_distinct_paths_before_writing() {
        use crate::{AddRequest, Engine};

        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(Some(dir.path().join("state"))).unwrap();
        for n in 0..6 {
            engine.add(AddRequest {
                url: format!("https://example.org/{n}/same.bin"),
                start_paused: true,
                ..Default::default()
            }, None).unwrap();
        }
        let entries = engine.inner.tasks.read().clone();
        let barrier = Arc::new(std::sync::Barrier::new(entries.len()));
        let mut jobs = tokio::task::JoinSet::new();
        for entry in entries {
            let inner = engine.inner.clone();
            let root = dir.path().to_owned();
            let ready = barrier.clone();
            jobs.spawn_blocking(move || {
                ready.wait();
                reserve_path(&inner, &entry, &root, "same.bin")
            });
        }
        let mut paths = std::collections::HashSet::new();
        while let Some(path) = jobs.join_next().await {
            assert!(paths.insert(path.unwrap()));
        }
        assert_eq!(paths.len(), 6);
        engine.shutdown().await;
    }

    #[test]
    fn near_previous_throughput_avoids_blind_expansion() {
        let sh = Shared::new();
        let mut ctl = Controller::new(64, 16);
        sh.target.store(16, Ordering::Relaxed);
        assert_eq!(ctl.step(&sh, 90e6, 0, 92e6), 16);
    }
}
