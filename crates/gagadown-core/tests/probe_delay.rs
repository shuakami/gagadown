use gagadown_core::{probe::probe, request::RequestSpec, route::build_client};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn valid_range_headers_do_not_wait_for_a_stalled_probe_body() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/file.bin", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        socket.read(&mut buf).await.unwrap();
        socket.write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/512000\r\nContent-Length: 1\r\n\r\n").await.unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
    });
    let client = build_client(None, false).unwrap();
    let req = RequestSpec::new(&url);
    let info = tokio::time::timeout(
        Duration::from_secs(1),
        probe(&client, &req, &url, "test", Duration::from_secs(10)),
    )
    .await
    .expect("optional connection reuse delayed the entire download")
    .unwrap();
    assert!(info.ranges);
    assert_eq!(info.size, Some(512000));
    server.abort();
}
