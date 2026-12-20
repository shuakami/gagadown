use gagadown_core::{AddRequest, Engine, RemoveMode, Status};
use std::collections::HashMap;
use std::sync::Arc;

#[tokio::test]
async fn completed_history_reuses_views_and_invalidates_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(Some(dir.path().join("state"))).unwrap();
    let task = engine
        .add(
            AddRequest {
                url: "https://example.org/path/file.bin".into(),
                start_paused: true,
                ..Default::default()
            },
            None,
        )
        .unwrap();
    let path = dir.path().join("file.bin");
    let entry = engine.inner.tasks.read()[0].clone();
    entry.with(|r| {
        r.status = Status::Completed;
        r.filename = "file.bin".into();
        r.path = Some(path.clone());
    });
    let mut missing = HashMap::new();
    let before = engine.desktop_views(120, &missing);
    let same = engine.desktop_views(120, &missing);
    assert!(Arc::ptr_eq(&before[0], &same[0]));
    missing.insert(task.id, path);
    let gone = engine.desktop_views(120, &missing);
    assert!(gone[0].file_missing);
    assert!(!before[0].file_missing);
    entry.with(|r| {
        r.filename = "new.bin".into();
        r.path = Some(dir.path().join("new.bin"));
    });
    let changed = engine.desktop_views(120, &missing);
    assert_eq!(changed[0].filename, "new.bin");
    assert!(!changed[0].file_missing);
    entry.log("after completion");
    assert_eq!(
        engine.desktop_views(120, &missing)[0]
            .log
            .last()
            .unwrap()
            .text,
        "after completion"
    );
    entry.with(|r| r.status = Status::Paused);
    assert_eq!(
        engine.desktop_views(120, &missing)[0].status,
        Status::Paused
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn grouped_removal_only_moves_requested_records_and_allows_restore() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(Some(dir.path().join("state"))).unwrap();
    let mut ids = vec![];
    for i in 0..4 {
        let out = engine
            .add(
                AddRequest {
                    url: format!("https://example.org/file-{i}.bin"),
                    start_paused: true,
                    ..Default::default()
                },
                None,
            )
            .unwrap();
        ids.push(out.id);
    }
    let before = engine.deleted_revision();
    engine
        .remove_many(&[ids[0], ids[0], ids[2]], RemoveMode::KeepFiles)
        .await;
    assert_eq!(engine.deleted().len(), 2);
    let removed = engine.deleted_revision();
    assert_ne!(before, removed);
    let kept: Vec<_> = engine.progress_views(0).iter().map(|v| v.id).collect();
    assert_eq!(kept, [ids[3], ids[1]]);
    assert!(engine.restore(ids[2]));
    assert_ne!(removed, engine.deleted_revision());
    assert!(engine.restore(ids[0]));
    assert_eq!(engine.progress_views(0).len(), 4);
    engine.shutdown().await;
}

#[tokio::test]
async fn failed_group_member_is_retained_and_successful_one_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(Some(dir.path().join("state"))).unwrap();
    let mut ids = vec![];
    for i in 0..2 {
        let task = engine
            .add(
                AddRequest {
                    url: format!("https://example.org/file-{i}.bin"),
                    start_paused: true,
                    ..Default::default()
                },
                None,
            )
            .unwrap();
        ids.push(task.id);
        let path = dir.path().join(format!("file-{i}.bin"));
        if i == 0 {
            std::fs::create_dir(&path).unwrap();
        } else {
            std::fs::write(&path, b"test").unwrap();
        }
        engine.inner.tasks.read()[0].with(|r| {
            r.status = Status::Completed;
            r.path = Some(path);
        });
    }
    engine.remove_many(&ids, RemoveMode::DeleteFiles).await;
    let views = engine.progress_views(0);
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].id, ids[0]);
    assert!(!dir.path().join("file-1.bin").exists());
    assert!(dir.path().join("file-0.bin").is_dir());
    engine.shutdown().await;
}

#[tokio::test]
async fn batch_validates_each_url_and_reuses_existing_and_pasted_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(Some(dir.path().join("state"))).unwrap();
    let first = "https://example.org/a";
    let second = "https://example.org/b";
    let original = engine.add_urls(&[first], true).pop().unwrap().unwrap();
    let mut results = engine
        .add_urls(&[first, "ftp://example.org/b", second, second], true)
        .into_iter();
    let existing = results.next().unwrap().unwrap();
    assert!(existing.existed);
    assert_eq!(existing.id, original.id);
    assert!(results.next().unwrap().is_err());
    let added = results.next().unwrap().unwrap();
    let repeated = results.next().unwrap().unwrap();
    assert!(!added.existed);
    assert!(repeated.existed);
    assert_eq!(repeated.id, added.id);
    assert!(results.next().is_none());
    let views = engine.progress_views(0);
    assert_eq!(views.len(), 2);
    assert!(views.iter().all(|v| v.status == Status::Paused));
    engine
        .remove_many(&[original.id, added.id], RemoveMode::KeepFiles)
        .await;
    let removed = engine.deleted_revision();
    engine.purge_deleted(Some(added.id));
    let purged = engine.deleted_revision();
    assert_ne!(purged, removed);
    assert_eq!(engine.deleted().len(), 1);
    engine.purge_deleted(Some(added.id));
    assert_eq!(purged, engine.deleted_revision());
    assert!(engine.restore(original.id));
    engine.shutdown().await;
}
