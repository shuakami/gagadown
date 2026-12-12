use super::*;
struct UiTraceMakeWriter {
    tx: std::sync::mpsc::SyncSender<Vec<u8>>,
    dropped: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

struct UiTraceLine {
    tx: std::sync::mpsc::SyncSender<Vec<u8>>,
    dropped: std::sync::Arc<std::sync::atomic::AtomicU64>,
    bytes: Vec<u8>,
}

impl<'a> tracing_subscriber::fmt::writer::MakeWriter<'a> for UiTraceMakeWriter {
    type Writer = UiTraceLine;

    fn make_writer(&'a self) -> Self::Writer {
        UiTraceLine {
            tx: self.tx.clone(),
            dropped: self.dropped.clone(),
            bytes: Vec::with_capacity(256),
        }
    }
}

impl std::io::Write for UiTraceLine {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Drop for UiTraceLine {
    fn drop(&mut self) {
        if !self.bytes.is_empty() && self.tx.try_send(std::mem::take(&mut self.bytes)).is_err() {
            self.dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// Writes `crash.log` on panic and `freeze.log` when the UI thread is stuck in one stage.
pub fn install_diagnostics(dir: std::path::PathBuf) {
    // Dev Mode 默认开全量 UI 追踪并同时打到 stderr；GAGADOWN_UI_TRACE=1
    // 可单独只开文件日志（适合让普通用户抓一份不带 mock 行为的真实现场）。
    let dev = dev_mode();
    if dev || std::env::var_os("GAGADOWN_UI_TRACE").as_deref() == Some(std::ffi::OsStr::new("1")) {
        use tracing_subscriber::{filter::Targets, prelude::*};

        let log_path = dir.join("ui-debug.log");
        let log_file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&log_path);
        let log_file = match log_file {
            Ok(file) => Some(file),
            Err(err) => {
                eprintln!("GaGaDown: cannot open UI diagnostic log {}: {err}", log_path.display());
                // Keep the normal crash/freeze diagnostics installed below.
                None
            }
        };

        if let Some(log_file) = log_file {
            // Trace events are frequent; queue them off the UI/event-loop thread so
            // filesystem latency cannot become part of the stall being measured.
            let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(4096);
            let dropped = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
            let writer_dropped = dropped.clone();
            match std::thread::Builder::new()
                .name("ui-trace-writer".into())
                .spawn(move || {
                    use std::io::Write;
                    let mut out = std::io::BufWriter::new(log_file);
                    let mut pending = 0usize;
                    loop {
                        match rx.recv_timeout(Duration::from_millis(250)) {
                            Ok(line) => {
                                if out.write_all(&line).is_err() {
                                    break;
                                }
                                pending += 1;
                                if pending >= 64 {
                                    if out.flush().is_err() {
                                        break;
                                    }
                                    pending = 0;
                                }
                            }
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                                if pending > 0 && out.flush().is_err() {
                                    break;
                                }
                                pending = 0;
                            }
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                        let count = writer_dropped.swap(0, std::sync::atomic::Ordering::Relaxed);
                        if count > 0 {
                            let _ = writeln!(out, "[diagnostic] dropped {count} UI trace records (writer queue full)");
                            let _ = out.flush();
                            pending = 0;
                        }
                    }
                    let _ = out.flush();
                }) {
                Err(err) => eprintln!("GaGaDown: cannot start UI diagnostic writer: {err}"),
                Ok(_) => {
                    let make_writer = UiTraceMakeWriter { tx, dropped };
                    // 文件层收全量：UI 追踪需要逐帧完整时间线做停顿诊断。
                    let mut file_targets = Targets::new().with_target("gagadown_ui", tracing::Level::TRACE);
                    if dev {
                        file_targets = file_targets
                            .with_target("gagadown_app", tracing::Level::DEBUG)
                            .with_target("gagadown_core", tracing::Level::DEBUG);
                    }
                    let file_layer = tracing_subscriber::fmt::layer()
                        .with_timer(tracing_subscriber::fmt::time::uptime())
                        .with_ansi(false)
                        .with_writer(make_writer)
                        .with_filter(file_targets);
                    // dev 的 stderr 层收敛到 INFO+：逐帧事件只进文件不进终端。
                    let stderr_layer = dev.then(|| {
                        tracing_subscriber::fmt::layer()
                            .with_timer(tracing_subscriber::fmt::time::uptime())
                            .with_writer(std::io::stderr)
                            .with_filter(
                                Targets::new()
                                    .with_target("gagadown_ui", tracing::Level::INFO)
                                    .with_target("gagadown_app", tracing::Level::DEBUG)
                                    .with_target("gagadown_core", tracing::Level::DEBUG),
                            )
                    });
                    let result = tracing_subscriber::registry()
                        .with(file_layer)
                        .with(stderr_layer)
                        .try_init();
                    match result {
                        Ok(()) => {
                            tracing::info!(target: "gagadown_ui", log_path = %log_path.display(), "UI trace enabled")
                        }
                        Err(err) => eprintln!("GaGaDown: failed to initialize UI trace: {err}"),
                    }
                }
            }
        };
    }

    let crash = dir.join("crash.log");
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let bt = std::backtrace::Backtrace::force_capture();
        append(&crash, &format!("[{}] thread '{thread}' {info}\n{bt}\n\n", now_secs()));
        prev(info);
    }));
}

fn append(path: &Path, line: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Heartbeats run on the GPUI executor, including when only the tray is visible.
pub fn watchdog(dir: std::path::PathBuf) -> std::sync::mpsc::SyncSender<()> {
    use std::sync::mpsc::{RecvTimeoutError, sync_channel};
    let (tx, rx) = sync_channel(1);
    let _ = std::thread::Builder::new().name("ui-watchdog".into()).spawn(move || {
        let path = dir.join("freeze.log");
        let mut last = Instant::now();
        let mut tier = 0;
        loop {
            match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(()) => {
                    last = Instant::now();
                    tier = 0;
                }
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {
                    let secs = last.elapsed().as_secs();
                    if [2, 10, 30].get(tier).is_some_and(|limit| secs >= *limit) {
                        tier += 1;
                        append(&path, &format!("[{}] GPUI 事件循环已 {secs} 秒没有响应\n", now_secs()));
                        tracing::warn!(target:"gagadown_ui",secs,"UI watchdog");
                    }
                }
            }
        }
    });
    tx
}
