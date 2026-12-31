use super::*;

#[gpui_kit::test]
fn v3_k09_text_pad_core_route_discard_confirm_and_session_cleanup(cx: &mut TestAppContext) {
    // 1. Core catalog registers core.text_pad.open -> HostView::NativeTool { id: "text.pad", ... }.
    let dir = tempfile::tempdir().unwrap();
    let live = LiveLauncher::open_at(
        anywhere_core::application::frontend_runtime::RuntimePaths::new(
            dir.path().join("data"),
            dir.path().join("plugins"),
        ),
    )
    .unwrap();
    let catalog = live
        .shortcut_catalog()
        .blocking_recv()
        .unwrap()
        .expect("shortcut catalog must load");
    let text_pad = catalog
        .iter()
        .find(|action| action.action_id == anywhere_core::features::text_pad::ACTION_ID)
        .expect("core.text_pad.open must be registered");
    assert_eq!(text_pad.title, "Text Pad");

    // 2. GPUI TextPad opens at 1000x690, inserts sample, prompts on Esc when dirty, and wipes on discard/hide.
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_action_destination(
            anywhere_protocol::HostView::NativeTool {
                id: anywhere_core::features::text_pad::PAGE_ID.into(),
                input: String::new(),
            },
            window,
            cx,
        );
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        assert_eq!(view.read(cx).screen, Screen::TextPad);
        assert_eq!(window.viewport_size(), gpui_kit::size(px(1000.), px(690.)));
        assert!(window.try_find("text-pad-footer").is_some());
        assert!(window.try_find("text-pad-tabs").is_none());
        assert!(window.try_find("text-pad-new-tab").is_some());

        window.click("text-pad-sample", cx);
        assert!(view.read(cx).text_pad.model.dirty);
        assert!(!view.read(cx).text_pad.text(cx).is_empty());

        // Esc while dirty opens discard modal instead of leaving immediately.
        window.press("escape", cx);
        assert!(view.read(cx).text_pad.model.confirm_discard);
        assert_eq!(view.read(cx).screen, Screen::TextPad);
    });
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("text-pad-discard-modal").is_some());
        window.click("text-pad-discard-confirm", cx);
        assert_eq!(view.read(cx).screen, Screen::Launcher);
        assert!(!view.read(cx).text_pad.model.dirty);
        assert!(view.read(cx).text_pad.text(cx).is_empty());
    });

    // 3. prepare_hide immediately wipes ephemeral TextPad draft (not retained).
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_text_pad("temporary draft", window, cx);
        assert!(!view.text_pad.text(cx).is_empty());
        view.prepare_hide(cx);
        assert!(!view.text_pad.model.dirty);
    });
    cx.run_until_parked();
    read_view(cx, &view, |view, cx| {
        assert!(view.text_pad.text(cx).is_empty());
        assert!(!view.text_pad.model.dirty);
    });

    // 4. Snippets WebList sizes to 808x558 and renders footer.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_screen(Screen::WebList, window, cx);
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, _cx| {
        assert_eq!(window.viewport_size(), gpui_kit::size(px(808.), px(252.5)));
        assert!(window.try_find("web-list-footer").is_none());
    });
}

