use super::*;
use crate::host::{
    AppHistoryItem, AppHistoryObjectAction, AppHistorySnapshot, ClipboardItem, ClipboardSnapshot,
    ExecutionDetail, ExecutionRow, WebPackage,
};
use anywhere_core::features::application_history::model::Notice as HistoryNotice;

fn clipboard_snapshot(ids: &[i64]) -> ClipboardSnapshot {
    ClipboardSnapshot {
        recording: true,
        recording_enabled: true,
        available: true,
        paused_until_ms: None,
        retention_days: 30,
        storage_usage: Some((ids.len() as u32, 0)),
        notice: None,
        items: ids
            .iter()
            .map(|id| ClipboardItem {
                id: *id,
                summary: format!("entry {id}"),
                kind: "text".to_owned(),
                copied_at_ms: 0,
                byte_count: 1,
            })
            .collect(),
    }
}

#[test]
fn clipboard_selection_requires_navigation_and_starts_at_boundaries() {
    let mut model = ClipboardPageModel::default();
    model.apply(clipboard_snapshot(&[10, 20, 30]));
    assert_eq!(model.selected_item(), None);

    model.select_next();
    assert_eq!(model.selected_item().map(|item| item.id), Some(10));
    model.select_next();
    model.select_next();
    assert_eq!(model.selected_item().map(|item| item.id), Some(30));
    model.select_next();
    assert_eq!(
        model.selected_item().map(|item| item.id),
        Some(30),
        "clipboard navigation clamps at the last row"
    );
    model.select_previous();
    assert_eq!(model.selected_item().map(|item| item.id), Some(20));
    model.reset_selection();
    model.select_previous();
    assert_eq!(model.selected_item().map(|item| item.id), Some(10));

    model.apply(clipboard_snapshot(&[10, 30]));
    assert_eq!(model.selected_item().map(|item| item.id), Some(10));
    model.apply(clipboard_snapshot(&[10]));
    assert_eq!(model.selected_item().map(|item| item.id), Some(10));
}

#[test]
fn file_filter_cycle_covers_every_product_type() {
    let mut model = FileSearchPageModel::default();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..10 {
        seen.insert(format!("{:?}", model.filter));
        model.next_filter();
    }
    assert_eq!(model.filter, FileSearchFilter::All);
    assert_eq!(seen.len(), 10);
}

#[test]
fn web_package_keyboard_selection_wraps_in_both_directions() {
    let package = |id: &str| WebPackage {
        source_id: "source".into(),
        id: id.to_owned(),
        name: id.to_owned(),
        version: "1.0.0".to_owned(),
        digest: String::new(),
        entry: "index.html".to_owned(),
        enabled: false,
        available: true,
        rollback: false,
        builtin: false,
        permission_count: 0,
        open_action_id: None,
        diagnostics: vec![],
    };
    let mut model = WebPageModel::default();
    model.apply(vec![package("one"), package("two")]);
    assert_eq!(model.selected, 0);
    model.select_next();
    assert_eq!(model.selected, 1);
    model.select_next();
    assert_eq!(model.selected, 0);
    model.select_previous();
    assert_eq!(model.selected, 1);
}

#[test]
fn task_details_accept_only_the_latest_matching_request() {
    let row = |id: &str| ExecutionRow {
        id: id.to_owned(),
        title: id.to_owned(),
        directory: "/tmp".to_owned(),
        command: "true".to_owned(),
        status: anywhere_protocol::ExecutionSessionStatus::Succeeded,
        output_revision: 0,
        exit_code: Some(0),
        started_at_ms: 0,
        finished_at_ms: Some(1),
        output_truncated: false,
        error: None,
    };
    let detail = |id: &str, output: &str| ExecutionDetail {
        row: row(id),
        stdout: output.into(),
        stderr: "".into(),
    };
    let mut model = TasksPageModel::default();
    model.apply_rows(vec![row("a"), row("b")]);
    let older = model.begin_detail_request().unwrap();
    model.selected = 1;
    model.clear_detail();
    let latest = model.begin_detail_request().unwrap();
    assert!(!model.finish_detail_request(older));
    assert!(model.detail.is_none());
    assert!(model.finish_detail_request(latest));
    model.apply_detail(detail("b", "latest"));
    assert_eq!(
        model.detail.as_ref().map(|detail| detail.stdout.as_str()),
        Some("latest")
    );
    model.apply_rows(vec![row("a")]);
    assert!(model.detail.is_none());
}

