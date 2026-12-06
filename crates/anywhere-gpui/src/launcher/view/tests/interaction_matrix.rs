//! Exercise GPUI input dispatch across asynchronous updates and layout changes.
use super::*;

#[derive(Clone, Copy, Debug)]
enum CandidateChange {
    Current,
    DifferentItem,
    DisabledItem,
    NewRevision,
    DifferentPage,
    NewSession,
    NewRequest,
    ObjectActions,
}

#[gpui_kit::test]
fn candidate_pointer_events_obey_the_rendered_target(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    for click_count in [1, 2] {
        for change in [
            CandidateChange::Current,
            CandidateChange::DifferentItem,
            CandidateChange::DisabledItem,
            CandidateChange::NewRevision,
            CandidateChange::DifferentPage,
            CandidateChange::NewSession,
            CandidateChange::NewRequest,
            CandidateChange::ObjectActions,
        ] {
            cx.update_window(window, |_, window, cx| {
                view.update(cx, |view, cx| {
                    view.screen = Screen::Launcher;
                    view.model.object_actions_active = false;
                    view.model.revision = 4;
                    view.live_state.session_id = Some(1);
                    view.live_state.generation = 3;
                    view.model.set_query("report".into());
                    view.model.rows = vec![
                        file_row("report", "report.txt"),
                        file_row("other", "other.txt"),
                    ]
                    .into();
                    view.model.select_row(1);
                    view.notice = Some("current page notice".into());
                    cx.notify();
                });
                window.render_frame(cx);
                let position = window.find("candidate-0-title").bounds().center();

                view.update(cx, |view, _| match change {
                    CandidateChange::Current => {}
                    CandidateChange::DifferentItem | CandidateChange::DisabledItem => {
                        let mut first = match change {
                            CandidateChange::DifferentItem => file_row("replacement", "new.txt"),
                            _ => file_row("report", "report.txt"),
                        };
                        first.enabled = !matches!(change, CandidateChange::DisabledItem);
                        view.model.rows = vec![first, file_row("other", "other.txt")].into();
                    }
                    CandidateChange::NewRevision => view.model.revision += 1,
                    CandidateChange::DifferentPage => view.screen = Screen::Settings,
                    CandidateChange::NewSession => view.live_state.session_id = Some(2),
                    CandidateChange::NewRequest => view.live_state.generation += 1,
                    CandidateChange::ObjectActions => view.model.object_actions_active = true,
                });

                dispatch_pointer_click(window, cx, position, MouseButton::Left, click_count);
                let view = view.read(cx);
                let current = matches!(change, CandidateChange::Current);
                assert_eq!(
                    view.model.selection_id(),
                    Some(if current { "report" } else { "other" }),
                    "{change:?}, click count {click_count}"
                );
                assert_eq!(
                    view.notice.as_deref() == Some("current page notice"),
                    !current,
                    "{change:?}, click count {click_count}"
                );
            })
            .unwrap();
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum PrefillDelivery {
    Selected,
    FreshClipboard,
    ExpiredClipboard,
    Editing,
    Composing,
    Settings,
    Hidden,
    NextActivation,
    NoOffer,
    Error,
    Disconnect,
}

#[gpui_kit::test]
fn delayed_prefill_respects_the_user_and_capture_lifetime(cx: &mut TestAppContext) {
    for delivery in [
        PrefillDelivery::Selected,
        PrefillDelivery::FreshClipboard,
        PrefillDelivery::ExpiredClipboard,
        PrefillDelivery::Editing,
        PrefillDelivery::Composing,
        PrefillDelivery::Settings,
        PrefillDelivery::Hidden,
        PrefillDelivery::NextActivation,
        PrefillDelivery::NoOffer,
        PrefillDelivery::Error,
        PrefillDelivery::Disconnect,
    ] {
        let (window, view) = open_view(cx);
        let (sender, receiver) = tokio::sync::oneshot::channel();
        cx.update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.presence.presented = true;
                view.input_mode = InputMode::Environment;
                view.model.set_query(String::new());
                view.focus_launcher_input(window, cx);
                view.begin_activation_prefill(true, cx);
                view.activation_prefill.pending = true;
                view.poll_activation_prefill(receiver, view.activation_prefill.epoch, cx);
            });
            window.render_frame(cx);
            match delivery {
                PrefillDelivery::Editing => window.press("x", cx),
                PrefillDelivery::Composing => {
                    let bounds = window.find("launcher-search-input-slot").bounds();
                    let input = view.read(cx).search_input().clone();
                    let handler = gpui_kit::ElementInputHandler::new(bounds, input);
                    let mut ime = gpui_kit::test::TestInput::new(handler, window);
                    ime.compose_text(None, "zhong", Some(5..5), cx);
                    assert!(ime.marked_text_range(cx).is_some());
                }
                PrefillDelivery::Settings => {
                    view.update(cx, |view, cx| assert!(view.open_settings(window, cx)));
                }
                PrefillDelivery::Hidden => view.update(cx, |view, cx| view.prepare_hide(cx)),
                PrefillDelivery::NextActivation => view.update(cx, |view, cx| {
                    view.begin_activation_prefill(true, cx);
                    view.activation_prefill.pending = true;
                }),
                _ => {}
            }
        })
        .unwrap();
        cx.run_until_parked();

        let text = "https://example.org/from-capture";
        let offer = crate::host::ActivationInput {
            source: match delivery {
                PrefillDelivery::FreshClipboard | PrefillDelivery::ExpiredClipboard => {
                    anywhere_protocol::ContextSource::Clipboard
                }
                _ => anywhere_protocol::ContextSource::SelectedText,
            },
            text: text.to_owned(),
            valid_until_ms: match delivery {
                PrefillDelivery::FreshClipboard => Some(i64::MAX),
                PrefillDelivery::ExpiredClipboard => Some(0),
                _ => None,
            },
        };
        match delivery {
            PrefillDelivery::NoOffer => assert!(sender.send(Ok(None)).is_ok()),
            PrefillDelivery::Error => assert!(sender.send(Err("capture failed".into())).is_ok()),
            PrefillDelivery::Disconnect => drop(sender),
            _ => assert!(sender.send(Ok(Some(offer))).is_ok()),
        }
        cx.run_until_parked();

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let view = view.read(cx);
            if matches!(
                delivery,
                PrefillDelivery::Selected | PrefillDelivery::FreshClipboard
            ) {
                assert_eq!(view.input_mode, InputMode::Content, "{delivery:?}");
                assert_eq!(
                    view.content_input().read(cx).value().as_ref(),
                    text,
                    "{delivery:?}"
                );
                assert!(
                    view.content_input()
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window),
                    "{delivery:?}"
                );
                assert!(!view.activation_prefill.enabled, "{delivery:?}");
            } else {
                assert_ne!(view.input_mode, InputMode::Content, "{delivery:?}");
                assert_eq!(
                    view.search_input().read(cx).value().as_ref(),
                    match delivery {
                        PrefillDelivery::Editing => "x",
                        PrefillDelivery::Composing => "zhong",
                        _ => "",
                    },
                    "{delivery:?}"
                );
                assert_eq!(
                    view.screen,
                    if matches!(delivery, PrefillDelivery::Settings) {
                        Screen::Settings
                    } else {
                        Screen::Launcher
                    },
                    "{delivery:?}"
                );
            }
            assert_eq!(
                view.activation_prefill.pending,
                matches!(delivery, PrefillDelivery::NextActivation),
                "{delivery:?}"
            );
            if matches!(delivery, PrefillDelivery::Composing) {
                assert!(!view.activation_prefill.enabled);
                let bounds = window.find("launcher-search-input-slot").bounds();
                let input = view.search_input().clone();
                let handler = gpui_kit::ElementInputHandler::new(bounds, input);
                let mut ime = gpui_kit::test::TestInput::new(handler, window);
                assert_eq!(ime.marked_text_range(cx), Some(0..5));
            }
        })
        .unwrap();
        cx.update_window(window, |_, window, _| window.remove_window())
            .unwrap();
    }
}