#[gpui_kit::test]
fn v3_k09_text_pad_multi_draft_tabs_and_tool_window(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let live = Arc::new(
        LiveLauncher::open_at(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                dir.path().join("data"),
                dir.path().join("plugins"),
            ),
        )
        .unwrap(),
    );
    let session_id = live.reserve_activation().unwrap();
    live.activate_session(session_id, anywhere_protocol::InputMode::Search)
        .blocking_recv()
        .unwrap()
        .unwrap()
        .unwrap();
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.live = Some(Arc::clone(&live));
        view.presence.presented = true;
        view.live_state.session_id = Some(session_id);
        view.live_state.generation = 1;
        view.open_text_pad("Draft one", window, cx);
    });
    sync_test_viewport_to_desired(cx, window, &view);

    render_and_update(cx, window, |window, cx| {
        assert_eq!(view.read(cx).text_pad.model.drafts.len(), 1);
        assert!(window.try_find("text-pad-tabs").is_none());
        assert!(window.try_find("text-pad-open-window").is_some());
        assert!(view.read(cx).can_open_tool_window());

        // Creating a second draft via + reveals the tab strip with an empty draft 2.
        window.click("text-pad-new-tab", cx);
        assert_eq!(view.read(cx).text_pad.model.drafts.len(), 2);
        assert_eq!(view.read(cx).text_pad.active_draft_id(), 2);
        assert!(view.read(cx).text_pad.text(cx).is_empty());
    });
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("text-pad-tabs").is_some());
        assert!(window.try_find("text-pad-tab-1").is_some());
        assert!(window.try_find("text-pad-tab-2").is_some());

        window.click("text-pad-sample", cx);
        assert!(!view.read(cx).text_pad.text(cx).is_empty());

        // Switching back to tab 1 restores Draft one intact.
        window.click("text-pad-tab-1", cx);
        assert_eq!(view.read(cx).text_pad.active_draft_id(), 1);
        assert_eq!(view.read(cx).text_pad.text(cx), "Draft one");

        // Primary+T opens draft 3; closing an empty draft closes immediately without modal.
        window.press(&primary_shortcut("t"), cx);
        assert_eq!(view.read(cx).text_pad.model.drafts.len(), 3);
        assert_eq!(view.read(cx).text_pad.active_draft_id(), 3);
    });
    render_and_update(cx, window, |window, cx| {
        window.click("text-pad-close-tab-3", cx);
        assert!(window.try_find("text-pad-close-tab-modal").is_none());
        assert_eq!(view.read(cx).text_pad.model.drafts.len(), 2);

        // Closing dirty draft 2 asks confirmation first.
        window.click("text-pad-close-tab-2", cx);
        assert_eq!(view.read(cx).text_pad.model.confirm_close_tab, Some(2));
    });
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("text-pad-close-tab-modal").is_some());
        window.click("text-pad-close-tab-confirm", cx);
        assert_eq!(view.read(cx).text_pad.model.drafts.len(), 1);
        assert_eq!(view.read(cx).text_pad.text(cx), "Draft one");
    });

    // Opening TextPad as a standalone ToolWindow preserves the draft in a ToolWindow shell.
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("text-pad-tabs").is_none());
        window.click("text-pad-open-window", cx);
    });
    cx.run_until_parked();
    let child = cx.update(|cx| {
        let parent = view.read(cx);
        assert_eq!(parent.screen, Screen::TextPad);
        let (_, child) = parent
            .tool_window_handles()
            .next()
            .expect("tool window opened");
        child.upgrade().expect("child view live")
    });
    read_view(cx, &child, |child, cx| {
        assert!(matches!(child.kind, ViewKind::ToolWindow));
        assert_eq!(child.screen, Screen::TextPad);
        assert!(!child.can_open_tool_window());
        assert_eq!(child.text_pad.text(cx), "Draft one");
    });
}

