use gagadown_core::Engine;

#[tokio::test]
async fn same_data_directory_cannot_start_two_engines() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("state");
    let first = Engine::new(Some(dir.clone())).unwrap();
    assert!(Engine::new(Some(dir)).is_err(), "second engine must fail before scheduling shared tasks");
    let isolated = Engine::new(Some(tmp.path().join("isolated"))).unwrap();
    isolated.shutdown().await;
    first.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn instance_lock_is_held_during_background_history_loading() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("state");
    let startup = Engine::acquire(Some(dir.clone())).unwrap();
    assert!(Engine::new(Some(dir.clone())).is_err());
    let first = tokio::task::spawn_blocking(move || startup.start()).await.unwrap().unwrap();
    assert!(Engine::acquire(Some(dir)).is_err());
    first.shutdown().await;
}
