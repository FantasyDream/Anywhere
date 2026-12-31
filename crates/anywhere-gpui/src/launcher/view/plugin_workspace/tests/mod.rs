use super::*;
use crate::host::{
    PluginWorkspace, PluginWorkspaceAction, PluginWorkspaceActionKind, PluginWorkspaceDiagnostic,
    PluginWorkspaceDiagnosticTarget, PluginWorkspaceMode, PluginWorkspacePage,
    PluginWorkspaceSelection, PluginWorkspaceSelectionDirection, PluginWorkspaceSpan,
    PluginWorkspaceTokenKind, PluginWorkspaceVersion,
};
use crate::test_support::open_window;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, TestAppContext, WindowOptions};
use std::collections::BTreeMap;
#[cfg(target_os = "macos")]
use std::time::Duration;

fn snapshot(input: &str) -> PluginWorkspace {
    let modes = vec![
        PluginWorkspaceMode {
            id: "upper".into(),
            title: "UPPER".into(),
            localized_titles: BTreeMap::from([("zh".into(), "大写".into())]),
            prefix: String::new(),
        },
        PluginWorkspaceMode {
            id: "lower".into(),
            title: "lower".into(),
            localized_titles: BTreeMap::from([("zh".into(), "小写".into())]),
            prefix: "$".into(),
        },
    ];
    let actions = vec![
        PluginWorkspaceAction {
            id: "copy-upper".into(),
            title: "Copy uppercase".into(),
            localized_titles: BTreeMap::new(),
            icon: Some("copy".into()),
            shortcut: None,
            kind: PluginWorkspaceActionKind::Plugin,
        },
        PluginWorkspaceAction {
            id: "copy-result".into(),
            title: "Copy result".into(),
            localized_titles: BTreeMap::new(),
            icon: Some("copy".into()),
            shortcut: Some("Mod+Shift+C".into()),
            kind: PluginWorkspaceActionKind::CopyResult,
        },
    ];
    PluginWorkspace {
        invocation_id: "inv-1".into(),
        session_id: 11,
        title: "Text Transform".into(),
        localized_titles: BTreeMap::from([("zh".into(), "文本转换".into())]),
        page: PluginWorkspacePage {
            modes,
            actions,
            debounce_ms: 300,
        },
        generation: 1,
        content_version: 3,
        input: input.into(),
        output: Some("RESULT".into()),
        mode: "upper".into(),
        formula: "first".into(),
        formulas: BTreeMap::from([
            ("upper".into(), "first".into()),
            ("lower".into(), "second".into()),
        ]),
        indentation: 2,
        selection: PluginWorkspaceSelection {
            start: 0,
            end: 0,
            direction: PluginWorkspaceSelectionDirection::None,
        },
        spans: vec![PluginWorkspaceSpan {
            start: 0,
            end: 1,
            kind: PluginWorkspaceTokenKind::Key,
        }],
        output_spans: Vec::new(),
        count: Some(1),
        diagnostics: vec![PluginWorkspaceDiagnostic {
            target: PluginWorkspaceDiagnosticTarget::Input,
            code: "sample".into(),
            message: "sample diagnostic".into(),
            line: Some(1),
            column: Some(1),
        }],
        blocks: Vec::new(),
        busy_action_id: None,
        composing: false,
        edited: false,
        cleared: false,
        can_copy_result: true,
        can_open_standalone: true,
    }
}

fn model_with_input(input: &str) -> PluginWorkspaceModel {
    let mut model = PluginWorkspaceModel::default();
    model.begin(snapshot(input));
    model
}

fn selection(start: u32, end: u32) -> anywhere_protocol::native_bridge::NativeSelection {
    use anywhere_protocol::native_bridge::{NativeSelection, NativeSelectionDirection};
    NativeSelection {
        start,
        end,
        direction: if start == end {
            NativeSelectionDirection::None
        } else {
            NativeSelectionDirection::Forward
        },
    }
}

fn modifiers() -> KeyModifiers {
    KeyModifiers::default()
}

fn primary() -> KeyModifiers {
    KeyModifiers {
        command: cfg!(target_os = "macos"),
        control: !cfg!(target_os = "macos"),
        modified: true,
        ..Default::default()
    }
}

#[test]
fn copy_result_requires_nonempty_output_and_host_permission() {
    for (output, allowed, expected) in [
        (None, true, false),
        (Some(""), true, false),
        (Some("result"), false, false),
        (Some(" "), true, true),
        (Some("result"), true, true),
    ] {
        let mut workspace = snapshot("source");
        workspace.output = output.map(String::from);
        workspace.can_copy_result = allowed;
        let mut model = PluginWorkspaceModel::default();
        model.begin(workspace);
        assert_eq!(model.copy_result_action().is_some(), expected);
    }
}

#[test]
fn source_edit_immediately_invalidates_result_and_copy_qualification() {
    let mut model = model_with_input("hello");
    let version = model.workspace().unwrap().content_version;
    model.note_local_edit("hello!".into(), selection(6, 6));
    let workspace = model.workspace().unwrap();
    assert_eq!(workspace.input, "hello!");
    assert_eq!(workspace.content_version, version);
    assert!(workspace.output.is_none());
    assert!(workspace.spans.is_empty());
    assert!(workspace.output_spans.is_empty());
    assert!(workspace.count.is_none());
    assert!(workspace.diagnostics.is_empty());
    assert!(!workspace.can_copy_result);
    assert!(model.copy_result_action().is_none());
}

#[test]
fn highlight_spans_decorate_the_formatted_input_and_clear_while_composing() {
    let mut model = PluginWorkspaceModel::default();
    let mut snapshot = snapshot("中x");
    snapshot.output = Some("ascii".into());
    snapshot.spans = vec![PluginWorkspaceSpan {
        start: 0,
        end: 1,
        kind: PluginWorkspaceTokenKind::Key,
    }];
    model.begin(snapshot);
    assert_eq!(
        model.decorations(),
        vec![adapter::Decoration {
            range: 0..3,
            kind: anywhere_protocol::native_bridge::NativeTokenKind::Key,
        }]
    );
    model.composing = true;
    assert!(model.decorations().is_empty());
}

#[test]
fn output_highlight_spans_decorate_output_and_clear_on_edit_or_composing() {
    let mut model = PluginWorkspaceModel::default();
    let mut snapshot = snapshot("hello");
    snapshot.output = Some("{\"a\":true}".into());
    snapshot.output_spans = vec![
        PluginWorkspaceSpan {
            start: 1,
            end: 4,
            kind: PluginWorkspaceTokenKind::Key,
        },
        PluginWorkspaceSpan {
            start: 5,
            end: 9,
            kind: PluginWorkspaceTokenKind::Boolean,
        },
    ];
    model.begin(snapshot);
    assert_eq!(
        model.output_decorations(),
        vec![
            adapter::Decoration {
                range: 1..4,
                kind: anywhere_protocol::native_bridge::NativeTokenKind::Key,
            },
            adapter::Decoration {
                range: 5..9,
                kind: anywhere_protocol::native_bridge::NativeTokenKind::Boolean,
            },
        ]
    );
    model.composing = true;
    assert!(model.output_decorations().is_empty());
    model.composing = false;
    model.note_local_edit("hello!".into(), selection(6, 6));
    assert!(model.workspace().unwrap().output_spans.is_empty());
    assert!(model.output_decorations().is_empty());
}

#[test]
fn mode_switching_keeps_each_modes_formula() {
    let mut model = model_with_input("");
    model.note_formula_change("changed-upper".into());
    model.note_mode_change("lower".into());
    assert_eq!(model.workspace().unwrap().formula, "second");
    model.note_formula_change("changed-lower".into());
    model.note_mode_change("upper".into());
    assert_eq!(model.workspace().unwrap().formula, "changed-upper");
    assert_eq!(
        model
            .workspace()
            .unwrap()
            .formulas
            .get("lower")
            .map(String::as_str),
        Some("changed-lower")
    );
}

#[test]
fn formula_and_mode_changes_share_one_ordered_config_queue() {
    let mut model = model_with_input("");
    model.note_formula_change("upper-draft".into());
    model.note_formula_change("upper-final".into());
    model.note_mode_change("lower".into());
    model.note_indentation_change(4);
    assert_eq!(
        model.take_queued_config(),
        Some(model::PluginWorkspaceConfigOperation::Formula(
            "upper-final".into()
        ))
    );
    assert!(model.take_queued_config().is_none());
    model.finish_config();
    assert_eq!(
        model.take_queued_config(),
        Some(model::PluginWorkspaceConfigOperation::Mode("lower".into()))
    );
    model.finish_config();
    assert_eq!(
        model.take_queued_config(),
        Some(model::PluginWorkspaceConfigOperation::Indentation(4))
    );
    model.finish_config();
    assert!(model.take_queued_config().is_none());
    assert!(model.queued_config_is_empty());
}

#[test]
fn resume_reconciles_mode_formula_and_indentation_without_overwriting_local() {
    let remote = snapshot("draft");
    let mut local = remote.clone();
    local.mode = "lower".into();
    local.formula = "changed-lower".into();
    local
        .formulas
        .insert("upper".into(), "changed-upper".into());
    local
        .formulas
        .insert("lower".into(), "changed-lower".into());
    local.indentation = 4;
    assert_eq!(
        model::resume_config_operations(&remote, &local),
        vec![
            model::PluginWorkspaceConfigOperation::Formula("changed-upper".into()),
            model::PluginWorkspaceConfigOperation::Mode("lower".into()),
            model::PluginWorkspaceConfigOperation::Formula("changed-lower".into()),
            model::PluginWorkspaceConfigOperation::Indentation(4),
        ]
    );
    let mut same_mode = remote.clone();
    same_mode.formula = "changed-upper".into();
    assert_eq!(
        model::resume_config_operations(&remote, &same_mode),
        vec![model::PluginWorkspaceConfigOperation::Formula(
            "changed-upper".into()
        )]
    );
}