#[test]
fn task_details_refresh_only_when_the_selected_summary_changes() {
    let row = ExecutionRow {
        id: "task".to_owned(),
        title: "task".to_owned(),
        directory: "/tmp".to_owned(),
        command: "true".to_owned(),
        status: anywhere_protocol::ExecutionSessionStatus::Running,
        output_revision: 3,
        exit_code: None,
        started_at_ms: 0,
        finished_at_ms: None,
        output_truncated: false,
        error: None,
    };
    let mut model = TasksPageModel::default();
    model.apply_rows(vec![row.clone()]);
    assert!(!model.detail_is_current());
    let request = model.begin_detail_request().unwrap();
    let mut changed = row.clone();
    changed.output_revision += 1;
    model.apply_rows(vec![changed.clone()]);
    assert!(model.begin_detail_request().is_none());
    assert!(model.finish_detail_request(request));
    model.apply_detail(ExecutionDetail {
        row,
        stdout: "output".into(),
        stderr: "".into(),
    });
    assert!(!model.detail_is_current());

    let request = model.begin_detail_request().unwrap();
    assert!(model.finish_detail_request(request));
    let mut finished = changed.clone();
    finished.output_revision += 1;
    finished.status = anywhere_protocol::ExecutionSessionStatus::Succeeded;
    model.apply_detail(ExecutionDetail {
        row: finished,
        stdout: "latest output".into(),
        stderr: "".into(),
    });
    assert!(model.detail_is_current());
    changed.output_revision += 1;
    changed.status = anywhere_protocol::ExecutionSessionStatus::Stopping;
    model.apply_rows(vec![changed]);
    assert!(model.detail_is_current());
}

#[test]
fn task_filter_navigates_only_visible_rows() {
    let row = |id: &str, directory: &str| ExecutionRow {
        id: id.to_owned(),
        title: id.to_owned(),
        directory: directory.to_owned(),
        command: "true".to_owned(),
        status: anywhere_protocol::ExecutionSessionStatus::Succeeded,
        output_revision: 0,
        exit_code: Some(0),
        started_at_ms: 0,
        finished_at_ms: Some(1),
        output_truncated: false,
        error: None,
    };
    let mut model = TasksPageModel::default();
    model.apply_rows(vec![
        row("cargo-check", "/work/site"),
        row("npm-test", "/work/web"),
        row("cargo-test", "/work/site"),
    ]);
    model.set_filter("cargo site".to_owned());
    assert_eq!(
        model.visible_indices().as_ref(),
        &[0, 2],
        "every filter term must match the task or its directory"
    );
    model.set_filter("cargo".to_owned());
    assert_eq!(model.visible_indices().as_ref(), &[0, 2]);
    assert_eq!(
        model.selected_row().map(|row| row.id.as_str()),
        Some("cargo-check")
    );
    model.select_next_visible();
    assert_eq!(
        model.selected_row().map(|row| row.id.as_str()),
        Some("cargo-test")
    );
    model.select_next_visible();
    assert_eq!(
        model.selected_row().map(|row| row.id.as_str()),
        Some("cargo-test"),
        "task navigation clamps at the end of the visible filter"
    );
    model.select_previous_visible();
    assert_eq!(
        model.selected_row().map(|row| row.id.as_str()),
        Some("cargo-check")
    );
    model.select_previous_visible();
    assert_eq!(
        model.selected_row().map(|row| row.id.as_str()),
        Some("cargo-check"),
        "task navigation clamps at the start of the visible filter"
    );
}