#[gpui_kit::test]
fn v3_k09_text_pad_leave_protection_focus_loss_quit_settings_wake_and_tool_window(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let live = Arc::new(
        LiveLauncher::open_at(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                dir.path().join("data"),
                dir.path().join("plugins"),
            ),
        )
        .unwrap(),
    );
    let session_id = live.reserve_activation().unwrap();
    live.activate_session(session_id, anywhere_protocol::InputMode::Search)
        .blocking_recv()
        .unwrap()
        .unwrap()
        .unwrap();
    let (window, view) = open_view(cx);
    let quit_events = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let quit_counter = quit_events.clone();
    cx.update(|cx| {
        cx.subscribe(&view, move |_, event: &LauncherEvent, _| {
            if matches!(event, LauncherEvent::QuitRequested) {
                quit_counter.set(quit_counter.get() + 1);
            }
        })
        .detach();
    });

    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.live = Some(Arc::clone(&live));
        view.presence.presented = true;
        view.live_state.session_id = Some(session_id);
        view.live_state.generation = 1;
        // Whitespace-only draft still allows focus-loss auto-hide.
        view.open_text_pad("   \n ", window, cx);
        assert!(view.dismiss_on_focus_loss());
        // Non-whitespace draft blocks focus-loss auto-hide.
        view.open_text_pad("Unsaved body", window, cx);
        assert!(!view.dismiss_on_focus_loss());
    });
    sync_test_viewport_to_desired(cx, window, &view);

    // 1. Clicking page-back prompts and Cancel keeps text.
    render_and_update(cx, window, |window, cx| {
        window.click("page-back", cx);
        assert!(view.read(cx).text_pad.model.confirm_discard);
    });
    render_and_update(cx, window, |window, cx| {
        window.click("text-pad-discard-cancel", cx);
        assert_eq!(view.read(cx).screen, Screen::TextPad);
        assert_eq!(view.read(cx).text_pad.text(cx), "Unsaved body");
    });

    // 2. request_main_window_close, open_settings, activate_from_entry, request_application_quit all guard.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        assert!(!view.request_main_window_close(window, cx));
        assert!(view.text_pad.model.confirm_discard);
        view.cancel_discard_text_pad(window, cx);

        assert!(!view.activate_from_entry(anywhere_protocol::InputMode::Search, false, window, cx));
        assert!(view.text_pad.model.confirm_discard);
        view.cancel_discard_text_pad(window, cx);

        view.request_application_quit(window, cx);
        assert_eq!(quit_events.get(), 0);
        assert!(view.text_pad.model.confirm_discard);
        view.cancel_discard_text_pad(window, cx);

        assert!(!view.open_settings(window, cx));
        assert!(view.text_pad.model.confirm_discard);
    });
    // Confirming after open_settings clears draft and opens Settings.
    render_and_update(cx, window, |window, cx| {
        window.click("text-pad-discard-confirm", cx);
        assert_eq!(view.read(cx).screen, Screen::Settings);
        assert!(!view.read(cx).text_pad.model.has_unsaved_draft);
    });

    // 3. Reopen, request quit, confirm -> emits QuitRequested.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_text_pad("Quit draft", window, cx);
        view.request_application_quit(window, cx);
        assert_eq!(quit_events.get(), 0);
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        window.click("text-pad-discard-confirm", cx);
    });
    cx.run_until_parked();
    assert_eq!(quit_events.get(), 1);

    // 4. Standalone ToolWindow independently guards window close when dirty.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_text_pad("Window draft", window, cx);
        view.open_tool_window(window, cx);
    });
    cx.run_until_parked();
    let child = cx.update(|cx| {
        view.read(cx)
            .tool_window_handles()
            .next()
            .expect("tool window opened")
            .1
            .upgrade()
            .expect("child alive")
    });
    update_view_in_window(cx, window, &child, |child, cx, window| {
        assert!(!child.request_tool_window_close(window, cx));
        assert!(child.text_pad.model.confirm_discard);
        child.cancel_discard_text_pad(window, cx);
        assert_eq!(child.text_pad.text(cx), "Window draft");
    });
}