#[test]
fn paste_replacement_is_rejected_after_a_newer_edit() {
    let mut model = model_with_input("");
    model.note_local_edit("ab".into(), selection(2, 2));
    model.record_capture("ab".into(), 0..2, "decoded".into());
    let paste = model
        .take_matching_paste("decoded")
        .expect("system paste should match the captured payload");
    assert!(paste.whole_document);
    model.queue_source(model::PluginWorkspaceSourceOperation::Paste(paste));
    let (_, token) = model.take_queued_source().unwrap();
    assert!(model.source_token_is_current(token));
    model.note_local_edit("decoded-later".into(), selection(14, 14));
    assert!(!model.source_token_is_current(token));
}

#[test]
fn paste_capture_keeps_current_post_paste_selection_for_shorter_longer_and_partial_edits() {
    use anywhere_protocol::native_bridge::{NativeSelection, NativeSelectionDirection};

    let mut model = PluginWorkspaceModel::default();
    let original = "{\"users\":[{\"name\":\"Ada\"},{\"name\":\"林\"}]}";
    let shorter = "{\"x\":1}";
    model.begin(snapshot(original));
    model.record_capture(original.into(), 0..original.len(), shorter.into());
    let paste = model
        .take_matching_paste(shorter)
        .expect("whole-document capture should match the replacement");
    assert!(paste.whole_document);
    assert_eq!(paste.payload, shorter);
    assert_eq!(paste.byte_range, 0..original.len());

    let short_end = shorter.encode_utf16().count() as u32;
    let short_caret = model::selection_from_text(shorter, shorter.len()..shorter.len(), false);
    assert_eq!(short_caret, selection(short_end, short_end));
    model.note_local_edit(shorter.into(), short_caret);
    assert_eq!(model.native_selection(), short_caret);
    assert_eq!(
        adapter::selection_to_bytes(shorter, &model.native_selection()),
        Some((shorter.len()..shorter.len(), false))
    );

    let longer = "{\"name\":\"林😀\"}";
    model.record_capture(shorter.into(), 0..shorter.len(), longer.into());
    let paste = model
        .take_matching_paste(longer)
        .expect("whole-document capture should match a longer replacement");
    assert!(paste.whole_document);
    let long_end = longer.encode_utf16().count() as u32;
    let long_caret = model::selection_from_text(longer, longer.len()..longer.len(), false);
    assert_eq!(long_caret, selection(long_end, long_end));
    model.note_local_edit(longer.into(), long_caret);
    assert_eq!(model.native_selection(), long_caret);
    assert_eq!(
        adapter::selection_to_bytes(longer, &model.native_selection()),
        Some((longer.len()..longer.len(), false))
    );

    let partial_source = "{\"a\":1}";
    let partial_result = "{\"a\":true}";
    let replacement_start = partial_source.find('1').unwrap();
    let replacement_range = replacement_start..replacement_start + 1;
    model.record_capture(
        partial_source.into(),
        replacement_range.clone(),
        "true".into(),
    );
    let paste = model
        .take_matching_paste(partial_result)
        .expect("partial capture should match the replacement");
    assert!(!paste.whole_document);
    assert_eq!(paste.byte_range, replacement_range);
    let partial_selection = model::selection_from_text(partial_result, 5..9, true);
    assert_eq!(
        partial_selection,
        NativeSelection {
            start: 5,
            end: 9,
            direction: NativeSelectionDirection::Backward,
        }
    );
    model.note_local_edit(partial_result.into(), partial_selection);
    assert_eq!(model.native_selection(), partial_selection);
    assert_eq!(
        adapter::selection_to_bytes(partial_result, &model.native_selection()),
        Some((5..9, true))
    );

    let unicode = "a中😀b";
    let unicode_selection = model::selection_from_text(unicode, 1..8, true);
    assert_eq!(
        unicode_selection,
        NativeSelection {
            start: 1,
            end: 4,
            direction: NativeSelectionDirection::Backward,
        }
    );
    assert_eq!(
        adapter::selection_to_bytes(unicode, &unicode_selection),
        Some((1..8, true))
    );
}

#[test]
fn compute_respects_composition_and_revision_freshness() {
    let mut model = model_with_input("");
    model.composing = true;
    assert!(!model.request_automatic_compute());
    model.composing = false;
    assert!(model.request_automatic_compute());
    let token = model.compute_in_flight.clone().unwrap();
    model.note_local_edit("newer".into(), selection(5, 5));
    assert!(!model.accept_compute_reply(&token));
    model.finish_compute(token);
    assert!(model.request_manual_compute(false));
    assert!(model.compute_in_flight.is_some());
}

#[test]
fn stale_compute_failure_does_not_override_newer_draft() {
    let mut model = model_with_input("");
    model.note_local_edit("first".into(), selection(5, 5));
    assert!(model.request_automatic_compute());
    let stale = model.compute_in_flight.clone().unwrap();
    model.note_local_edit("second".into(), selection(6, 6));
    assert!(!model.fail_compute(stale, "old failure".into()));
    assert!(model.error.is_none());
    assert!(model.compute_in_flight.is_none());

    model.note_compute_pending();
    assert!(model.request_automatic_compute());
    let current = model.compute_in_flight.clone().unwrap();
    assert!(model.fail_compute(current, "current failure".into()));
    assert_eq!(model.error.as_deref(), Some("current failure"));
    assert!(!model.has_unfinished_compute());
}

#[test]
fn local_edit_and_clear_reset_the_unfinished_compute_revision() {
    let mut model = model_with_input("");
    model.note_compute_pending();
    assert!(model.has_unfinished_compute());

    model.note_local_edit("{\"a\":1}".into(), selection(7, 7));
    assert_eq!(model.unfinished_compute_revision, None);
    assert!(!model.has_unfinished_compute());

    model.note_compute_pending();
    assert!(model.has_unfinished_compute());
    model.clear_result_for_edit();
    assert!(model.has_unfinished_compute());
    model.note_local_edit(String::new(), selection(0, 0));
    assert_eq!(model.unfinished_compute_revision, None);
    assert!(!model.has_unfinished_compute());
}

#[test]
fn failed_draft_blocks_old_snapshots_actions_and_compute_across_hide() {
    let mut model = PluginWorkspaceModel::default();
    let remote = snapshot("original");
    model.begin(remote.clone());
    model.note_local_edit("unsaved".into(), selection(7, 7));
    model.note_formula_change("unsaved formula".into());
    model.manual_compute_pending = true;
    model.auto_compute_due = true;
    model.fail_draft_sync("rejected".into());
    assert!(model.is_idle());
    assert!(!model.manual_compute_pending && !model.auto_compute_due);
    assert!(!model.request_automatic_compute());
    assert!(!model.request_manual_compute(false));
    assert!(!model.begin_action("copy-upper"));
    assert!(!model.apply_snapshot(remote.clone()));
    model.interrupt();
    assert!(!model.begin_action("copy-upper"));
    assert_eq!(model.workspace().unwrap().input, "unsaved");
    assert_eq!(model.workspace().unwrap().formula, "unsaved formula");
    assert_eq!(
        model.resume_snapshot_decision(&remote, model.state_seq(), model.revision),
        model::PluginWorkspaceResumeDecision::Reconcile
    );
}

#[test]
fn clear_cancels_manual_run_queued_behind_an_in_flight_compute() {
    let mut model = model_with_input("original");
    assert!(model.request_automatic_compute());
    let token = model.compute_in_flight.clone().unwrap();
    assert!(!model.request_manual_compute(true));
    assert!(model.manual_compute_pending);
    model.note_local_edit(String::new(), selection(0, 0));
    model.queue_source(model::PluginWorkspaceSourceOperation::Clear);
    let (_, clear) = model.take_queued_source().unwrap();
    assert!(model.finish_source(clear));
    assert!(model.finish_compute(token));
    assert!(!model.manual_compute_pending && !model.auto_compute_due);
    assert!(!model.has_unfinished_compute());
}

#[test]
fn retry_replays_an_inactive_modes_unsaved_formula_before_returning_to_current_mode() {
    use model::PluginWorkspaceConfigOperation::{Formula, Mode};
    let remote = snapshot("original");
    let mut local = remote.clone();
    local.formulas.insert("lower".into(), "unsaved".into());
    assert_eq!(
        model::resume_config_operations(&remote, &local),
        vec![
            Mode("lower".into()),
            Formula("unsaved".into()),
            Mode("upper".into())
        ]
    );
}

#[test]
fn local_state_changes_clear_busy_action_and_reject_stale_completion() {
    let mut model = model_with_input("hello");
    assert!(model.begin_action("copy-upper"));
    let first = model.request_token().unwrap();

    model.note_indentation_change(4);
    assert!(model.busy_action.is_none());
    assert!(model.workspace().unwrap().busy_action_id.is_none());
    assert!(!model.action_reply_is_current("copy-upper", &first));
    assert!(!model.fail_action_if_current("copy-upper", &first, "stale failure".into()));
    assert!(model.error.is_none());
    while model.take_queued_config().is_some() {
        model.finish_config();
    }

    let changes: [fn(&mut PluginWorkspaceModel); 4] = [
        |model| {
            model.note_local_edit("changed".into(), selection(7, 7));
        },
        |model| {
            model.note_formula_change("next-formula".into());
        },
        |model| {
            model.note_mode_change("lower".into());
        },
        |model| {
            model.note_indentation_change(2);
        },
    ];
    for change in changes {
        assert!(model.begin_action("copy-upper"));
        change(&mut model);
        assert!(model.busy_action.is_none());
        assert!(model.workspace().unwrap().busy_action_id.is_none());
        while model.take_queued_config().is_some() {
            model.finish_config();
        }
    }

    assert!(model.begin_action("copy-upper"));
    let current = model.request_token().unwrap();
    assert!(!model.fail_action_if_current("copy-upper", &first, "stale failure".into()));
    assert_eq!(model.busy_action.as_deref(), Some("copy-upper"));
    assert!(model.error.is_none());
    assert!(model.fail_action_if_current("copy-upper", &current, "current failure".into()));
    assert!(model.busy_action.is_none());
    assert_eq!(model.error.as_deref(), Some("current failure"));
}