#[test]
fn task_refresh_keeps_selection_on_a_visible_filtered_row() {
    let row = |id: &str, directory: &str| ExecutionRow {
        id: id.to_owned(),
        title: id.to_owned(),
        directory: directory.to_owned(),
        command: "true".to_owned(),
        status: anywhere_protocol::ExecutionSessionStatus::Succeeded,
        output_revision: 0,
        exit_code: Some(0),
        started_at_ms: 0,
        finished_at_ms: Some(1),
        output_truncated: false,
        error: None,
    };
    let mut model = TasksPageModel::default();
    model.apply_rows(vec![
        row("alpha-a", "/work/alpha"),
        row("beta-a", "/work/beta"),
        row("alpha-selected", "/work/alpha"),
        row("beta-b", "/work/beta"),
    ]);
    model.set_filter("alpha".to_owned());
    model.selected = 2;
    model.apply_rows(vec![
        row("beta-new-a", "/work/beta"),
        row("alpha-new", "/work/alpha"),
        row("beta-new-b", "/work/beta"),
        row("beta-new-c", "/work/beta"),
    ]);
    assert_eq!(
        model.selected_row().map(|row| row.id.as_str()),
        Some("alpha-new")
    );
    assert!(model.visible_indices().contains(&model.selected));
}

#[test]
fn task_rows_keep_the_nearest_position_when_the_selected_task_disappears() {
    let row = |id: &str| ExecutionRow {
        id: id.to_owned(),
        title: id.to_owned(),
        directory: "/tmp".to_owned(),
        command: "true".to_owned(),
        status: anywhere_protocol::ExecutionSessionStatus::Succeeded,
        output_revision: 0,
        exit_code: Some(0),
        started_at_ms: 0,
        finished_at_ms: Some(1),
        output_truncated: false,
        error: None,
    };
    let mut model = TasksPageModel::default();
    model.apply_rows(vec![row("a"), row("b"), row("c"), row("d")]);
    model.selected = 2;
    model.apply_rows(vec![row("a"), row("b"), row("d")]);
    assert_eq!(
        model.selected_row().map(|row| row.id.as_str()),
        Some("d"),
        "a removed selected task keeps the same position when possible"
    );
    model.apply_rows(vec![row("a")]);
    assert_eq!(model.selected_row().map(|row| row.id.as_str()), Some("a"));
}

#[test]
fn task_output_follow_uses_distance_from_the_bottom() {
    let mut model = TasksPageModel::default();
    model.update_follow_output(gpui_kit::px(-100.), gpui_kit::px(100.));
    assert!(model.follow_output);
    model.update_follow_output(gpui_kit::px(0.), gpui_kit::px(100.));
    assert!(!model.follow_output);
    model.request_follow_output();
    assert!(model.follow_output);
    assert!(model.take_follow_output_request());
    assert!(!model.take_follow_output_request());
}

#[test]
fn task_follow_output_request_validates_task_stream_generation_and_visibility() {
    let mut model = TasksPageModel::default();
    let detail = |id: &str| crate::host::ExecutionDetail {
        row: ExecutionRow {
            id: id.to_owned(),
            title: id.to_owned(),
            directory: "/tmp".to_owned(),
            command: "true".to_owned(),
            status: anywhere_protocol::ExecutionSessionStatus::Running,
            output_revision: 1,
            exit_code: None,
            started_at_ms: 0,
            finished_at_ms: None,
            output_truncated: false,
            error: None,
        },
        stdout: gpui_kit::SharedString::from("out"),
        stderr: gpui_kit::SharedString::from("err"),
    };
    model.detail = Some(detail("t1"));
    model.request_follow_output();
    let req = model
        .take_follow_output_request_for("t1", false)
        .expect("follow request");
    assert!(model.is_follow_output_request_current(&req, true));
    assert!(!model.is_follow_output_request_current(&req, false));

    // Manual scroll up cancels the pending callback.
    model.update_follow_output(gpui_kit::px(0.), gpui_kit::px(100.));
    assert!(!model.is_follow_output_request_current(&req, true));

    // Switching streams invalidates prior callback even when following resumes.
    model.request_follow_output();
    let stdout_req = model.take_follow_output_request_for("t1", false).unwrap();
    model.set_diagnostics(true);
    assert!(!model.is_follow_output_request_current(&stdout_req, true));
    let stderr_req = model.take_follow_output_request_for("t1", true).unwrap();
    assert!(model.is_follow_output_request_current(&stderr_req, true));

    // Switching task or releasing workspace invalidates prior callback.
    model.detail = Some(detail("t2"));
    assert!(!model.is_follow_output_request_current(&stderr_req, true));
    model.request_follow_output();
    let reopened = model.take_follow_output_request_for("t2", true).unwrap();
    model.release_workspace();
    model.detail = Some(detail("t2"));
    model.diagnostics = true;
    assert!(!model.is_follow_output_request_current(&reopened, true));
}