#[gpui_kit::test]
fn v3_k09_text_pad_sequential_per_tab_confirm_copy_and_default_cancel(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_text_pad("Alpha draft", window, cx);
        view.create_text_pad_draft(window, cx);
    });
    sync_test_viewport_to_desired(cx, window, &view);

    // Draft 1 has Alpha, active Draft 2 is empty. Esc focuses Draft 1 and defaults Enter to Cancel!
    render_and_update(cx, window, |window, cx| {
        assert_eq!(view.read(cx).text_pad.active_draft_id(), 2);
        window.press("escape", cx);
        assert!(view.read(cx).text_pad.model.confirm_discard);
        assert_eq!(view.read(cx).text_pad.active_draft_id(), 1);
    });
    render_and_update(cx, window, |window, cx| {
        // Default focus is Cancel: pressing Enter cancels without losing Draft 1.
        window.press("enter", cx);
        assert!(!view.read(cx).text_pad.model.confirm_discard);
        assert_eq!(view.read(cx).screen, Screen::TextPad);
        assert_eq!(view.read(cx).text_pad.text(cx), "Alpha draft");
    });

    // Put Beta in Draft 2, then request leave: Copy on Draft 1 must NOT wipe Draft 2!
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.select_text_pad_draft(2, true, window, cx);
        assert!(view.text_pad.set_text("Beta draft", window, cx));
    });
    render_and_update(cx, window, |window, cx| {
        window.press("escape", cx);
        assert!(view.read(cx).text_pad.model.confirm_discard);
        assert_eq!(view.read(cx).text_pad.active_draft_id(), 1);
    });
    render_and_update(cx, window, |window, cx| {
        window.click("text-pad-discard-copy", cx);
        assert_eq!(view.read(cx).screen, Screen::TextPad);
        assert!(view.read(cx).text_pad.model.confirm_discard);
        assert_eq!(view.read(cx).text_pad.active_draft_id(), 2);
        assert_eq!(view.read(cx).text_pad.text(cx), "Beta draft");
        let clip = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        assert_eq!(clip, "Alpha draft");
    });
    render_and_update(cx, window, |window, cx| {
        window.click("text-pad-discard-confirm", cx);
        assert_eq!(view.read(cx).screen, Screen::Launcher);
        assert_eq!(view.read(cx).text_pad.allocated_editor_count(), 0);
    });
}