#[test]
fn shortcuts_respect_composition_mode_focus_menu_and_cancel() {
    let ctrl_tab = KeyModifiers {
        control: true,
        modified: true,
        ..Default::default()
    };
    assert_eq!(
        effective_shortcut("tab", ctrl_tab, PluginWorkspacePane::Input, false, false),
        Some(PluginWorkspaceShortcut::NextMode)
    );
    assert_eq!(
        effective_shortcut("tab", ctrl_tab, PluginWorkspacePane::Input, false, true),
        None
    );
    assert_eq!(
        effective_shortcut("l", primary(), PluginWorkspacePane::Input, false, false),
        Some(PluginWorkspaceShortcut::FocusFormula)
    );
    assert_eq!(
        effective_shortcut(
            "enter",
            modifiers(),
            PluginWorkspacePane::Formula,
            false,
            false
        ),
        Some(PluginWorkspaceShortcut::Run)
    );
    assert_eq!(
        effective_shortcut("enter", primary(), PluginWorkspacePane::Input, false, false),
        Some(PluginWorkspaceShortcut::Run)
    );
    assert_eq!(
        effective_shortcut(
            "c",
            {
                let mut mods = primary();
                mods.shift = true;
                mods
            },
            PluginWorkspacePane::Input,
            false,
            false
        ),
        Some(PluginWorkspaceShortcut::CopyResult)
    );
    assert_eq!(
        effective_shortcut("down", modifiers(), PluginWorkspacePane::Input, true, false),
        Some(PluginWorkspaceShortcut::MenuNext)
    );
    assert_eq!(
        effective_shortcut("tab", modifiers(), PluginWorkspacePane::Input, true, false),
        Some(PluginWorkspaceShortcut::MenuNextFocus)
    );
    let shift_tab = KeyModifiers {
        shift: true,
        modified: true,
        ..Default::default()
    };
    assert_eq!(
        effective_shortcut("tab", shift_tab, PluginWorkspacePane::Input, true, false),
        Some(PluginWorkspaceShortcut::MenuPreviousFocus)
    );
    for modifiers in [
        KeyModifiers {
            command: true,
            shift: true,
            modified: true,
            ..Default::default()
        },
        KeyModifiers {
            control: true,
            shift: true,
            modified: true,
            ..Default::default()
        },
        KeyModifiers {
            alt: true,
            shift: true,
            modified: true,
            ..Default::default()
        },
    ] {
        assert_eq!(
            effective_shortcut("tab", modifiers, PluginWorkspacePane::Input, true, false),
            None
        );
    }
    assert_eq!(
        effective_shortcut(
            "escape",
            modifiers(),
            PluginWorkspacePane::Input,
            true,
            false
        ),
        Some(PluginWorkspaceShortcut::Escape)
    );
    assert_eq!(
        effective_shortcut("k", primary(), PluginWorkspacePane::Input, true, false),
        None
    );
}

#[test]
fn snapshots_are_isolated_by_invocation_session_and_generation() {
    let model = model_with_input("main");
    let mut same = snapshot("main");
    same.generation = 2;
    assert!(model.accepts_snapshot(&same));
    let mut other_invocation = snapshot("main");
    other_invocation.invocation_id = "child-invocation".into();
    assert!(!model.accepts_snapshot(&other_invocation));
    let mut other_session = snapshot("main");
    other_session.session_id = 99;
    assert!(!model.accepts_snapshot(&other_session));
    let mut older = snapshot("main");
    older.generation = 0;
    assert!(!model.accepts_snapshot(&older));
    let mut older_same_generation = snapshot("main");
    older_same_generation.content_version = 2;
    assert!(!model.accepts_snapshot(&older_same_generation));
}

#[test]
fn resume_snapshot_requires_unchanged_local_state_and_current_identity() {
    use model::PluginWorkspaceResumeDecision::{Defer, Ignore, Install, Reconcile};
    let mut model = model_with_input("draft");
    let request_seq = model.state_seq();
    let request_revision = model.revision;

    let same = snapshot("draft");
    assert_eq!(
        model.resume_snapshot_decision(&same, request_seq, request_revision),
        Install
    );
    let changed = snapshot("remote draft");
    assert_eq!(
        model.resume_snapshot_decision(&changed, request_seq, request_revision),
        Reconcile
    );

    let mut older_generation = same.clone();
    older_generation.generation = 0;
    assert_eq!(
        model.resume_snapshot_decision(&older_generation, request_seq, request_revision),
        Ignore
    );
    let mut other_session = same.clone();
    other_session.session_id = 99;
    assert_eq!(
        model.resume_snapshot_decision(&other_session, request_seq, request_revision),
        Ignore
    );
    let mut other_invocation = same.clone();
    other_invocation.invocation_id = "inv-other".into();
    assert_eq!(
        model.resume_snapshot_decision(&other_invocation, request_seq, request_revision),
        Ignore
    );
    let mut older_content = same.clone();
    older_content.content_version = 2;
    assert_eq!(
        model.resume_snapshot_decision(&older_content, request_seq, request_revision),
        Defer
    );

    model.note_local_edit("newer".into(), selection(5, 5));
    assert_eq!(
        model.resume_snapshot_decision(&same, request_seq, request_revision),
        Defer
    );

    let mut current = snapshot("newer");
    current.generation = 2;
    assert_eq!(
        model.resume_snapshot_decision(&current, model.state_seq(), model.revision),
        Install
    );
    assert!(model.request_manual_compute(false));
    assert_eq!(
        model.resume_snapshot_decision(&current, model.state_seq(), model.revision),
        Defer
    );
}

#[test]
fn request_tokens_validate_session_generation_content_and_revision() {
    let mut model = model_with_input("draft");
    let token = model.request_token().unwrap();
    assert!(model.request_token_is_current(&token));

    let mut newer_version = snapshot("draft");
    newer_version.content_version += 1;
    assert!(model.apply_version(&newer_version));
    assert!(!model.request_token_is_current(&token));
    let refreshed = model.request_token().unwrap();
    assert!(model.request_token_is_current(&refreshed));
    model.note_local_edit("changed".into(), selection(7, 7));
    assert!(!model.request_token_is_current(&refreshed));
    assert_ne!(refreshed.session_id, 0);
}

#[test]
fn version_ack_preserves_local_draft_without_reinstalling_a_full_snapshot() {
    let mut model = model_with_input("draft");
    model.note_local_edit("updated".into(), selection(7, 7));
    let ack = PluginWorkspaceVersion {
        invocation_id: "inv-1".into(),
        session_id: 11,
        generation: 1,
        content_version: 4,
    };
    assert!(model.apply_version_info(&ack));
    let workspace = model.workspace().unwrap();
    assert_eq!(workspace.input, "updated");
    assert_eq!(workspace.generation, 1);
    assert_eq!(workspace.content_version, 4);

    let stale = PluginWorkspaceVersion {
        generation: 0,
        ..ack
    };
    assert!(!model.apply_version_info(&stale));
    assert_eq!(model.workspace().unwrap().generation, 1);
}

#[test]
fn opening_invocation_survives_interrupt_and_close_clears_resume_state() {
    let mut page = super::PluginWorkspacePage {
        opening_invocation: Some("inv-1".into()),
        resume_pending: true,
        ..Default::default()
    };
    assert!(page.model.workspace().is_none());
    page.model.interrupt();
    assert_eq!(page.opening_invocation.as_deref(), Some("inv-1"));
    assert!(page.resume_pending);
}

#[test]
fn two_context_sync_triggers_serialize_and_last_commit_wins() {
    let mut page = super::PluginWorkspacePage::default();
    let mut committed_context = "first";
    let mut dispatched = Vec::new();

    assert!(page.start_context_sync());
    dispatched.push(committed_context);

    committed_context = "second";
    assert!(!page.start_context_sync());
    assert!(page.context_sync_pending);

    page.finish_context_sync();
    assert!(page.context_sync_pending);
    assert!(page.start_context_sync());
    dispatched.push(committed_context);
    page.finish_context_sync();

    assert_eq!(dispatched, vec!["first", "second"]);
    assert!(!page.context_sync_pending);
    assert!(!page.context_sync_in_flight);
}

#[test]
fn workspace_actions_route_through_core_and_do_not_duplicate_while_busy() {
    let source = include_str!("../controller.rs");
    assert!(!source.contains("copy_text_with_feedback"));
    assert!(!source.contains("write_to_clipboard"));
    assert!(!source.contains("new_string("));

    let mut model = model_with_input("hello");
    assert!(model.begin_action("copy-upper"));
    assert!(!model.begin_action("copy-result"));
    model.finish_action("copy-upper");
    assert!(model.begin_action("copy-result"));
}

fn hidden_window_options() -> WindowOptions {
    WindowOptions {
        show: false,
        focus: false,
        ..Default::default()
    }
}