#[test]
fn incremental_task_output_lines_match_full_scan_for_appends_wraps_and_replacements() {
    let steps = [
        "".to_owned(),
        "hello".to_owned(),
        "hello world\n".to_owned(),
        "hello world\n\n\n".to_owned(),
        format!("hello world\n\n\n{}", "a".repeat(256)),
        format!("hello world\n\n\n{}b", "a".repeat(256)),
        format!("hello world\n\n\n{}b\n你好世界", "a".repeat(256)),
        "replaced-shorter\nline2".to_owned(),
        "prefix-changed-same-length\n".to_owned(),
    ];
    let mut incremental = TasksPageModel::default();
    type LineRanges = Vec<std::ops::Range<usize>>;
    let mut prev_frame_lines: Option<(std::sync::Arc<LineRanges>, LineRanges)> = None;
    for step in steps {
        let shared = gpui_kit::SharedString::from(step.clone());
        let (inc_lines, inc_longest) = incremental.output_lines_and_longest(shared.clone());
        if let Some((old_arc, expected_snapshot)) = prev_frame_lines.take() {
            // Prior frame snapshots must stay immutable after subsequent appends.
            assert_eq!(old_arc.as_slice(), expected_snapshot.as_slice());
        }
        prev_frame_lines = Some((inc_lines.clone(), (*inc_lines).clone()));

        let mut fresh = TasksPageModel::default();
        let (full_lines, full_longest) = fresh.output_lines_and_longest(shared);
        assert_eq!(inc_lines.as_slice(), full_lines.as_slice(), "text={step:?}");
        assert_eq!(inc_longest, full_longest, "text={step:?}");
    }
}

#[test]
fn app_history_actions_reject_stale_owners_and_localize_notices() {
    let item = |id: &str| AppHistoryItem {
        id: id.to_owned(),
        object_key: id.to_owned(),
        source_id: "code".to_owned(),
        title: id.to_owned(),
        value: format!("/tmp/{id}"),
        kind: "file",
        can_open: true,
    };
    let mut model = AppHistoryPageModel::default();
    model.apply(AppHistorySnapshot {
        source_id: "code".to_owned(),
        items: vec![item("a"), item("b")],
        failed_sources: vec![],
        notice: Some(HistoryNotice::Busy),
    });
    assert_eq!(
        model.notice_text(crate::l10n::Locale::En),
        Some(crate::l10n::app_history_busy(crate::l10n::Locale::En))
    );

    let older = model.begin_object_actions_request("a".to_owned(), 7);
    model.select_next();
    let latest = model.begin_object_actions_request("b".to_owned(), 7);
    assert!(!model.apply_object_actions(
        older,
        "a",
        7,
        vec![AppHistoryObjectAction {
            id: "old".to_owned(),
            title: "Old".to_owned(),
            localized_titles: Default::default(),
            enabled: true,
        }],
    ));
    assert!(model.apply_object_actions(
        latest,
        "b",
        7,
        vec![AppHistoryObjectAction {
            id: "new".to_owned(),
            title: "New".to_owned(),
            localized_titles: Default::default(),
            enabled: true,
        }],
    ));
    assert_eq!(
        model
            .selected_object_action()
            .map(|action| action.id.as_str()),
        Some("new")
    );
    model.select_object_action_next();
    assert_eq!(model.object_action_selected, model.object_actions.len());
    model.select_object_action_next();
    assert_eq!(model.object_action_selected, 0);
    model.select_object_action_previous();
    assert_eq!(model.object_action_selected, model.object_actions.len());
    let failed = model.begin_object_actions_request("a".to_owned(), 7);
    assert!(!model.fail_object_actions(older));
    assert!(model.object_actions_active);
    assert!(model.fail_object_actions(failed));
    assert!(!model.object_actions_active);
    assert!(model.object_actions.is_empty());

    model.failed_sources = true;
    assert_eq!(
        model.notice_text(crate::l10n::Locale::Zh),
        Some(crate::l10n::app_history_read_failed(
            crate::l10n::Locale::Zh
        ))
    );
}

