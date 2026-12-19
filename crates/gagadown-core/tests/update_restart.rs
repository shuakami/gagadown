use gagadown_core::{AddRequest, Engine, task::Status};

#[tokio::test]
async fn restart_does_not_requeue_an_installer_from_an_old_snapshot() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let engine = Engine::new(Some(tmp.path().join("fixture"))).unwrap();
    let updates = data.join("updates");
    std::fs::create_dir_all(&updates).unwrap();
    let name = "gagadown-update-v0.1.27.exe";
    let installer = updates.join(name);
    std::fs::write(&installer, b"installed").unwrap();
    engine
        .add(
            AddRequest {
                url: "http://127.0.0.1:1/setup.exe".into(),
                filename: Some(name.into()),
                dir: Some(updates),
                source: Some("updater".into()),
                start_paused: true,
                ..Default::default()
            },
            None,
        )
        .unwrap();
    let mut update = engine.inner.tasks.read()[0].snapshot_record();
    update.status = Status::Running;
    update.path = Some(installer.clone());
    let mut manual = update.clone();
    manual.id = uuid::Uuid::new_v4();
    manual.source = "manual".into();
    manual.status = Status::Paused;
    manual.dir = tmp.path().join("downloads");
    manual.path = None;
    let snapshot = serde_json::json!({"tasks": [update, manual], "deleted": []});
    std::fs::write(data.join("state.json"), snapshot.to_string()).unwrap();
    let restarted = Engine::new(Some(data.clone())).unwrap();
    let views = restarted.views(0);
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].id, manual.id);
    assert_eq!(views[0].status, Status::Paused);
    let retry = restarted
        .add(
            AddRequest {
                url: manual.spec.url.clone(),
                filename: Some(name.into()),
                dir: Some(data.join("updates")),
                source: Some("updater".into()),
                start_paused: true,
                ..Default::default()
            },
            None,
        )
        .unwrap();
    assert_ne!(retry.id, manual.id);
    restarted.save().unwrap();
    // Copy to a new directory so the startup filter cannot hide a save regression.
    let copy = tmp.path().join("copy");
    std::fs::create_dir_all(&copy).unwrap();
    std::fs::copy(data.join("state.json"), copy.join("state.json")).unwrap();
    let saved = Engine::new(Some(copy)).unwrap();
    assert_eq!(saved.views(0).len(), 1);
    assert_eq!(saved.views(0)[0].id, manual.id);
    saved.shutdown().await;
    assert_eq!(std::fs::read(installer).unwrap(), b"installed");
    restarted.shutdown().await;
    engine.shutdown().await;
}