fn open_component(
    cx: &mut TestAppContext,
    workspace: PluginWorkspace,
) -> (AnyWindowHandle, Entity<LauncherView>) {
    cx.update(gpui_kit::init);
    cx.update(crate::launcher::bind_keys);
    open_window(cx, hidden_window_options(), move |window, cx| {
        let view = cx.new(|cx| LauncherView::new(window, cx));
        view.update(cx, |view, cx| {
            view.presence.presented = true;
            view.initialize_plugin_workspace_tool_window(workspace, window, cx);
        });
        view
    })
}

#[gpui_kit::test]
fn empty_workspace_focuses_input_and_nonempty_workspace_focuses_formula(cx: &mut TestAppContext) {
    let (window, view) = open_component(cx, snapshot(""));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let view = view.read(cx);
        let controls = view.plugin_workspace_controls().unwrap();
        assert!(controls.source.read(cx).focus_handle(cx).is_focused(window));
    })
    .unwrap();
    cx.update_window(window, |_, _, _| {}).unwrap();

    let (window, view) = open_component(cx, snapshot("existing input"));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let view = view.read(cx);
        let controls = view.plugin_workspace_controls().unwrap();
        assert!(controls
            .formula
            .read(cx)
            .focus_handle(cx)
            .is_focused(window));
    })
    .unwrap();
}

#[gpui_kit::test]
fn action_menu_supports_keyboard_and_outside_dismissal(cx: &mut TestAppContext) {
    let (window, view) = open_component(cx, snapshot("hello"));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        view.update(cx, |view, cx| {
            assert!(view.handle_plugin_workspace_shortcut("k", primary(), false, window, cx,));
            assert!(view.plugin_workspace.model.actions_open);
            assert_eq!(view.plugin_workspace.model.action_selected, 0);
        });
        window.press("shift-tab", cx);
        assert_eq!(view.read(cx).plugin_workspace.model.action_selected, 1);
        window.press("tab", cx);
        assert_eq!(view.read(cx).plugin_workspace.model.action_selected, 0);
        view.update(cx, |view, cx| {
            assert!(view.handle_plugin_workspace_shortcut("down", modifiers(), false, window, cx,));
            assert_eq!(view.plugin_workspace.model.action_selected, 1);
        });
        window.render_frame(cx);
        assert!(window.try_find("plugin-workspace-actions-panel").is_some());
        window.click("page-action-dismiss", cx);
        window.render_frame(cx);
        assert!(!view.read(cx).plugin_workspace.model.actions_open);
    })
    .unwrap();
}

#[gpui_kit::test]
fn action_menu_restores_exact_focus_for_each_pane_and_dismissal(cx: &mut TestAppContext) {
    let (window, view) = open_component(cx, snapshot("hello"));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let handles = {
            let view = view.read(cx);
            let controls = view.plugin_workspace_controls().unwrap();
            [
                controls.source.read(cx).focus_handle(cx),
                controls.formula.read(cx).focus_handle(cx),
                controls.output.read(cx).focus_handle(cx),
            ]
        };

        for (index, handle) in handles.into_iter().enumerate() {
            handle.focus(window, cx);
            assert!(handle.is_focused(window));
            view.update(cx, |view, cx| {
                view.toggle_plugin_workspace_actions(window, cx)
            });
            assert!(view.read(cx).plugin_workspace.model.actions_open);
            assert_eq!(
                view.read(cx).plugin_workspace.actions_return_focus.as_ref(),
                Some(&handle)
            );

            window.render_frame(cx);
            match index {
                0 => window.press("escape", cx),
                1 => window.click("page-action-dismiss", cx),
                _ => view.update(cx, |view, cx| {
                    view.toggle_plugin_workspace_actions(window, cx)
                }),
            }
            window.render_frame(cx);

            let view = view.read(cx);
            assert!(!view.plugin_workspace.model.actions_open);
            assert!(view.plugin_workspace.actions_return_focus.is_none());
            assert!(handle.is_focused(window));
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn action_activation_clears_return_focus_without_restoring_a_stale_handle(cx: &mut TestAppContext) {
    let (window, view) = open_component(cx, snapshot("hello"));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let formula = view
            .read(cx)
            .plugin_workspace_controls()
            .unwrap()
            .formula
            .read(cx)
            .focus_handle(cx);
        formula.focus(window, cx);
        view.update(cx, |view, cx| {
            view.toggle_plugin_workspace_actions(window, cx)
        });
        assert!(view
            .read(cx)
            .plugin_workspace
            .actions_return_focus
            .is_some());

        window.render_frame(cx);
        window.click("plugin-workspace-action-0", cx);
        window.render_frame(cx);

        let view = view.read(cx);
        assert!(!view.plugin_workspace.model.actions_open);
        assert!(view.plugin_workspace.actions_return_focus.is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn ime_composition_keeps_workspace_shortcuts_out_of_the_way(cx: &mut TestAppContext) {
    let (window, view) = open_component(cx, snapshot(""));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let bounds = window.find("plugin-workspace-input-pane").bounds();
        let source = view
            .read(cx)
            .plugin_workspace_controls()
            .unwrap()
            .source
            .clone();
        let handler = gpui_kit::ElementInputHandler::new(bounds, source);
        let mut ime = gpui_kit::test::TestInput::new(handler, window);
        ime.compose_text(None, "zhong", Some(5..5), cx);
        assert!(ime.marked_text_range(cx).is_some());
        view.update(cx, |view, cx| {
            assert!(!view.handle_plugin_workspace_shortcut("k", primary(), false, window, cx,));
            assert!(!view.plugin_workspace.model.actions_open);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn workspace_reflows_from_dual_panes_to_stacked_at_narrow_width(cx: &mut TestAppContext) {
    let (window, view) = open_component(cx, snapshot("hello"));
    cx.simulate_window_resize(window, gpui_kit::size(px(900.), px(640.)));
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let input = window.find("plugin-workspace-input-pane").bounds();
        let output = window.find("plugin-workspace-output-pane").bounds();
        assert!(input.right() <= output.left());
    })
    .unwrap();
    cx.simulate_window_resize(window, gpui_kit::size(px(560.), px(640.)));
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let input = window.find("plugin-workspace-input-pane").bounds();
        let output = window.find("plugin-workspace-output-pane").bounds();
        assert!(input.bottom() <= output.top());
        assert!(output.bottom() <= window.viewport_size().height + px(1.));
        let _ = view;
    })
    .unwrap();
}

#[gpui_kit::test]
fn v3_k08_f6_pane_cycling_and_ctrl_tab_keep_editor_tab_indent(cx: &mut TestAppContext) {
    let (window, view) = open_component(cx, snapshot("hello"));
    cx.simulate_window_resize(window, gpui_kit::size(px(1000.), px(690.)));
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("plugin-workspace-footer").is_some());
        assert!(window.try_find("plugin-workspace-modes").is_some());
        assert_eq!(
            view.read(cx).plugin_workspace.model.pane,
            PluginWorkspacePane::Formula
        );

        window.press("f6", cx);
        assert_eq!(
            view.read(cx).plugin_workspace.model.pane,
            PluginWorkspacePane::Input
        );
        window.press("f6", cx);
        assert_eq!(
            view.read(cx).plugin_workspace.model.pane,
            PluginWorkspacePane::Output
        );
        window.press("shift-f6", cx);
        assert_eq!(
            view.read(cx).plugin_workspace.model.pane,
            PluginWorkspacePane::Input
        );

        window.press("ctrl-tab", cx);
        assert_eq!(
            view.read(cx)
                .plugin_workspace
                .model
                .workspace()
                .map(|w| w.mode.as_str()),
            Some("lower")
        );
    })
    .unwrap();
}

#[cfg(target_os = "macos")]
fn open_live_native_workspace(live: &LiveLauncher) -> (anywhere_protocol::SessionId, String) {
    use anywhere_protocol::{HostView, InputMode};
    let session_id = live.reserve_activation().unwrap();
    let initial = live
        .activate_session(session_id, InputMode::Search)
        .blocking_recv()
        .unwrap()
        .unwrap()
        .unwrap();
    let searched = live
        .update_input(
            "JSON Workspace".into(),
            initial.revision + 1,
            None,
            InputMode::Search,
        )
        .blocking_recv()
        .unwrap()
        .unwrap()
        .unwrap();
    let candidate = searched
        .candidates
        .iter()
        .find(|candidate| {
            candidate
                .command_id
                .as_deref()
                .is_some_and(|id| id == "native:dev.anywhere.json-workspace:open")
        })
        .expect("built-in native workspace command should be searchable");
    let result = live
        .execute(searched.revision, candidate.id.clone())
        .blocking_recv()
        .unwrap()
        .unwrap();
    let Some(HostView::NativeTool { id, input }) = result.view else {
        panic!("native workspace command did not return a native tool");
    };
    assert_eq!(id, "plugin.workspace");
    (session_id, input)
}

#[cfg(target_os = "macos")]
type LiveWorkspaceView = (
    tempfile::TempDir,
    gpui_kit::AnyWindowHandle,
    gpui_kit::Entity<LauncherView>,
);

#[cfg(target_os = "macos")]
fn open_live_workspace_view_unrendered(cx: &mut TestAppContext) -> LiveWorkspaceView {
    let directory = tempfile::tempdir().unwrap();
    let live = Arc::new(
        LiveLauncher::open_at(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                directory.path().join("plugins"),
            ),
        )
        .unwrap(),
    );
    live.enable_synchronous_requests_for_test();
    let (session_id, invocation_id) = open_live_native_workspace(&live);

    cx.update(gpui_kit::init);
    let (window, view) = open_window(cx, hidden_window_options(), move |window, cx| {
        let view = cx.new(|cx| LauncherView::new(window, cx));
        view.update(cx, |view, cx| {
            view.live = Some(live);
            view.presence.presented = true;
            view.live_state.session_id = Some(session_id);
            view.open_plugin_workspace(invocation_id, window, cx);
        });
        view
    });
    wait_for_workspace(cx, &view);
    (directory, window, view)
}