#[test]
fn app_history_disambiguates_same_named_workspaces_and_rejects_old_rows() {
    let item = |id: &str, team: &str| AppHistoryItem {
        id: id.into(),
        object_key: team.into(),
        source_id: "vscode".into(),
        title: "Shared".into(),
        value: std::path::PathBuf::from("projects")
            .join(team)
            .join("2026")
            .join("workspaces")
            .join("Shared.code-workspace")
            .to_str()
            .unwrap()
            .to_owned(),
        kind: "workspace",
        can_open: true,
    };
    let snapshot = |items| AppHistorySnapshot {
        source_id: "vscode".into(),
        items,
        failed_sources: vec![],
        notice: None,
    };
    let mut model = AppHistoryPageModel::default();
    model.apply(snapshot(vec![item("1:a", "团队 A"), item("1:b", "团队 B")]));
    assert_eq!(model.distinct_location("1:a"), Some("… › 团队 A › …"));
    assert_eq!(model.distinct_location("1:b"), Some("… › 团队 B › …"));
    assert!(model.select_rendered_item(0, "1:a"));

    model.loading = true;
    assert!(model.item_for_action().is_none());
    assert!(!model.select_rendered_item(0, "1:a"));
    model.apply(snapshot(vec![item("2:b", "团队 B"), item("2:a", "团队 A")]));
    assert!(!model.select_rendered_item(0, "1:a"));
    assert_eq!(model.item_for_action().unwrap().id, "2:a");
    assert_eq!(model.distinct_location("2:a"), Some("… › 团队 A › …"));

    model.apply(snapshot(vec![item("3:a", "团队 A")]));
    assert_eq!(model.distinct_location("3:a"), None);
}

#[test]
fn app_history_refresh_preserves_identity_and_a_new_query_resets_selection() {
    let item = |id: &str| AppHistoryItem {
        id: format!("row-{id}"),
        object_key: format!("object-{id}"),
        source_id: "code".to_owned(),
        title: id.to_owned(),
        value: format!("/tmp/{id}"),
        kind: "file",
        can_open: true,
    };
    let snapshot = |items| AppHistorySnapshot {
        source_id: "code".to_owned(),
        items,
        failed_sources: vec![],
        notice: None,
    };
    let mut model = AppHistoryPageModel::default();
    model.apply(snapshot(vec![item("a"), item("b"), item("c")]));
    model.select_next();
    model.select_next();
    assert_eq!(
        model.selected_item().map(|item| item.object_key.as_str()),
        Some("object-c")
    );

    model.apply(snapshot(vec![
        item("new-a"),
        item("new-b"),
        item("a"),
        item("b"),
        item("c"),
    ]));
    assert_eq!(
        model.selected_item().map(|item| item.object_key.as_str()),
        Some("object-c"),
        "a refresh keeps the selected object identity"
    );
    assert_eq!(model.selected, 4);
    model.select_next();
    assert_eq!(model.selected, 4, "history navigation clamps at the end");
    model.select_previous();
    assert_eq!(model.selected, 3);
    model.selected = 0;
    model.select_previous();
    assert_eq!(model.selected, 0, "history navigation clamps at the start");

    model.set_query("new".to_owned());
    model.apply(snapshot(vec![item("new-a"), item("new-b")]));
    assert_eq!(model.selected, 0);
    assert_eq!(
        model.selected_item().map(|item| item.object_key.as_str()),
        Some("object-new-a")
    );

    model.begin_open();
    assert!(model.query.is_empty());
    assert!(model.items.is_empty());
    assert!(model.loading);
    assert_eq!(model.selected, 0);
    model.apply(snapshot(vec![item("fresh")]));
    model.fail();
    assert!(model.items.is_empty());
    assert!(!model.loading);
}

