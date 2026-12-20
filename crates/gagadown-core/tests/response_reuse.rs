use gagadown_core::{AddRequest, Engine, Status, request::RequestSpec};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn download(preflight: bool, change_headers: bool) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/file.bin", listener.local_addr().unwrap());
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    let server = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut request = Vec::new();
            let mut buf = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = socket.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buf[..n]);
            }
            count.fetch_add(1, Ordering::SeqCst);
            let request = String::from_utf8_lossy(&request).to_lowercase();
            let data = if request.contains("cookie: session=old") {
                "previous"
            } else {
                "expected"
            };
            tokio::time::sleep(Duration::from_millis(150)).await;
            let _ = socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: 8\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n{data}").as_bytes()).await;
        }
    });
    let temp = tempfile::tempdir().unwrap();
    let engine = Engine::new(Some(temp.path().join("state"))).unwrap();
    let start = Instant::now();
    let probe = if preflight {
        let mut spec = RequestSpec::new(url.clone());
        if change_headers {
            spec.cookies = Some("session=old".to_owned());
        }
        Some(engine.probe(&spec).await.unwrap())
    } else {
        None
    };
    engine
        .add(
            AddRequest {
                url,
                dir: Some(temp.path().to_owned()),
                ..Default::default()
            },
            probe.as_ref(),
        )
        .unwrap();
    let view = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let v = engine.views(0).pop().unwrap();
            if matches!(v.status, Status::Failed | Status::Completed) {
                break v;
            }
            tokio::time::sleep(Duration::from_millis(4)).await;
        }
    })
    .await
    .unwrap();
    let n = requests.load(Ordering::SeqCst);
    eprintln!(
        "preflight={preflight} changed={change_headers} elapsed={:?} requests={n}",
        start.elapsed()
    );
    assert_eq!(view.status, Status::Completed);
    assert_eq!(std::fs::read(view.path.unwrap()).unwrap(), b"expected");
    server.abort();
    engine.shutdown().await;
    assert_eq!(n, if change_headers { 2 } else { 1 });
}

#[tokio::test]
async fn manual_download_reuses_full_response() {
    download(false, false).await;
}

#[tokio::test]
async fn browser_download_reuses_full_response() {
    download(true, false).await;
}

#[tokio::test]
async fn cached_response_never_crosses_sessions() {
    download(true, true).await;
}

#[tokio::test]
async fn pause_releases_the_download_slot_while_rate_limited() {
    let temp = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/limit.bin", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = [0; 4096];
        let _ = socket.read(&mut request).await.unwrap();
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 16384\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        socket.write_all(&[7; 16384]).await.unwrap();
    });
    let engine = Engine::new(Some(temp.path().join("state"))).unwrap();
    engine.inner.limiter.set_rate(1);
    let task = engine
        .add(
            AddRequest {
                url,
                dir: Some(temp.path().to_owned()),
                ..Default::default()
            },
            None,
        )
        .unwrap();
    server.await.unwrap();
    let entry = engine.inner.tasks.read()[0].clone();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(entry.run.lock().is_some());
    let start = Instant::now();
    engine.pause(task.id);
    let stopped = tokio::time::timeout(Duration::from_millis(700), async {
        while entry.run.lock().is_some() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    eprintln!("pause elapsed={:?}", start.elapsed());
    engine.inner.limiter.set_rate(0);
    engine.shutdown().await;
    assert!(stopped.is_ok(), "paused task still holds a download slot");
}
