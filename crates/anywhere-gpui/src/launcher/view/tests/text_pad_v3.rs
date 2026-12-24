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
        assert_eq!(window.viewport_size(), gpui_kit::size(px(808.), px(558.)));
        assert!(window.try_find("web-list-footer").is_some());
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