#[cfg(target_os = "macos")]
fn open_live_workspace_view(cx: &mut TestAppContext) -> LiveWorkspaceView {
    let (directory, window, view) = open_live_workspace_view_unrendered(cx);
    cx.update_window(window, |_, window, cx| window.render_frame(cx))
        .unwrap();
    (directory, window, view)
}

#[cfg(target_os = "macos")]
fn compose_in_editor(
    window: &mut Window,
    cx: &mut gpui_kit::App,
    editor: gpui_kit::Entity<impl gpui_kit::EntityInputHandler + 'static>,
    bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
    text: &str,
    selection: Option<std::ops::Range<usize>>,
) {
    let handler = gpui_kit::ElementInputHandler::new(bounds, editor);
    let mut ime = gpui_kit::test::TestInput::new(handler, window);
    ime.compose_text(None, text, selection, cx);
}

#[cfg(target_os = "macos")]
fn commit_in_editor(
    window: &mut Window,
    cx: &mut gpui_kit::App,
    editor: gpui_kit::Entity<impl gpui_kit::EntityInputHandler + 'static>,
    bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
    text: &str,
) {
    let handler = gpui_kit::ElementInputHandler::new(bounds, editor);
    let mut ime = gpui_kit::test::TestInput::new(handler, window);
    ime.commit_text(text, cx);
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn native_workspace_ime_cancel_reconciles_selected_source_and_formula_editors(
    cx: &mut TestAppContext,
) {
    let (_directory, window, view) = open_live_workspace_view(cx);

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        view.update(cx, |view, cx| {
            view.plugin_workspace_source_changed("{\"base\":1}".into(), 0..10, false, cx);
        });
    })
    .unwrap();
    wait_for_source(cx, &view, "{\"base\":1}");
    advance_clock(cx, 300);
    wait_for_compute(cx, &view);
    cx.run_until_parked();
    let original_input = cx.update(|cx| {
        view.read(cx)
            .plugin_workspace
            .model
            .workspace()
            .unwrap()
            .input
            .clone()
    });

    cx.update_window(window, |_, window, cx| {
        let source = view
            .read(cx)
            .plugin_workspace_controls()
            .unwrap()
            .source
            .clone();
        let len = source.read(cx).value().len();
        source.update(cx, |state, cx| state.set_selected_range(0..len, cx));
        window.render_frame(cx);
        let bounds = window.find("plugin-workspace-input-pane").bounds();
        compose_in_editor(window, cx, source, bounds, "ni", Some(2..2));
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| view.read(cx).plugin_workspace.model.composing)
    });
    assert!(cx.update(|cx| {
        let model = &view.read(cx).plugin_workspace.model;
        model.workspace().is_some_and(|workspace| {
            workspace.input == original_input && workspace.output.is_some()
        })
    }));

    cx.update_window(window, |_, window, cx| {
        let source = view
            .read(cx)
            .plugin_workspace_controls()
            .unwrap()
            .source
            .clone();
        window.render_frame(cx);
        let bounds = window.find("plugin-workspace-input-pane").bounds();
        compose_in_editor(window, cx, source, bounds, "", None);
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            model.composing_reported == Some(false)
                && !model.composing
                && model.source_in_flight.is_none()
                && model.queued_source.is_none()
                && model.error.is_none()
                && model.workspace().is_some_and(|workspace| {
                    workspace.input.is_empty() && workspace.output.is_none()
                })
        })
    });
    assert!(cx.update(|cx| {
        let controls = view.read(cx).plugin_workspace_controls().unwrap();
        controls.source.read(cx).value().is_empty()
            && view
                .read(cx)
                .plugin_workspace
                .model
                .workspace()
                .is_some_and(|workspace| workspace.input.is_empty() && workspace.output.is_none())
    }));

    cx.update_window(window, |_, window, cx| {
        let source = view
            .read(cx)
            .plugin_workspace_controls()
            .unwrap()
            .source
            .clone();
        let formula = view
            .read(cx)
            .plugin_workspace_controls()
            .unwrap()
            .formula
            .clone();
        window.render_frame(cx);
        let bounds = window.find("plugin-workspace-input-pane").bounds();
        commit_in_editor(window, cx, source, bounds, "{\"a\":1}");
        commit_in_editor(window, cx, formula, bounds, ".a");
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            model.source_in_flight.is_none()
                && !model.config_in_flight
                && model
                    .workspace()
                    .is_some_and(|workspace| workspace.formula == ".a")
        })
    });
    advance_clock(cx, 300);
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            model.compute_in_flight.is_none()
                && model
                    .workspace()
                    .is_some_and(|workspace| workspace.output.as_deref() == Some("1"))
        })
    });
    cx.run_until_parked();

    cx.update_window(window, |_, window, cx| {
        let formula = view
            .read(cx)
            .plugin_workspace_controls()
            .unwrap()
            .formula
            .clone();
        let len = formula.read(cx).value().len();
        formula.update(cx, |state, cx| state.set_selected_range(0..len, cx));
        window.render_frame(cx);
        let bounds = window.find("plugin-workspace-input-pane").bounds();
        compose_in_editor(window, cx, formula, bounds, "ni", Some(2..2));
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| view.read(cx).plugin_workspace.model.composing)
    });
    assert!(cx.update(|cx| {
        let model = &view.read(cx).plugin_workspace.model;
        model.workspace().is_some_and(|workspace| {
            workspace.formula == ".a" && workspace.output.as_deref() == Some("1")
        })
    }));

    cx.update_window(window, |_, window, cx| {
        let formula = view
            .read(cx)
            .plugin_workspace_controls()
            .unwrap()
            .formula
            .clone();
        window.render_frame(cx);
        let bounds = window.find("plugin-workspace-input-pane").bounds();
        compose_in_editor(window, cx, formula, bounds, "", None);
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            model.composing_reported == Some(false)
                && !model.composing
                && !model.config_in_flight
                && model.error.is_none()
                && model.workspace().is_some_and(|workspace| {
                    workspace.formula.is_empty() && workspace.output.is_none()
                })
        })
    });
    assert!(cx.update(|cx| {
        let controls = view.read(cx).plugin_workspace_controls().unwrap();
        controls.formula.read(cx).value().is_empty()
    }));
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn native_workspace_ime_cancel_without_text_change_does_not_recompute(cx: &mut TestAppContext) {
    let (_directory, window, view) = open_live_workspace_view(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        view.update(cx, |view, cx| {
            view.plugin_workspace_source_changed("{\"a\":1}".into(), 0..7, false, cx);
        });
    })
    .unwrap();
    wait_for_source(cx, &view, "{\"a\":1}");
    advance_clock(cx, 300);
    wait_for_compute(cx, &view);
    cx.run_until_parked();
    let computes_before = cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started);
    let input_before = cx.update(|cx| {
        view.read(cx)
            .plugin_workspace
            .model
            .workspace()
            .unwrap()
            .input
            .clone()
    });

    cx.update_window(window, |_, window, cx| {
        let source = view
            .read(cx)
            .plugin_workspace_controls()
            .unwrap()
            .source
            .clone();
        let len = source.read(cx).value().len();
        source.update(cx, |state, cx| state.set_selected_range(len..len, cx));
        window.render_frame(cx);
        let bounds = window.find("plugin-workspace-input-pane").bounds();
        compose_in_editor(window, cx, source, bounds, "ni", Some(2..2));
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| view.read(cx).plugin_workspace.model.composing)
    });

    cx.update_window(window, |_, window, cx| {
        let source = view
            .read(cx)
            .plugin_workspace_controls()
            .unwrap()
            .source
            .clone();
        window.render_frame(cx);
        let bounds = window.find("plugin-workspace-input-pane").bounds();
        compose_in_editor(window, cx, source, bounds, "", None);
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            model.composing_reported == Some(false) && !model.composing
        })
    });
    advance_clock(cx, 400);
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            model.compute_in_flight.is_none()
                && model.source_in_flight.is_none()
                && model.error.is_none()
        })
    });
    assert_eq!(
        cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started),
        computes_before
    );
    assert!(cx.update(|cx| {
        let model = &view.read(cx).plugin_workspace.model;
        model.workspace().is_some_and(|workspace| {
            workspace.input.as_str() == input_before && workspace.output.is_some()
        })
    }));
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn native_workspace_ime_commit_computes_once_and_snapshot_sync_does_not_loop(
    cx: &mut TestAppContext,
) {
    let (_directory, window, view) = open_live_workspace_view(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        view.update(cx, |view, cx| {
            view.plugin_workspace_source_changed("\"\"".into(), 0..2, false, cx);
        });
    })
    .unwrap();
    wait_for_source(cx, &view, "\"\"");
    advance_clock(cx, 300);
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            model.compute_in_flight.is_none()
                && model
                    .workspace()
                    .is_some_and(|workspace| workspace.output.as_deref() == Some("\"\""))
        })
    });
    cx.run_until_parked();
    let computes_before = cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started);

    cx.update_window(window, |_, window, cx| {
        let source = view
            .read(cx)
            .plugin_workspace_controls()
            .unwrap()
            .source
            .clone();
        source.update(cx, |state, cx| state.set_selected_range(1..1, cx));
        window.render_frame(cx);
        let bounds = window.find("plugin-workspace-input-pane").bounds();
        compose_in_editor(window, cx, source, bounds, "ni", Some(2..2));
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| view.read(cx).plugin_workspace.model.composing)
    });
    cx.update_window(window, |_, window, cx| {
        let source = view
            .read(cx)
            .plugin_workspace_controls()
            .unwrap()
            .source
            .clone();
        let bounds = window.find("plugin-workspace-input-pane").bounds();
        let handler = gpui_kit::ElementInputHandler::new(bounds, source);
        let mut ime = gpui_kit::test::TestInput::new(handler, window);
        ime.commit_text("你", cx);
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            model.source_in_flight.is_none()
                && !model.composing
                && model.workspace().is_some_and(|workspace| {
                    workspace.input == "\"你\"" && workspace.output.is_none()
                })
        })
    });
    advance_clock(cx, 300);
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            model.compute_in_flight.is_none()
                && model
                    .workspace()
                    .is_some_and(|workspace| workspace.output.as_deref() == Some("\"你\""))
        })
    });
    assert_eq!(
        cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started),
        computes_before + 1
    );
    let revision_before = cx.update(|cx| {
        let model = &view.read(cx).plugin_workspace.model;
        (model.revision, model.state_seq())
    });

    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.apply_plugin_workspace_snapshot_to_editors(window, cx);
        });
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    advance_clock(cx, 400);
    cx.update(|cx| {
        let model = &view.read(cx).plugin_workspace.model;
        assert_eq!(model.compute_started, computes_before + 1);
        assert_eq!((model.revision, model.state_seq()), revision_before);
        assert!(model.source_in_flight.is_none());
        assert!(model.queued_source.is_none());
        assert!(model.compute_in_flight.is_none());
        assert!(model.is_idle());
    });
}

