use super::*;
use crate::host::ExecutionRow;
use crate::test_support::open_window;
use gpui_kit::{test::TestWindowExt as _, AnyWindowHandle, TestAppContext, WindowOptions};

fn task_row(
    id: &str,
    title: &str,
    status: anywhere_protocol::ExecutionSessionStatus,
) -> ExecutionRow {
    ExecutionRow {
        id: id.to_owned(),
        title: title.to_owned(),
        directory: "/Projects/anywhere".to_owned(),
        command: "cargo test".to_owned(),
        status,
        output_revision: 0,
        exit_code: None,
        started_at_ms: 0,
        finished_at_ms: None,
        output_truncated: false,
        error: None,
    }
}

fn open_tasks_view(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<LauncherView>) {
    cx.update(gpui_kit::init);
    cx.update(crate::launcher::bind_keys);
    open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            ..Default::default()
        },
        |window, cx| cx.new(|cx| LauncherView::new(window, cx)),
    )
}

fn update_tasks<R>(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    view: &Entity<LauncherView>,
    update: impl FnOnce(&mut LauncherView, &mut Window, &mut Context<LauncherView>) -> R,
) -> R {
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| update(view, window, cx))
    })
    .unwrap()
}

fn render_tasks(cx: &mut TestAppContext, window: AnyWindowHandle) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
    })
    .unwrap();
}

#[gpui_kit::test]
fn stop_confirmation_defaults_to_cancel_and_exposes_keyboard_focus(cx: &mut TestAppContext) {
    let (window, view) = open_tasks_view(cx);
    update_tasks(cx, window, &view, |view, window, cx| {
        view.screen = Screen::Tasks;
        view.kind = ViewKind::Tasks;
        view.presence.presented = true;
        view.tasks.model.apply_rows(vec![task_row(
            "task-one",
            "Build Anywhere",
            anywhere_protocol::ExecutionSessionStatus::Running,
        )]);
        view.surface_focus_handle.focus(window, cx);
        view.stop_selected_execution(cx);
        let confirmation = view
            .tasks
            .model
            .stop_confirmation
            .as_ref()
            .expect("stop confirmation opens");
        assert_eq!(confirmation.task_id, "task-one");
        assert_eq!(confirmation.title, "Build Anywhere");
        assert_eq!(confirmation.target, "/Projects/anywhere");
        assert!(view.tasks.model.stop_confirmation_open());
        assert_eq!(
            view.tasks.model.stop_confirmation_choice,
            StopConfirmationChoice::Cancel
        );
    });
    cx.run_until_parked();
    render_tasks(cx, window);
    cx.run_until_parked();

    update_tasks(cx, window, &view, |view, window, cx| {
        assert!(window.try_find("task-stop-confirmation").is_some());
        assert!(window.try_find("task-stop-cancel").is_some());
        assert!(window.try_find("task-stop-confirm").is_some());
        let focus = view
            .tasks
            .controls
            .stop_confirm_focus
            .as_ref()
            .expect("dialog focus handles");
        assert!(focus.cancel.is_focused(window), "cancel is default focus");
        assert_eq!(window.focused(cx), Some(focus.cancel.clone()));

        view.handle_tasks_navigation_key("right", false, window, cx);
    });
    cx.run_until_parked();
    update_tasks(cx, window, &view, |view, window, cx| {
        assert_eq!(
            view.tasks.model.stop_confirmation_choice,
            StopConfirmationChoice::Stop
        );
        let focus = view.tasks.controls.stop_confirm_focus.as_ref().unwrap();
        assert!(focus.confirm.is_focused(window));

        view.handle_tasks_navigation_key("tab", false, window, cx);
    });
    cx.run_until_parked();
    update_tasks(cx, window, &view, |view, window, cx| {
        assert_eq!(
            view.tasks.model.stop_confirmation_choice,
            StopConfirmationChoice::Cancel
        );
        let focus = view.tasks.controls.stop_confirm_focus.as_ref().unwrap();
        assert!(focus.cancel.is_focused(window));

        view.handle_tasks_navigation_key("right", false, window, cx);
    });
    cx.run_until_parked();
    update_tasks(cx, window, &view, |view, window, cx| {
        view.handle_tasks_navigation_key("space", true, window, cx);
        assert!(view.tasks.model.stop_confirmation_open());
        view.handle_tasks_navigation_key("escape", false, window, cx);
        assert!(!view.tasks.model.stop_confirmation_open());
    });
    cx.run_until_parked();
    update_tasks(cx, window, &view, |view, window, cx| {
        assert!(view.surface_focus_handle.is_focused(window));
        view.stop_selected_execution(cx);
        assert!(view.tasks.model.stop_confirmation_open());
        view.handle_tasks_navigation_key("enter", false, window, cx);
        assert!(!view.tasks.model.stop_confirmation_open());
    });
}

