//! Clipboard operation and query result ordering.
use super::*;

#[gpui_kit::test]
fn initial_clipboard_reads_cannot_replace_a_newer_search(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    for screen in [Screen::Clipboard, Screen::ClipboardShelf] {
        let (initial_sender, initial_receiver) = tokio::sync::oneshot::channel();
        let (search_sender, search_receiver) = tokio::sync::oneshot::channel();
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                view.screen = screen;
                view.clipboard.model.query.clear();
                let before = view.clipboard.model.query_generation;
                view.begin_clipboard_read(initial_receiver, cx);
                assert_eq!(view.clipboard.model.query_generation, before + 1);
                assert!(view.clipboard.model.loading);

                view.clipboard.model.query = "needle".to_owned();
                view.begin_clipboard_read(search_receiver, cx);
                assert_eq!(view.clipboard.model.query_generation, before + 2);
            });
        });
        search_sender.send(Ok(clipboard_snapshot(&[2]))).unwrap();
        cx.run_until_parked();
        initial_sender.send(Ok(clipboard_snapshot(&[1]))).unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let view = view.read(cx);
            assert_eq!(view.clipboard.model.query, "needle");
            assert_eq!(view.clipboard.model.items()[0].id, 2);
            assert!(!view.clipboard.model.loading);
        });
    }
}

#[gpui_kit::test]
fn clipboard_results_cannot_change_a_page_after_leaving_or_hiding(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    for hide in [false, true] {
        let (query_sender, query_receiver) = tokio::sync::oneshot::channel();
        let (operation_sender, operation_receiver) = tokio::sync::oneshot::channel();
        cx.update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.screen = Screen::Clipboard;
                view.clipboard.model.query_generation = 1;
                view.clipboard.model.operation_generation = 1;
                view.poll_clipboard_search(query_receiver, 1, cx);
                view.poll_clipboard_operation(
                    operation_receiver,
                    1,
                    None,
                    false,
                    ClipboardOperationFailure::Copy,
                    cx,
                );
                if hide {
                    view.prepare_hide(cx);
                } else {
                    view.go_back(window, cx);
                }
                view.notice = Some("current page".to_owned());
            });
        })
        .unwrap();
        query_sender
            .send(Err("late search failure".to_owned()))
            .unwrap();
        operation_sender
            .send(Err("late copy failure".to_owned()))
            .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(view.read(cx).notice.as_deref(), Some("current page"));
        });
    }
}

#[gpui_kit::test]
fn clipboard_preview_requests_follow_the_selected_item(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (sender, receiver) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::ClipboardShelf;
            view.clipboard.model.apply(clipboard_snapshot(&[1, 2]));
            view.clipboard.model.browsing = true;
            view.clipboard.model.selected = 0;
            view.poll_preview(receiver, cx);
            view.select_clipboard(1, cx);
            view.notice = Some("selected item 2".to_owned());
        });
    });
    sender
        .send(Err("preview of item 1 failed".to_owned()))
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        assert_eq!(view.read(cx).notice.as_deref(), Some("selected item 2"));
    });
}

#[gpui_kit::test]
fn stale_clipboard_operations_preserve_the_newer_loading_state(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    for event in [Ok(clipboard_snapshot(&[99])), Err("old failure".to_owned())] {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                view.screen = Screen::ClipboardShelf;
                view.clipboard.model.operation_generation = 1;
                view.poll_clipboard_operation(
                    receiver,
                    1,
                    None,
                    false,
                    ClipboardOperationFailure::Delete,
                    cx,
                );
                // A second operation starts before the first one finishes.
                view.clipboard.model.operation_generation = 2;
                view.clipboard.model.loading = true;
                view.notice = Some("new operation".to_owned());
            });
        });
        sender.send(event).unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let view = view.read(cx);
            assert!(view.clipboard.model.loading);
            assert_eq!(view.notice.as_deref(), Some("new operation"));
        });
    }
}

#[gpui_kit::test]
fn clipboard_command_cannot_replace_new_query_results(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (operation_tx, operation_rx) = tokio::sync::oneshot::channel();
    let (query_tx, query_rx) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::ClipboardShelf;
            view.clipboard.model.operation_generation = 1;
            view.poll_clipboard_operation(
                operation_rx,
                1,
                None,
                false,
                ClipboardOperationFailure::Delete,
                cx,
            );
            view.clipboard.model.query_generation += 1;
            view.clipboard.model.query = "current".to_owned();
            view.poll_clipboard_search(query_rx, view.clipboard.model.query_generation, cx);
        });
    });
    query_tx.send(Ok(clipboard_snapshot(&[2]))).unwrap();
    cx.run_until_parked();
    operation_tx.send(Ok(clipboard_snapshot(&[1]))).unwrap();
    cx.run_until_parked();

    cx.update(|cx| {
        let view = view.read(cx);
        assert_eq!(view.clipboard.model.items()[0].id, 2);
        assert_eq!(view.clipboard.model.query, "current");
    });
}

#[gpui_kit::test]
fn a_read_started_before_clipboard_delete_cannot_resurrect_the_row(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (operation_tx, operation_rx) = tokio::sync::oneshot::channel();
    let (query_tx, query_rx) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Clipboard;
            view.clipboard.model.query_generation = 1;
            view.clipboard.model.operation_generation = 1;
            view.poll_clipboard_search(query_rx, 1, cx);
            view.poll_clipboard_operation(
                operation_rx,
                1,
                None,
                false,
                ClipboardOperationFailure::Delete,
                cx,
            );
        });
    });
    operation_tx.send(Ok(clipboard_snapshot(&[]))).unwrap();
    cx.run_until_parked();
    query_tx.send(Ok(clipboard_snapshot(&[1]))).unwrap();
    cx.run_until_parked();

    cx.update(|cx| assert!(view.read(cx).clipboard.model.items().is_empty()));
}

#[gpui_kit::test]
fn hiding_the_shelf_invalidates_pending_clipboard_operations(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.clipboard.model.operation_generation = 7;
            view.prepare_hide(cx);
            assert_eq!(view.clipboard.model.operation_generation, 8);
        });
    });
}

#[gpui_kit::test]
fn closed_clipboard_status_channel_clears_loading_and_reports_an_error(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (sender, receiver) = tokio::sync::oneshot::channel();
    drop(sender);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Settings;
            view.clipboard.model.query_generation = 7;
            view.clipboard.model.loading = true;
            view.poll_clipboard_search(receiver, 7, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert!(!view.clipboard.model.loading);
        assert_eq!(view.notice_kind, components::NoticeKind::Error);
        assert_eq!(
            view.notice.as_deref(),
            Some(l10n::clipboard_settings_failed(Locale::En).as_str())
        );
    });
}

#[gpui_kit::test]
fn a_dropped_clipboard_read_cannot_end_a_newer_read(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    let (old_sender, old_receiver) = tokio::sync::oneshot::channel();
    let (new_sender, new_receiver) = tokio::sync::oneshot::channel();
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Clipboard;
            view.begin_clipboard_read(old_receiver, cx);
            view.begin_clipboard_read(new_receiver, cx);
        });
    });

    drop(old_sender);
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert!(view.clipboard.model.loading);
        assert!(view.notice.is_none());
    });

    new_sender.send(Ok(clipboard_snapshot(&[2]))).unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        let view = view.read(cx);
        assert!(!view.clipboard.model.loading);
        assert_eq!(view.clipboard.model.items()[0].id, 2);
        assert!(view.notice.is_none());
    });
}
