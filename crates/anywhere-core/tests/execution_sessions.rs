#![cfg(unix)]
use anywhere_core::core::execution::{
    ExecutionSessionManager, MAX_RUNNING_SESSIONS, MAX_STREAM_BYTES,
};
use anywhere_platform::process::ProcessRequest;
use anywhere_protocol::ExecutionSessionStatus;
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn request(directory: &Path, script: &str) -> ProcessRequest {
    ProcessRequest {
        environment: Default::default(),
        title: "Test task".into(),
        program: "/bin/sh".into(),
        arguments: vec!["-c".into(), script.into()],
        directory: directory.into(),
    }
}

fn wait(manager: &ExecutionSessionManager, id: &str) -> anywhere_protocol::ExecutionSessionDetail {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let detail = manager.detail(id).unwrap().unwrap();
        if !detail.summary.status.is_active() {
            return detail;
        }
        assert!(Instant::now() < deadline, "task did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_naturally_exited_process_can_be_polled_and_stopped_again() {
    let directory = tempfile::tempdir().unwrap();
    let mut process =
        anywhere_platform::process::OwnedProcess::spawn(&request(directory.path(), "exit 7"))
            .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    let status = loop {
        if let Some(status) = process.poll().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "child exit was not observed");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(status.code(), Some(7));
    assert_eq!(process.poll().unwrap(), Some(status));
    assert_eq!(process.stop().unwrap(), status);
}

#[test]
fn stdout_stderr_and_nonzero_exit_are_retained_and_arguments_are_literal() {
    let dir = tempfile::tempdir().unwrap();
    let manager = ExecutionSessionManager::default();
    let id = manager
        .start(request(
            dir.path(),
            "printf '中文🙂'; printf 'failure' >&2; exit 7",
        ))
        .unwrap();
    let detail = wait(&manager, &id);
    assert_eq!(detail.summary.status, ExecutionSessionStatus::Failed);
    assert_eq!(detail.summary.exit_code, Some(7));
    assert_eq!(
        manager.working_directory(&id).unwrap().as_deref(),
        dir.path().to_str()
    );
    assert_eq!(detail.stdout, "中文🙂");
    assert_eq!(detail.stderr, "failure");
    manager.stop(&id).unwrap(); // Completed tasks are never signalled again.
    assert_eq!(manager.detail(&id).unwrap().unwrap(), detail);
    manager.remove(&id).unwrap();
    assert!(manager.working_directory(&id).unwrap().is_none());
    assert!(manager.list().unwrap().is_empty());

    let literal = "$(touch unexpected); `whoami`";
    let id = manager
        .start(ProcessRequest {
            environment: Default::default(),
            title: "Literal".into(),
            program: "/usr/bin/printf".into(),
            arguments: vec!["%s".into(), literal.into()],
            directory: dir.path().into(),
        })
        .unwrap();
    assert_eq!(wait(&manager, &id).stdout, literal);
    assert!(!dir.path().join("unexpected").exists());
}

#[tokio::test]
async fn execution_updates_publish_start_output_and_completion() {
    let dir = tempfile::tempdir().unwrap();
    let manager = ExecutionSessionManager::default();
    let mut updates = manager.updates();
    let id = manager
        .start(request(
            dir.path(),
            "printf 'first'; sleep 0.05; printf 'second'",
        ))
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), updates.changed())
        .await
        .expect("start notification")
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if manager
                .detail(&id)
                .unwrap()
                .is_some_and(|detail| !detail.summary.status.is_active())
            {
                break;
            }
            updates.changed().await.unwrap();
        }
    })
    .await
    .expect("completion notification");
    let detail = manager.detail(&id).unwrap().unwrap();
    assert_eq!(detail.stdout, "firstsecond");
    assert_eq!(
        detail.summary.status,
        anywhere_protocol::ExecutionSessionStatus::Succeeded
    );
}