#[gpui_kit::test]
fn v3_k09_text_pad_pre_commit_byte_cap_preserves_tail_selection_and_undo(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    let sentinel = "__TAIL_SENTINEL__";
    let mut near_limit =
        "a".repeat(super::super::text_pad::MAX_TEXT_PAD_BYTES - sentinel.len() - 4);
    near_limit.push_str(sentinel);

    update_view_in_window(cx, window, &view, |view, cx, window| {
        // Oversized external import must fail closed rather than slicing the tail.
        let oversized = format!("{near_limit}12345");
        view.open_text_pad(&oversized, window, cx);
        assert_eq!(view.text_pad.text(cx), "");

        view.open_text_pad(&near_limit, window, cx);
        assert_eq!(view.text_pad.text(cx), near_limit);
    });
    sync_test_viewport_to_desired(cx, window, &view);

    // Selecting 0 bytes at offset 0 and pasting 5 bytes (+1 over 1 MiB) is rejected before commit.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.text_pad.focus_editor(window, cx);
    });
    render_window(cx, window);

    cx.write_to_clipboard(ClipboardItem::new_string("12345".into()));
    update_window(cx, window, |window, cx| {
        let editor = view.read(cx).text_pad.editor().unwrap().clone();
        assert!(
            editor.read(cx).focus_handle(cx).is_focused(window),
            "editor must be focused before paste"
        );
        window.press(&primary_shortcut("v"), cx);
        window.render_frame(cx);
    });
    cx.run_until_parked();
    read_view(cx, &view, |view, cx| {
        assert_eq!(view.text_pad.text(cx), near_limit);
        assert!(view.text_pad.text(cx).ends_with(sentinel));
    });

    // Consecutive multi-byte CJK/emoji over-limit paste rejects cleanly.
    cx.write_to_clipboard(ClipboardItem::new_string("中🦀12".into()));
    update_window(cx, window, |window, cx| {
        window.press(&primary_shortcut("v"), cx);
        window.render_frame(cx);
    });
    cx.run_until_parked();
    read_view(cx, &view, |view, cx| {
        assert_eq!(view.text_pad.text(cx), near_limit);
    });

    // Exact-limit 4-byte emoji paste succeeds (hits exact MAX_TEXT_PAD_BYTES) while preserving tail.
    cx.write_to_clipboard(ClipboardItem::new_string("🦀".into()));
    update_window(cx, window, |window, cx| {
        window.press(&primary_shortcut("v"), cx);
        window.render_frame(cx);
    });
    cx.run_until_parked();
    read_view(cx, &view, |view, cx| {
        assert_eq!(
            view.text_pad.model.bytes,
            super::super::text_pad::MAX_TEXT_PAD_BYTES
        );
        assert!(view.text_pad.text(cx).ends_with(sentinel));
    });

    // Any further 1-byte insertion at exact 1 MiB cap is rejected cleanly (and undo restores prior).
    cx.write_to_clipboard(ClipboardItem::new_string("x".into()));
    update_window(cx, window, |window, cx| {
        window.press(&primary_shortcut("v"), cx);
        window.render_frame(cx);
    });
    cx.run_until_parked();
    read_view(cx, &view, |view, cx| {
        assert_eq!(
            view.text_pad.model.bytes,
            super::super::text_pad::MAX_TEXT_PAD_BYTES
        );
        assert!(view.text_pad.text(cx).ends_with(sentinel));
    });

    update_window(cx, window, |window, cx| {
        window.press(&primary_shortcut("z"), cx);
        window.render_frame(cx);
    });
    cx.run_until_parked();
    read_view(cx, &view, |view, cx| {
        assert_eq!(view.text_pad.text(cx), near_limit);
    });

    // Clear and Sample remain undoable via Cmd/Ctrl+Z.
    let expected_before_clear = view.update(cx, |view, cx| view.text_pad.text(cx));
    render_and_update(cx, window, |window, cx| {
        window.click("text-pad-clear", cx);
        assert_eq!(view.read(cx).text_pad.text(cx), "");
        let editor = view.read(cx).text_pad.editor().unwrap().clone();
        editor.update(cx, |state, cx| state.focus(window, cx));
        window.render_frame(cx);
        window.press(&primary_shortcut("z"), cx);
        assert_eq!(view.read(cx).text_pad.text(cx), expected_before_clear);
    });
}

#[gpui_kit::test]
fn v3_k09_text_pad_lazy_alloc_keyboard_tabs_and_copy_shortcut(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    // Idle launcher allocates zero TextPad editors upfront.
    read_view(cx, &view, |view, _cx| {
        assert_eq!(view.text_pad.allocated_editor_count(), 0);
    });

    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_text_pad("Draft 1 body", window, cx);
        assert_eq!(view.text_pad.allocated_editor_count(), 1);
    });
    sync_test_viewport_to_desired(cx, window, &view);

    // Create 11 more tabs (12 total), switch with F6 + Left/Right, copy with Cmd/Ctrl+E.
    render_and_update(cx, window, |window, cx| {
        for _ in 0..11 {
            window.press(&primary_shortcut("t"), cx);
        }
        assert_eq!(view.read(cx).text_pad.model.drafts.len(), 12);
        assert_eq!(view.read(cx).text_pad.active_draft_id(), 12);

        window.press("f6", cx);
        assert!(view.read(cx).text_pad.has_tabs_focus(window));
        window.press("right", cx);
        assert_eq!(view.read(cx).text_pad.active_draft_id(), 1);

        window.press(&primary_shortcut("e"), cx);
        let clip = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        assert_eq!(clip, "Draft 1 body");

        // Primary+E is suppressed while discard modal is active.
        cx.write_to_clipboard(ClipboardItem::new_string("kept".into()));
        window.press("escape", cx);
        assert!(view.read(cx).text_pad.model.confirm_discard);
        window.press(&primary_shortcut("e"), cx);
        let clip_after = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        assert_eq!(clip_after, "kept");
    });
}
