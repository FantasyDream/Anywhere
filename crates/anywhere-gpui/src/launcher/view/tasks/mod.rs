use super::*;

mod controller;
mod model;
mod render;
#[cfg(test)]
mod tests;

pub use model::TasksPageModel;
use model::{StopConfirmationChoice, StopTaskConfirmation};

use gpui_kit::UniformListScrollHandle;

#[derive(Default)]
pub(super) struct TasksControls {
    pub(super) show_narrow_detail: bool,
    pub(super) output_scroll: UniformListScrollHandle,
    pub(super) actions_return_focus: Option<FocusHandle>,
    pub(super) stop_confirm_focus: Option<StopConfirmationFocus>,
    pub(super) stop_return_focus: Option<FocusHandle>,
}

#[derive(Clone)]
pub(super) struct StopConfirmationFocus {
    pub(super) cancel: FocusHandle,
    pub(super) confirm: FocusHandle,
}

impl SearchTool<TasksPageModel, TasksControls> {
    pub(super) fn stop_follow(&mut self) {
        if let Some(cancel) = self.model.refresh_cancel.take() {
            let _ = cancel.send(());
        }
    }

    pub(super) fn tasks(
        kind: ViewKind,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Self {
        if !matches!(kind, ViewKind::Main | ViewKind::Tasks) {
            return Self::empty(Default::default());
        }
        let (input, subscription) = Self::create_input(
            l10n::find_atask(locale),
            window,
            cx,
            |this: &mut LauncherView, input, event: &InputEvent, cx| {
                if this.screen != Screen::Tasks || !matches!(event, InputEvent::Change) {
                    return;
                }
                let filter = input.read(cx).value().to_string();
                if filter == this.tasks.model.filter {
                    return;
                }
                this.tasks.model.pending_selection = None;
                this.tasks.model.set_filter(filter);
                this.refresh_selected_task_detail(cx);
                cx.notify();
            },
        );
        let controls = TasksControls {
            stop_confirm_focus: Some(StopConfirmationFocus {
                cancel: cx.focus_handle(),
                confirm: cx.focus_handle(),
            }),
            ..Default::default()
        };
        Self::new(Some(input), Some(subscription), controls)
    }
}
