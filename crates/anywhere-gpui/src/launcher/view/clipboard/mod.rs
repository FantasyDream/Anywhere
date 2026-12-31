use super::*;

mod interaction;
mod model;
mod render;
mod requests;
mod rows;
mod shelf;

pub use model::{
    clipboard_actions_for, item_supports_json_workspace, ClipboardActionKind, ClipboardKindFilter,
    ClipboardPageModel, WorkspaceReturnOrigin,
};

use gpui_kit::UniformListScrollHandle;

#[derive(Default)]
pub(super) struct ClipboardControls {
    pub(super) shelf_scroll: UniformListScrollHandle,
    rendered_thumbnail: Option<Arc<gpui_kit::RenderImage>>,
    pub(super) inspector_scroll: ScrollHandle,
    pub(super) inspector: Option<state::ClipboardInspector>,
    pub(super) confirmation: Option<ClipboardConfirmation>,
    pub(super) detail_overlay_open: bool,
    pub(super) narrow_layout: bool,
    pub(super) delete_cancel_focus: Option<FocusHandle>,
    pub(super) delete_confirm_focus: Option<FocusHandle>,
    pub(super) delete_return_focus: Option<FocusHandle>,
    pub(super) suppress_next_input_change: bool,
    pub(super) pending_return_restore: Option<WorkspaceReturnOrigin>,
    _input_edits: Option<Subscription>,
}

impl ClipboardControls {
    pub(super) fn sync_thumbnail_atlas(&mut self, window: &mut Window) {
        let current = self
            .inspector
            .as_ref()
            .and_then(|state| state.thumbnail.as_ref())
            .map(|thumb| &thumb.image);
        if let Some(previous) = self.rendered_thumbnail.as_ref() {
            if current.is_some_and(|image| Arc::ptr_eq(image, previous)) {
                return;
            }
            let _ = window.drop_image(previous.clone());
        }
        self.rendered_thumbnail = current.cloned();
    }
}

impl SearchTool<ClipboardPageModel, ClipboardControls> {
    pub(super) fn release_workspace(&mut self) {
        self.pending.cancel();
        self.controls.inspector = None;
        self.controls.confirmation = None;
        self.controls.suppress_next_input_change = false;
        self.controls.pending_return_restore = None;
        self.model = ClipboardPageModel {
            query_generation: self.model.query_generation,
            operation_generation: self.model.operation_generation,
            ..Default::default()
        };
    }

    pub(super) fn clipboard(
        kind: ViewKind,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Self {
        if !matches!(kind, ViewKind::Main | ViewKind::ClipboardShelf) {
            return Self::empty(Default::default());
        }
        let placeholder = if kind == ViewKind::ClipboardShelf {
            l10n::search_clipboard(locale)
        } else {
            l10n::search_history(locale)
        };
        let (input, subscription) = Self::create_input(
            placeholder,
            window,
            cx,
            |this: &mut LauncherView, input, event: &InputEvent, cx| {
                if !matches!(this.screen, Screen::Clipboard | Screen::ClipboardShelf) {
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    if this.clipboard.controls.suppress_next_input_change {
                        this.clipboard.controls.suppress_next_input_change = false;
                        return;
                    }
                    if let Some((restored_value, cursor)) = this.clipboard.model.space_edit.take() {
                        let input = input.clone();
                        let window_handle = this.window_handle;
                        cx.defer(move |cx| {
                            let _ = window_handle.update(cx, |_, window, cx| {
                                input.update(cx, |input, cx| {
                                    input.set_value(restored_value, window, cx);
                                    input.set_selected_range(cursor..cursor, cx);
                                });
                            });
                        });
                        cx.notify();
                        return;
                    }
                    this.clipboard.controls.pending_return_restore = None;
                    this.reset_clipboard_browsing(cx);
                    this.clipboard.model.query = input.read(cx).value().to_string();
                    this.schedule_clipboard_search(cx);
                    cx.notify();
                }
            },
        );
        let clipboard_edits_subscription = cx.subscribe(
            &input,
            |this: &mut LauncherView, _, event: &InputEditsEvent, cx| {
                if !matches!(this.screen, Screen::Clipboard | Screen::ClipboardShelf)
                    || (!this.preview.open && !this.clipboard_selection_active())
                {
                    return;
                }
                let Some((restored_value, cursor)) =
                    plain_space_insertion(event, &this.clipboard.model.query)
                else {
                    return;
                };
                this.clipboard.model.space_edit = Some((restored_value, cursor));
                if crate::platform::current_key_event_is_repeat() {
                    return;
                }
                if this.preview.open {
                    this.close_preview(cx);
                } else {
                    this.preview_selected_clipboard(cx);
                }
            },
        );
        let controls = ClipboardControls {
            delete_cancel_focus: Some(cx.focus_handle()),
            delete_confirm_focus: Some(cx.focus_handle()),
            _input_edits: Some(clipboard_edits_subscription),
            ..Default::default()
        };
        Self::new(Some(input), Some(subscription), controls)
    }
}