#[cfg(target_os = "macos")]
fn wait_until(cx: &mut TestAppContext, mut condition: impl FnMut(&mut TestAppContext) -> bool) {
    for _ in 0..500 {
        cx.run_until_parked();
        if condition(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out waiting for background workspace work");
}

#[cfg(target_os = "macos")]
fn wait_for_workspace(cx: &mut TestAppContext, view: &Entity<LauncherView>) {
    wait_until(cx, |cx| {
        cx.update(|cx| view.read(cx).plugin_workspace.model.workspace().is_some())
    });
}

#[cfg(target_os = "macos")]
fn wait_for_source(cx: &mut TestAppContext, view: &Entity<LauncherView>, input: &str) {
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            model.source_in_flight.is_none()
                && model
                    .workspace()
                    .is_some_and(|workspace| workspace.input.as_str() == input)
        })
    });
}

#[cfg(target_os = "macos")]
fn wait_for_drained_source(
    cx: &mut TestAppContext,
    view: &Entity<LauncherView>,
    input: &str,
    error_checked: bool,
) {
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            model.source_in_flight.is_none()
                && model.queued_source.is_none()
                && model
                    .workspace()
                    .is_some_and(|workspace| workspace.input.as_str() == input)
                && (!error_checked || model.error.is_none())
        })
    });
}

#[cfg(target_os = "macos")]
fn wait_for_compute(cx: &mut TestAppContext, view: &Entity<LauncherView>) {
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            model.compute_in_flight.is_none()
                && model
                    .workspace()
                    .is_some_and(|workspace| workspace.output.is_some())
        })
    });
}