#[gpui_kit::test]
fn stop_confirmation_keeps_its_task_id_and_rechecks_stoppability(cx: &mut TestAppContext) {
    let (window, view) = open_tasks_view(cx);
    let directory = tempfile::tempdir().unwrap();
    let plugins = directory.path().join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    let live = Arc::new(
        crate::host::LiveLauncher::open_at_with_manual_runtime(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                plugins,
            ),
        )
        .unwrap(),
    );
    live.enable_synchronous_requests_for_test();
    #[cfg(unix)]
    let (program, arguments) = (
        std::path::PathBuf::from("/bin/sh"),
        vec!["-c".to_owned(), "sleep 5".to_owned()],
    );
    #[cfg(windows)]
    let (program, arguments) = {
        let program = std::env::var_os("COMSPEC")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows\System32\cmd.exe"));
        (
            program,
            vec!["/C".to_owned(), "ping -n 6 127.0.0.1 > nul".to_owned()],
        )
    };
    let start_task = |title: &str| {
        live.enter_runtime_for_test(|| {
            live.web_runtime()
                .application()
                .start_execution_session_for_test(anywhere_platform::process::ProcessRequest {
                    title: title.to_owned(),
                    program: program.clone(),
                    arguments: arguments.clone(),
                    directory: directory.path().to_path_buf(),
                    environment: Default::default(),
                })
        })
        .unwrap()
    };
    let old_id = start_task("Old task");
    let new_id = start_task("New task");

    update_tasks(cx, window, &view, |view, window, cx| {
        view.screen = Screen::Tasks;
        view.kind = ViewKind::Tasks;
        view.presence.presented = true;
        view.live = Some(live.clone());
        view.tasks.model.apply_rows(vec![
            task_row(
                &old_id,
                "Old task",
                anywhere_protocol::ExecutionSessionStatus::Running,
            ),
            task_row(
                &new_id,
                "New task",
                anywhere_protocol::ExecutionSessionStatus::Running,
            ),
        ]);
        view.surface_focus_handle.focus(window, cx);

        // Bind the confirmation to the old task, then let selection move to the new task.
        view.stop_selected_execution(cx);
        view.tasks.model.selected = 1;
        view.handle_tasks_navigation_key("right", false, window, cx);
        view.confirm_stop_execution(cx);
        assert!(!view.tasks.model.stop_confirmation_open());
    });
    cx.run_until_parked();

    let old_status = live
        .enter_runtime_for_test(|| live.web_runtime().application().execution_session(&old_id))
        .unwrap()
        .expect("old task still exists")
        .summary
        .status;
    let new_status = live
        .enter_runtime_for_test(|| live.web_runtime().application().execution_session(&new_id))
        .unwrap()
        .expect("new task still exists")
        .summary
        .status;
    assert!(
        matches!(
            old_status,
            anywhere_protocol::ExecutionSessionStatus::Stopping
                | anywhere_protocol::ExecutionSessionStatus::Stopped
        ),
        "confirmed task should be stopping or already stopped, got {old_status:?}"
    );
    assert_eq!(
        new_status,
        anywhere_protocol::ExecutionSessionStatus::Running
    );

    update_tasks(cx, window, &view, |view, window, cx| {
        // A stale target that is no longer running must not fall back to the new selection.
        view.tasks.model.apply_rows(vec![
            task_row(
                &old_id,
                "Old task",
                anywhere_protocol::ExecutionSessionStatus::Stopped,
            ),
            task_row(
                &new_id,
                "New task",
                anywhere_protocol::ExecutionSessionStatus::Running,
            ),
        ]);
        view.tasks.model.selected = 1;
        // Even if a stale row still says Running when opened, confirmation must re-check.
        view.tasks.model.rows[1].status = anywhere_protocol::ExecutionSessionStatus::Running;
        view.tasks.model.rows[0].status = anywhere_protocol::ExecutionSessionStatus::Running;
        view.tasks.model.selected = 0;
        view.stop_selected_execution(cx);
        view.tasks.model.rows[0].status = anywhere_protocol::ExecutionSessionStatus::Stopped;
        view.tasks.model.selected = 1;
        view.handle_tasks_navigation_key("right", false, window, cx);
        view.confirm_stop_execution(cx);
        assert!(!view.tasks.model.stop_confirmation_open());
        view.notice = None;
        let _ = window;
    });
    cx.run_until_parked();

    let new_status = live
        .enter_runtime_for_test(|| live.web_runtime().application().execution_session(&new_id))
        .unwrap()
        .expect("new task still exists")
        .summary
        .status;
    assert_eq!(
        new_status,
        anywhere_protocol::ExecutionSessionStatus::Running,
        "stale confirmation must not stop the newly selected task"
    );
    assert!(cx.update(|cx| view.read(cx).notice.is_none()));

    let _ = live.enter_runtime_for_test(|| {
        live.web_runtime()
            .application()
            .stop_execution_session(&new_id)
    });
}