#[gpui_kit::test]
fn dirty_settings_actions_stay_reachable_across_layouts_and_languages(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    for locale in [Locale::En, Locale::Zh] {
        for scale in UiTextScale::ALL {
            for width in [480., 840.] {
                cx.update_window(window, |_, window, cx| {
                    view.update(cx, |view, cx| {
                        view.locale = locale;
                        view.preferences.ui_text_scale = scale;
                        assert!(view.open_settings(window, cx));
                        view.settings_editor.draft.launch_at_login =
                            !view.preferences.launch_at_login;
                    });
                })
                .unwrap();
                let viewport = gpui_kit::size(px(width), px(500.));
                sync_test_viewport(cx, window, viewport);
                cx.update_window(window, |_, window, cx| {
                    assert_eq!(
                        window.try_find("settings-category-picker").is_some(),
                        width == 480.
                    );
                    window.press("escape", cx);
                })
                .unwrap();
                cx.run_until_parked();
                sync_test_viewport(cx, window, viewport);

                cx.update_window(window, |_, window, cx| {
                    assert!(
                        window.try_find("settings-close-prompt").is_some(),
                        "{locale:?} {scale:?} {width}"
                    );
                    let panel = window.find("settings-close-prompt").bounds();
                    let actions = [
                        ("keep-editing", l10n::keep_editing(locale)),
                        ("discard-settings", l10n::close_without_saving(locale)),
                        ("save-settings-confirm", l10n::save_changes(locale)),
                    ];
                    let mut action_bounds = Vec::new();
                    for (action, label) in actions {
                        let element = window.find(action);
                        assert_eq!(element.label(), Some(label.as_ref()), "{action}");
                        let bounds = element.bounds();
                        for other in &action_bounds {
                            assert!(
                                !bounds.intersects(other),
                                "{locale:?} {scale:?} {width}: {action} overlaps another action"
                            );
                        }
                        action_bounds.push(bounds);
                        assert!(
                            bounds.left() >= panel.left()
                                && bounds.right() <= panel.right()
                                && bounds.top() >= panel.top()
                                && bounds.bottom() <= panel.bottom(),
                            "{locale:?} {scale:?} {width}: {action} {bounds:?} outside {panel:?}"
                        );
                        assert!(
                            bounds.left() >= px(0.)
                                && bounds.right() <= viewport.width
                                && bounds.top() >= px(0.)
                                && bounds.bottom() <= viewport.height,
                            "{locale:?} {scale:?} {width}: {action} leaves viewport"
                        );
                    }
                    window.click("keep-editing", cx);
                    assert!(view.update(cx, |view, cx| view.settings_dirty(cx)));
                    assert_eq!(view.read(cx).screen, Screen::Settings);
                })
                .unwrap();
                cx.run_until_parked();
                cx.update_window(window, |_, window, cx| {
                    window.render_frame(cx);
                    window.press("escape", cx);
                    window.render_frame(cx);
                    window.click("discard-settings", cx);
                })
                .unwrap();
                cx.run_until_parked();
                cx.update_window(window, |_, window, cx| {
                    window.render_frame(cx);
                    view.update(cx, |view, cx| {
                        assert_eq!(view.screen, Screen::Launcher);
                        assert!(view.active_editor_focused(window, cx));
                    });
                })
                .unwrap();
            }
        }
    }
}