#[cfg(target_os = "macos")]
fn advance_clock(cx: &mut TestAppContext, millis: u64) {
    cx.background_executor
        .advance_clock(Duration::from_millis(millis));
    cx.run_until_parked();
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn native_workspace_debounces_and_manual_run_cancels_the_timer(cx: &mut TestAppContext) {
    let (_directory, window, view) = open_live_workspace_view_unrendered(cx);

    let revision_before = cx.update(|cx| view.read(cx).plugin_workspace.model.revision);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        view.update(cx, |view, cx| {
            view.plugin_workspace_source_changed("{\"a\":1}".into(), 0..0, false, cx);
        });
    })
    .unwrap();
    wait_for_source(cx, &view, "{\"a\":1}");
    assert!(cx.update(|cx| {
        view.read(cx)
            .plugin_workspace
            .model
            .workspace()
            .is_some_and(|workspace| workspace.output.is_none())
    }));
    assert!(cx.update(|cx| { view.read(cx).plugin_workspace.model.revision > revision_before }));

    let computes_before_debounce =
        cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started);
    advance_clock(cx, 299);
    assert_eq!(
        cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started),
        computes_before_debounce
    );
    assert!(cx.update(|cx| {
        view.read(cx)
            .plugin_workspace
            .model
            .workspace()
            .is_some_and(|workspace| workspace.output.is_none())
    }));
    advance_clock(cx, 1);
    assert_eq!(
        cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started),
        computes_before_debounce + 1
    );
    assert!(cx.update(|cx| {
        view.read(cx)
            .plugin_workspace
            .model
            .workspace()
            .is_some_and(|workspace| workspace.output.is_some())
    }));
    assert!(cx.update(|cx| {
        let view = view.read(cx);
        let output = view
            .plugin_workspace
            .model
            .workspace()
            .and_then(|workspace| workspace.output.clone())
            .expect("compute output");
        view.plugin_workspace_controls()
            .expect("workspace controls")
            .output
            .read(cx)
            .value()
            .as_ref()
            == output
    }));
    wait_until(cx, |cx| {
        cx.update(|cx| {
            view.read(cx)
                .plugin_workspace
                .model
                .compute_in_flight
                .is_none()
        })
    });

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        view.update(cx, |view, cx| {
            view.plugin_workspace_source_changed("{\"b\":2}".into(), 0..0, false, cx);
        });
    })
    .unwrap();
    wait_for_source(cx, &view, "{\"b\":2}");
    let computes_before_manual =
        cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        view.update(cx, |view, cx| {
            view.plugin_workspace_run_now(cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started),
        computes_before_manual + 1
    );
    assert!(cx.update(|cx| {
        view.read(cx)
            .plugin_workspace
            .model
            .workspace()
            .is_some_and(|workspace| workspace.output.is_some())
    }));
    advance_clock(cx, 400);
    assert_eq!(
        cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started),
        computes_before_manual + 1
    );
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn native_workspace_whole_document_paste_replaces_shorter_text_without_stale_selection(
    cx: &mut TestAppContext,
) {
    let (_directory, window, view) = open_live_workspace_view_unrendered(cx);
    let longer = "{\"users\":[{\"name\":\"Ada\"},{\"name\":\"林\"}]}";
    let shorter = "{\"x\":1}";

    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.focus_plugin_workspace_source(window, cx);
        });
        window.render_frame(cx);
    })
    .unwrap();
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(longer.to_owned()));
    cx.update_window(window, |_, window, cx| {
        window.press("secondary-v", cx);
    })
    .unwrap();
    wait_for_drained_source(cx, &view, longer, false);

    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(shorter.to_owned()));
    cx.update_window(window, |_, window, cx| {
        window.press("secondary-a", cx);
        window.press("secondary-v", cx);
    })
    .unwrap();
    wait_for_drained_source(cx, &view, shorter, true);

    cx.update(|cx| {
        let model = &view.read(cx).plugin_workspace.model;
        let workspace = model.workspace().expect("workspace should remain active");
        let end = shorter.encode_utf16().count() as u32;
        assert_eq!(workspace.input, shorter);
        assert_eq!(workspace.selection.start, end);
        assert_eq!(workspace.selection.end, end);
        assert_eq!(
            workspace.selection.direction,
            PluginWorkspaceSelectionDirection::None
        );
        assert!(model.error.is_none(), "unexpected error: {:?}", model.error);
        assert_eq!(
            view.read(cx)
                .plugin_workspace_controls()
                .expect("workspace controls")
                .source
                .read(cx)
                .value()
                .as_ref(),
            shorter
        );
    });
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn native_workspace_hidden_before_initial_snapshot_still_resumes(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let live = Arc::new(
        LiveLauncher::open_at(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                directory.path().join("plugins"),
            ),
        )
        .unwrap(),
    );
    live.enable_synchronous_requests_for_test();
    let (session_id, invocation_id) = open_live_native_workspace(&live);
    let expected_invocation = invocation_id.clone();

    cx.update(gpui_kit::init);
    let (window, view) = open_window(cx, hidden_window_options(), move |window, cx| {
        let view = cx.new(|cx| LauncherView::new(window, cx));
        view.update(cx, |view, cx| {
            view.live = Some(live);
            view.presence.presented = true;
            view.live_state.session_id = Some(session_id);
            view.open_plugin_workspace(invocation_id, window, cx);
            view.presence.presented = false;
            view.interrupt_plugin_workspace_for_hide();
        });
        view
    });

    assert!(cx.update(|cx| {
        let view = view.read(cx);
        view.plugin_workspace.model.workspace().is_none()
            && view.plugin_workspace.opening_invocation.as_deref()
                == Some(expected_invocation.as_str())
            && view.plugin_workspace.resume_pending
    }));

    cx.update_window(window, |_, _, cx| {
        view.update(cx, |view, cx| {
            view.presence.presented = true;
            view.request_plugin_workspace_resume_snapshot(cx);
        });
    })
    .unwrap();
    wait_for_workspace(cx, &view);
    assert!(cx.update(|cx| {
        let view = view.read(cx);
        view.plugin_workspace
            .model
            .workspace()
            .is_some_and(|workspace| workspace.invocation_id == expected_invocation)
            && view.plugin_workspace.opening_invocation.is_none()
    }));
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn native_workspace_resume_snapshot_does_not_overwrite_newer_local_edit(cx: &mut TestAppContext) {
    let (_directory, window, view) = open_live_workspace_view_unrendered(cx);
    cx.run_until_parked();
    assert!(cx.update(|cx| {
        view.read(cx)
            .plugin_workspace
            .model
            .workspace()
            .is_some_and(|workspace| workspace.input.is_empty())
    }));

    cx.update_window(window, |_, _, cx| {
        view.update(cx, |view, cx| {
            view.presence.presented = false;
            view.interrupt_plugin_workspace_for_hide();
            view.presence.presented = true;
            view.request_plugin_workspace_resume_snapshot(cx);
            view.plugin_workspace_source_changed("newer draft".into(), 0..0, false, cx);
        });
    })
    .unwrap();

    wait_for_source(cx, &view, "newer draft");
    cx.run_until_parked();
    assert!(cx.update(|cx| {
        let view = view.read(cx);
        let model = &view.plugin_workspace.model;
        model
            .workspace()
            .is_some_and(|workspace| workspace.input == "newer draft")
            && model
                .workspace()
                .is_some_and(|workspace| workspace.output.is_none())
    }));
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn native_workspace_hidden_before_debounce_resumes_automatic_compute(cx: &mut TestAppContext) {
    let (_directory, window, view) = open_live_workspace_view_unrendered(cx);

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        view.update(cx, |view, cx| {
            view.plugin_workspace_source_changed("{\"a\":1}".into(), 0..0, false, cx);
        });
    })
    .unwrap();
    wait_for_source(cx, &view, "{\"a\":1}");
    assert!(cx.update(|cx| {
        let model = &view.read(cx).plugin_workspace.model;
        model.has_unfinished_compute()
            && model
                .workspace()
                .is_some_and(|workspace| workspace.output.is_none())
    }));
    let computes_before = cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started);

    cx.update_window(window, |_, _, cx| {
        view.update(cx, |view, cx| {
            view.presence.presented = false;
            view.interrupt_plugin_workspace_for_hide();
            view.presence.presented = true;
            view.request_plugin_workspace_resume_snapshot(cx);
        });
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let page = &view.read(cx).plugin_workspace;
            !page.resume_pending
                && !page.resume_in_flight
                && !page.resume_retry_pending
                && page.model.has_unfinished_compute()
        })
    });
    assert_eq!(
        cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started),
        computes_before
    );

    advance_clock(cx, 300);
    wait_for_compute(cx, &view);
    assert_eq!(
        cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started),
        computes_before + 1
    );
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn native_workspace_cleared_before_debounce_does_not_resume_compute(cx: &mut TestAppContext) {
    let (_directory, window, view) = open_live_workspace_view_unrendered(cx);

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        view.update(cx, |view, cx| {
            view.plugin_workspace_source_changed("{\"a\":1}".into(), 0..0, false, cx);
        });
    })
    .unwrap();
    wait_for_source(cx, &view, "{\"a\":1}");
    assert!(cx.update(|cx| {
        view.read(cx)
            .plugin_workspace
            .model
            .has_unfinished_compute()
    }));

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        view.update(cx, |view, cx| {
            view.plugin_workspace_clear(cx);
        });
    })
    .unwrap();
    wait_for_drained_source(cx, &view, "", false);
    assert!(!cx.update(|cx| {
        view.read(cx)
            .plugin_workspace
            .model
            .has_unfinished_compute()
    }));
    let computes_before = cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started);

    cx.update_window(window, |_, _, cx| {
        view.update(cx, |view, cx| {
            view.presence.presented = false;
            view.interrupt_plugin_workspace_for_hide();
            view.presence.presented = true;
            view.request_plugin_workspace_resume_snapshot(cx);
        });
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let page = &view.read(cx).plugin_workspace;
            !page.resume_pending && !page.resume_in_flight && !page.resume_retry_pending
        })
    });
    advance_clock(cx, 400);
    assert_eq!(
        cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started),
        computes_before
    );
    assert!(cx.update(|cx| {
        let model = &view.read(cx).plugin_workspace.model;
        model.compute_in_flight.is_none()
            && model
                .workspace()
                .is_some_and(|workspace| workspace.input.is_empty() && workspace.output.is_none())
            && model.error.is_none()
    }));
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn native_workspace_retries_rejected_formula_and_text_before_compute(cx: &mut TestAppContext) {
    use anywhere_protocol::native_bridge::{MAX_FORMULA_UTF16, MAX_TEXT_BYTES};
    let (_directory, _window, view) = open_live_workspace_view_unrendered(cx);
    let oversized = "x".repeat(MAX_FORMULA_UTF16 + 1);
    let before = cx.update(|cx| view.read(cx).plugin_workspace.model.compute_started);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.plugin_workspace_formula_changed(oversized.clone(), cx);
            view.plugin_workspace_run_now(cx);
        })
    });
    wait_until(cx, |cx| {
        cx.update(|cx| view.read(cx).plugin_workspace.model.draft_sync_failed)
    });
    advance_clock(cx, 500);
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            let model = &mut view.plugin_workspace.model;
            assert_eq!(model.compute_started, before);
            assert_eq!(model.workspace().unwrap().formula, oversized);
            assert!(model.error.is_some());
            assert!(!model.begin_action("copy-upper"));
            view.plugin_workspace_formula_changed(String::new(), cx);
        })
    });
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            !model.draft_sync_failed && model.is_idle()
        })
    });
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            view.plugin_workspace_source_changed("x".repeat(MAX_TEXT_BYTES + 1), 0..0, false, cx);
        })
    });
    wait_until(cx, |cx| {
        cx.update(|cx| view.read(cx).plugin_workspace.model.draft_sync_failed)
    });
    cx.update(|cx| {
        view.update(cx, |view, cx| {
            let model = &view.plugin_workspace.model;
            assert_eq!(model.compute_started, before);
            assert_eq!(model.workspace().unwrap().input.len(), MAX_TEXT_BYTES + 1);
            view.plugin_workspace_source_changed("{}".into(), 0..0, false, cx);
            view.plugin_workspace_run_now(cx);
        })
    });
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &view.read(cx).plugin_workspace.model;
            !model.draft_sync_failed && model.is_idle() && model.compute_started == before + 1
        })
    });
    cx.update(|cx| {
        view.update(cx, |view, _| {
            let model = &mut view.plugin_workspace.model;
            assert_eq!(model.workspace().unwrap().input, "{}");
            assert!(model.error.is_none());
            assert!(model.begin_action("copy-upper"));
        })
    });
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn native_workspace_stale_action_error_does_not_override_newer_draft(cx: &mut TestAppContext) {
    let (_directory, window, view) = open_live_workspace_view_unrendered(cx);
    cx.run_until_parked();
    cx.update(|cx| {
        view.update(cx, |view, _| {
            let mut workspace = view
                .plugin_workspace
                .model
                .workspace()
                .cloned()
                .expect("workspace loaded");
            workspace.page.actions.push(PluginWorkspaceAction {
                id: "gpui-only-action".into(),
                title: "GPUI only".into(),
                localized_titles: BTreeMap::new(),
                icon: None,
                shortcut: None,
                kind: PluginWorkspaceActionKind::Plugin,
            });
            let _ = view.plugin_workspace.model.apply_snapshot(workspace);
            assert!(view
                .plugin_workspace
                .model
                .workspace()
                .is_some_and(|workspace| workspace
                    .page
                    .actions
                    .iter()
                    .any(|action| action.id == "gpui-only-action")));
            assert!(view.plugin_workspace.model.is_idle());
        });
    });

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        view.update(cx, |view, cx| {
            view.execute_plugin_workspace_action("gpui-only-action".into(), cx);
            assert!(view.plugin_workspace.model.busy_action.is_some());
            view.plugin_workspace_source_changed("{\"newer\":true}".into(), 0..0, false, cx);
            assert!(view.plugin_workspace.model.busy_action.is_none());
            assert!(view.plugin_workspace.model.error.is_none());
        });
    })
    .unwrap();
    cx.run_until_parked();
    wait_for_source(cx, &view, "{\"newer\":true}");
    cx.run_until_parked();
    assert!(cx.update(|cx| {
        let model = &view.read(cx).plugin_workspace.model;
        model.error.is_none()
            && model.busy_action.is_none()
            && model
                .workspace()
                .is_some_and(|workspace| workspace.input == "{\"newer\":true}")
    }));
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn native_workspace_tool_window_uses_an_independent_session_and_draft(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let live = Arc::new(
        LiveLauncher::open_at(
            anywhere_core::application::frontend_runtime::RuntimePaths::new(
                directory.path().join("data"),
                directory.path().join("plugins"),
            ),
        )
        .unwrap(),
    );
    live.enable_synchronous_requests_for_test();
    let (session_id, invocation_id) = open_live_native_workspace(&live);

    cx.update(gpui_kit::init);
    let (window, parent) = open_window(cx, hidden_window_options(), move |window, cx| {
        let view = cx.new(|cx| LauncherView::new(window, cx));
        view.update(cx, |view, cx| {
            view.live = Some(live);
            view.presence.presented = true;
            view.live_state.session_id = Some(session_id);
            view.live_state.generation = 1;
            view.open_plugin_workspace(invocation_id, window, cx);
        });
        view
    });
    wait_until(cx, |cx| {
        cx.update(|cx| parent.read(cx).plugin_workspace.model.workspace().is_some())
    });

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        parent.update(cx, |view, cx| {
            view.plugin_workspace_source_changed("main-draft".into(), 0..0, false, cx);
        });
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &parent.read(cx).plugin_workspace.model;
            model.source_in_flight.is_none()
                && model
                    .workspace()
                    .is_some_and(|workspace| workspace.input == "main-draft")
        })
    });

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        parent.update(cx, |view, cx| {
            view.open_plugin_workspace_tool_window(window, cx);
        });
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| !parent.read(cx).tool_windows.open.is_empty())
    });
    let (child_handle, child) = cx.update(|cx| {
        let (handle, weak) = parent
            .read(cx)
            .tool_window_handles()
            .next()
            .expect("tool window registered");
        (handle, weak.upgrade().expect("child view alive"))
    });
    cx.run_until_parked();

    let (parent_session, child_session, child_input) = cx.update(|cx| {
        let parent_view = parent.read(cx);
        let child_view = child.read(cx);
        let parent_workspace = parent_view.plugin_workspace.model.workspace().unwrap();
        let child_workspace = child_view.plugin_workspace.model.workspace().unwrap();
        assert!(child_view.kind == ViewKind::ToolWindow);
        assert_eq!(child_view.screen, Screen::PluginWorkspace);
        assert_ne!(
            parent_workspace.invocation_id,
            child_workspace.invocation_id
        );
        assert_ne!(parent_workspace.session_id, child_workspace.session_id);
        (
            parent_workspace.session_id,
            child_workspace.session_id,
            child_workspace.input.clone(),
        )
    });
    assert_eq!(
        child_input
            .strip_prefix("main-draft")
            .unwrap_or(&child_input),
        ""
    );

    cx.update_window(child_handle, |_, window, cx| {
        window.render_frame(cx);
        child.update(cx, |view, cx| {
            view.plugin_workspace_source_changed("child-only".into(), 0..0, false, cx);
        });
    })
    .unwrap();
    wait_until(cx, |cx| {
        cx.update(|cx| {
            let model = &child.read(cx).plugin_workspace.model;
            model.source_in_flight.is_none()
                && model
                    .workspace()
                    .is_some_and(|workspace| workspace.input == "child-only")
        })
    });
    cx.run_until_parked();
    let (parent_input, parent_snapshot_still_valid) = cx.update(|cx| {
        let parent_view = parent.read(cx);
        let input = parent_view
            .plugin_workspace
            .model
            .workspace()
            .unwrap()
            .input
            .clone();
        let valid = parent_view
            .live
            .as_ref()
            .unwrap()
            .window_application()
            .is_session_active(parent_session);
        (input, valid)
    });
    assert_eq!(parent_input, "main-draft");
    assert!(parent_snapshot_still_valid);
    assert_ne!(parent_session, child_session);

    cx.update_window(child_handle, |_, window, cx| {
        child.update(cx, |view, cx| view.prepare_hide(cx));
        window.remove_window();
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.update(|cx| {
        let view = parent.read(cx);
        view.plugin_workspace.model.workspace().is_some()
            && view
                .live
                .as_ref()
                .unwrap()
                .window_application()
                .is_session_active(parent_session)
    }));
}

