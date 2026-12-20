use gagadown_core::{AddRequest, Engine, ProxyMode, Status};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// One socket stops responding after sending 16 KiB. Its remaining
// range is below the split floor, so a peer cannot simply steal half.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn small_stalled_tail_resumes_at_first_unwritten_byte() {
    const PART: usize = 64 << 10;
    const SIZE: usize = PART * 4;
    const CUT: usize = 16 << 10;
    let data = Arc::new((0..SIZE).map(|n| (n % 251) as u8).collect::<Vec<_>>());
    let resumed = Arc::new(AtomicBool::new(false));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/tail.bin", listener.local_addr().unwrap());
    let expected = data.clone();
    let observed = resumed.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let data = data.clone();
            let resumed = resumed.clone();
            tokio::spawn(async move {
                let mut request = vec![];
                let mut buf = [0; 1024];
                while !request.windows(4).any(|b| b == b"\r\n\r\n") {
                    let Ok(n) = socket.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    request.extend_from_slice(&buf[..n]);
                }
                let req = String::from_utf8_lossy(&request).to_ascii_lowercase();
                let range = req
                    .lines()
                    .find_map(|l| l.strip_prefix("range: bytes="))
                    .unwrap();
                let (a, b) = range.split_once('-').unwrap();
                let (start, end) = (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap());
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{SIZE}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    end + 1 - start
                );
                socket.write_all(head.as_bytes()).await.unwrap();
                if start == 0 && end > 0 {
                    socket.write_all(&data[..CUT]).await.unwrap();
                    tokio::time::sleep(Duration::from_secs(20)).await;
                } else {
                    if start == CUT {
                        resumed.store(true, Ordering::Relaxed);
                    }
                    let _ = socket.write_all(&data[start..=end]).await;
                }
            });
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(Some(dir.path().join("data"))).unwrap();
    let mut settings = engine.settings();
    settings.min_split_size = PART as u64;
    settings.initial_connections = 4;
    settings.max_connections_per_task = 4;
    settings.proxy.mode = ProxyMode::DirectOnly;
    engine.set_settings(settings).unwrap();
    engine
        .add(
            AddRequest {
                url,
                dir: Some(dir.path().join("dl")),
                ..Default::default()
            },
            None,
        )
        .unwrap();
    let task = tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            let view = engine.views(0).pop().unwrap();
            if matches!(view.status, Status::Completed | Status::Failed) {
                break view;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("tail waited for socket timeout");
    assert_eq!(task.status, Status::Completed, "{:?}", task.error);
    assert!(observed.load(Ordering::Relaxed));
    assert_eq!(std::fs::read(task.path.unwrap()).unwrap(), *expected);
    assert!(task.transfer.len() >= 3);
    assert_eq!(task.transfer[0], [0, 0, 0]);
    assert_eq!(task.transfer.last().unwrap()[1..], [SIZE as u64; 2]);
    assert!(
        task.transfer
            .windows(2)
            .all(|w| { w[0][0] < w[1][0] && w[0][1] <= w[1][1] && w[0][2] <= w[1][2] })
    );
    let record = engine.inner.tasks.read()[0].snapshot_record();
    let mut json = serde_json::to_value(record).unwrap();
    let saved: gagadown_core::task::TaskRecord = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(saved.transfer, task.transfer);
    assert_eq!(saved.splits, task.splits);
    // Records saved before the details chart have neither field.
    json.as_object_mut().unwrap().remove("transfer");
    json.as_object_mut().unwrap().remove("splits");
    let old: gagadown_core::task::TaskRecord = serde_json::from_value(json).unwrap();
    assert!(old.transfer.is_empty());
    assert_eq!(old.splits, 0);
    engine.shutdown().await;
}