#[test]
fn high_output_never_blocks_process_exit_and_tail_is_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let manager = ExecutionSessionManager::default();
    let id = manager.start(request(dir.path(), "i=0; while [ $i -lt 24000 ]; do printf 'abcdefghijklmno\n'; printf 'stderr012345678\n' >&2; i=$((i+1)); done; printf 'END'; printf 'ERR-END' >&2")).unwrap();
    let detail = wait(&manager, &id);
    assert_eq!(detail.summary.status, ExecutionSessionStatus::Succeeded);
    assert!(detail.summary.output_truncated);
    assert!(detail.stdout.len() <= MAX_STREAM_BYTES);
    assert!(detail.stderr.len() <= MAX_STREAM_BYTES);
    assert!(detail.stdout.ends_with("END"));
    assert!(detail.stderr.ends_with("ERR-END"));
}

#[test]
fn stop_kills_descendants_and_releases_concurrency_slot() {
    let dir = tempfile::tempdir().unwrap();
    let manager = ExecutionSessionManager::default();
    let id = manager
        .start(request(
            dir.path(),
            "(sleep 0.3; printf orphan > orphan) & printf READY; wait",
        ))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !manager
        .detail(&id)
        .unwrap()
        .unwrap()
        .stdout
        .contains("READY")
    {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(manager.remove(&id).is_err());
    manager.stop(&id).unwrap();
    assert_eq!(
        wait(&manager, &id).summary.status,
        ExecutionSessionStatus::Stopped
    );
    std::thread::sleep(Duration::from_millis(350));
    assert!(!dir.path().join("orphan").exists());
    let ids: Vec<_> = (0..MAX_RUNNING_SESSIONS)
        .map(|_| manager.start(request(dir.path(), "sleep 30")).unwrap())
        .collect();
    assert!(manager.start(request(dir.path(), "sleep 30")).is_err());
    for id in ids {
        manager.stop(&id).unwrap();
        wait(&manager, &id);
    }
    let last = manager.start(request(dir.path(), "printf OK")).unwrap();
    assert_eq!(wait(&manager, &last).stdout, "OK");
    manager.shutdown().unwrap();
    assert!(manager.list().unwrap().is_empty());
    assert!(manager.start(request(dir.path(), "printf NO")).is_err());
}

#[test]
fn completed_results_are_evicted_but_running_tasks_are_retained() {
    let dir = tempfile::tempdir().unwrap();
    let manager = ExecutionSessionManager::default();
    let active = manager.start(request(dir.path(), "sleep 30")).unwrap();
    let first = manager.start(request(dir.path(), "printf FIRST")).unwrap();
    wait(&manager, &first);
    for _ in 0..32 {
        let id = manager.start(request(dir.path(), "printf OK")).unwrap();
        wait(&manager, &id);
    }
    assert_eq!(manager.list().unwrap().len(), 32);
    assert!(manager.detail(&first).unwrap().is_none());
    assert!(manager
        .detail(&active)
        .unwrap()
        .unwrap()
        .summary
        .status
        .is_active());
    manager.stop(&active).unwrap();
    wait(&manager, &active);
}

#[test]
fn output_revision_detects_full_tail_changes_and_completed_output_is_stable() {
    let dir = tempfile::tempdir().unwrap();
    let manager = ExecutionSessionManager::default();
    let id = manager.start(request(dir.path(),
        "head -c 131072 /dev/zero | tr '\\000' a; while [ ! -f continue ]; do sleep 0.01; done; printf b"
    )).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let first = loop {
        let detail = manager.detail(&id).unwrap().unwrap();
        if detail.stdout.len() == MAX_STREAM_BYTES {
            break detail;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(first.summary.output_revision > 0);
    let unchanged = manager.detail(&id).unwrap().unwrap();
    assert_eq!(
        unchanged.summary.output_revision,
        first.summary.output_revision
    );
    std::fs::write(dir.path().join("continue"), "").unwrap();
    let final_detail = wait(&manager, &id);
    assert_eq!(final_detail.stdout.len(), first.stdout.len());
    assert!(final_detail.stdout.ends_with('b'));
    assert!(final_detail.summary.output_revision > first.summary.output_revision);
    assert_eq!(manager.detail(&id).unwrap().unwrap(), final_detail);
}