#[gpui_kit::test]
fn plugin_workspace_refreshes_input_spans_on_formula_error_without_clobbering_caret(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let (window, view) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds::new(
                Default::default(),
                gpui_kit::size(gpui_kit::px(780.), gpui_kit::px(560.)),
            ))),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| LauncherView::new(window, cx)),
    );
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::PluginWorkspace;
            view.presence.presented = true;
            let initial = snapshot("{\"a\": 1}");
            assert!(view.plugin_workspace.model.apply_snapshot(initial));
            view.apply_plugin_workspace_snapshot_to_editors(window, cx);

            // User moves cursor in source editor while compute runs on unchanged text.
            let controls = view.plugin_workspace_controls().unwrap();
            controls.source.update(cx, |state, cx| {
                state.set_selected_range_with_direction(3..3, false, cx);
            });

            let mut updated = snapshot("{\"a\": 1}");
            updated.spans = vec![
                PluginWorkspaceSpan {
                    start: 1,
                    end: 4,
                    kind: PluginWorkspaceTokenKind::String,
                },
                PluginWorkspaceSpan {
                    start: 6,
                    end: 7,
                    kind: PluginWorkspaceTokenKind::Number,
                },
            ];
            updated.diagnostics = vec![PluginWorkspaceDiagnostic {
                target: PluginWorkspaceDiagnosticTarget::Formula,
                code: "ERR".into(),
                message: "formula error".into(),
                line: None,
                column: None,
            }];
            assert!(view.plugin_workspace.model.apply_snapshot(updated));
            view.apply_plugin_workspace_snapshot_to_editors(window, cx);

            let controls = view.plugin_workspace_controls().unwrap();
            assert_eq!(controls.source.read(cx).selected_range(), 3..3);
            assert_eq!(controls.last_decorations.borrow().len(), 2);
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn tasks_narrow_overlay_restores_filter_focus_on_escape_and_toggle(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (window, view) = open_window(
        cx,
        WindowOptions {
            show: false,
            focus: false,
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds::new(
                Default::default(),
                gpui_kit::size(gpui_kit::px(460.), gpui_kit::px(560.)),
            ))),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| LauncherView::new(window, cx)),
    );
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.screen = Screen::Tasks;
            view.presence.presented = true;
            view.tasks.model.rows = vec![crate::host::ExecutionRow {
                id: "t1".into(),
                title: "Build".into(),
                directory: "/tmp".into(),
                command: "cargo build".into(),
                status: anywhere_protocol::ExecutionSessionStatus::Succeeded,
                output_revision: 1,
                exit_code: Some(0),
                started_at_ms: 0,
                finished_at_ms: Some(10),
                output_truncated: false,
                error: None,
            }];
            view.tasks.model.detail = Some(crate::host::ExecutionDetail {
                row: view.tasks.model.rows[0].clone(),
                stdout: gpui_kit::SharedString::from("ok"),
                stderr: gpui_kit::SharedString::from(""),
            });
            view.tasks.focus_input(window, cx);
            assert!(view.tasks.has_focus(window, cx));
            view.open_task_actions(window, cx);
            assert!(view.tasks.model.task_actions_open);
            assert!(view.tasks.controls.actions_return_focus.is_some());
        });
    })
    .unwrap();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let keystroke = gpui_kit::Keystroke::parse_with_os("escape", cx.platform_info().os)
            .expect("valid shortcut");
        window.dispatch_keystroke(keystroke, cx);
    })
    .unwrap();
    cx.update_window(window, |_, window, cx| {
        assert!(!view.read(cx).tasks.model.task_actions_open);
        assert!(view.read(cx).tasks.has_focus(window, cx));
        view.update(cx, |view, cx| view.open_task_actions(window, cx));
        window.render_frame(cx);
        window.press(
            if cfg!(target_os = "macos") {
                "cmd-k"
            } else {
                "ctrl-k"
            },
            cx,
        );
        let view = view.read(cx);
        assert!(!view.tasks.model.task_actions_open);
        assert!(view.tasks.has_focus(window, cx));
    })
    .unwrap();
}

#[gpui_kit::test]
fn v4_long_action_menu_reveals_selection_and_skips_unavailable_copy(cx: &mut TestAppContext) {
    let mut workspace = snapshot("source");
    workspace.can_copy_result = false;
    for index in 2..20 {
        let mut action = workspace.page.actions[0].clone();
        action.id = format!("action-{index}");
        workspace.page.actions.push(action);
    }
    let (window, view) = open_component(cx, workspace);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        view.update(cx, |view, cx| {
            view.toggle_plugin_workspace_actions(window, cx)
        });
        window.render_frame(cx);
        window.press("down", cx);
        assert_eq!(view.read(cx).plugin_workspace.model.action_selected, 2);
        window.press("up", cx);
        window.press("up", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert_eq!(view.read(cx).plugin_workspace.model.action_selected, 19);
        let list = window.find("plugin-workspace-action-list").bounds();
        let last = window.find("plugin-workspace-action-19").bounds();
        assert!(last.top() >= list.top() && last.bottom() <= list.bottom() + px(1.));
    })
    .unwrap();
}

#[gpui_kit::test]
fn declarative_blocks_render_inside_output_pane(cx: &mut TestAppContext) {
    use anywhere_protocol::native_bridge::{
        NativeBlock, NativeCalloutTone, NativeKeyValueItem, NativeMetricItem,
    };
    let mut workspace = snapshot("hello");
    workspace.output = None;
    workspace.blocks = vec![
        NativeBlock::Metrics {
            title: Some("Stats".into()),
            items: vec![NativeMetricItem {
                label: "Chars".into(),
                value: "5".into(),
                detail: Some("UTF-8".into()),
            }],
        },
        NativeBlock::KeyValue {
            title: Some("Meta".into()),
            items: vec![NativeKeyValueItem {
                label: "Mode".into(),
                value: "upper".into(),
            }],
        },
        NativeBlock::Table {
            title: Some("Rows".into()),
            columns: vec!["Col".into()],
            rows: vec![vec!["Val".into()]],
        },
        NativeBlock::Callout {
            tone: NativeCalloutTone::Success,
            title: Some("OK".into()),
            message: "Validated".into(),
        },
        NativeBlock::Badges {
            title: None,
            items: vec!["native".into()],
        },
        NativeBlock::Text {
            title: Some("Code".into()),
            content: "fn main() {}".into(),
            monospace: true,
        },
    ];
    let (window, _view) = open_component(cx, workspace);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("plugin-workspace-blocks").is_some());
        assert!(window.try_find("plugin-block-metrics-0").is_some());
        assert!(window.try_find("plugin-block-kv-1").is_some());
        assert!(window.try_find("plugin-block-table-2").is_some());
        assert!(window.try_find("plugin-block-callout-3").is_some());
        assert!(window.try_find("plugin-block-badges-4").is_some());
        assert!(window.try_find("plugin-block-text-5").is_some());
    })
    .unwrap();
}