#[test]
fn browser_tabs_snapshot_preserves_static_profile_selection_and_clears_old_items() {
    use crate::host::{
        BrowserKind, BrowserWorkbenchAvailability, BrowserWorkbenchEntryKind, BrowserWorkbenchItem,
        BrowserWorkbenchMode, BrowserWorkbenchProfile, BrowserWorkbenchViewSnapshot,
    };

    let mut model = BrowserPageModel::default();
    model.begin_open(BrowserKind::Chrome, BrowserWorkbenchMode::Bookmarks);
    assert!(model.apply_snapshot(BrowserWorkbenchViewSnapshot {
        revision: model.revision,
        browser: BrowserKind::Chrome,
        mode: BrowserWorkbenchMode::Bookmarks,
        query: String::new(),
        availability: BrowserWorkbenchAvailability::Ready,
        truncated: false,
        warnings: vec![],
        profiles: vec![BrowserWorkbenchProfile {
            id: "Profile 1".into(),
            display_name: "Work".into(),
        }],
        selected_profile_id: Some("Profile 1".into()),
        items: vec![BrowserWorkbenchItem {
            id: "bm-1".into(),
            kind: BrowserWorkbenchEntryKind::Bookmark,
            browser: BrowserKind::Chrome,
            title: "Docs".into(),
            url: "https://example.org".into(),
            subtitle: "Work".into(),
            location_label: "Work".into(),
            profile_id: Some("Profile 1".into()),
            profile_name: Some("Work".into()),
            active: false,
            incognito: false,
            visit_count: 0,
            timestamp_ms: 0,
            tab_target: None,
        }],
    }));
    assert_eq!(model.profile_id.as_deref(), Some("Profile 1"));

    // Switching to Tabs clears items and ignores empty Tabs selected_profile_id.
    assert!(model.set_mode(BrowserWorkbenchMode::Tabs));
    assert!(model.items.is_empty());
    let rev = model.next_query_revision();
    assert!(model.apply_snapshot(BrowserWorkbenchViewSnapshot {
        revision: rev,
        browser: BrowserKind::Chrome,
        mode: BrowserWorkbenchMode::Tabs,
        query: String::new(),
        availability: BrowserWorkbenchAvailability::Ready,
        truncated: false,
        warnings: vec![],
        profiles: vec![],
        selected_profile_id: None,
        items: vec![BrowserWorkbenchItem {
            id: "tab-1".into(),
            kind: BrowserWorkbenchEntryKind::Tab,
            browser: BrowserKind::Chrome,
            title: "Tab".into(),
            url: "https://example.com".into(),
            subtitle: "Tab".into(),
            location_label: "".into(),
            profile_id: None,
            profile_name: None,
            active: true,
            incognito: false,
            visit_count: 0,
            timestamp_ms: 0,
            tab_target: Some(crate::host::BrowserTabTarget {
                browser: BrowserKind::Chrome,
                pid: 42,
                instance_id: "proc:42:1".into(),
                window_id: "1".into(),
                tab_id: "100".into(),
            }),
        }],
    }));
    assert_eq!(model.profile_id.as_deref(), Some("Profile 1"));

    // Moving to History keeps "Profile 1" and clears tab items immediately.
    assert!(model.set_mode(BrowserWorkbenchMode::History));
    assert!(model.items.is_empty());
    assert_eq!(model.profile_id.as_deref(), Some("Profile 1"));
}
