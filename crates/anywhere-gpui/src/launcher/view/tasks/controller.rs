use super::*;
use crate::host::{ExecutionDetail, HostRequest};

impl LauncherView {
    pub fn tasks_window(
        window: &mut Window,
        cx: &mut Context<Self>,
        live: Arc<LiveLauncher>,
        locale: Locale,
    ) -> Self {
        let mut view =
            Self::build_standalone(window, cx, live, locale, ViewKind::Tasks, Screen::Tasks);
        view.presence.presented = true;
        view.surface_focus_handle.focus(window, cx);
        view.resize_window_for_screen(window, cx);
        view
    }

    pub fn initialize_tasks_window(
        &mut self,
        selected_task_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.live.is_none() {
            return;
        }
        self.tasks.model.pending_selection = selected_task_id;
        self.start_tasks_refresh(cx);
        cx.notify();
    }

    pub fn select_execution(&mut self, task_id: String, cx: &mut Context<Self>) {
        self.tasks.model.pending_selection = Some(task_id);
        if self.apply_pending_task_selection(cx) {
            self.refresh_selected_task_detail(cx);
            self.reveal_result_row(self.tasks.model.selected);
        }
        cx.notify();
    }

    pub(crate) fn handle_tasks_navigation_key(
        &mut self,
        key: &str,
        repeated: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_key_with_repeat(key, KeyModifiers::default(), repeated, window, cx);
    }

    #[cfg(test)]
    pub(crate) fn prepare_tasks_launcher_restore_for_test(&mut self) {
        self.screen = Screen::Tasks;
        self.tasks.model.tool_options_open = true;
        self.tasks.model.tool_option_selected = 1;
    }

    pub(in crate::launcher::view) fn open_selected_execution(&mut self, cx: &mut Context<Self>) {
        if let Some(row_id) = self.tasks.model.selected_row().map(|row| row.id.clone()) {
            self.request_task_detail(row_id, cx);
        }
    }

    pub(in crate::launcher::view) fn request_task_detail(
        &mut self,
        task_id: String,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.clone() else {
            return;
        };
        let Some(request_id) = self.tasks.model.begin_detail_request() else {
            return;
        };
        let receiver = live.execution_detail(task_id.clone());
        self.poll_task_detail(receiver, request_id, task_id, cx);
    }

    pub(in crate::launcher::view) fn refresh_selected_task_detail(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if !self.tasks.model.detail_is_current() {
            if let Some(task_id) = self.tasks.model.selected_row().map(|row| row.id.clone()) {
                self.request_task_detail(task_id, cx);
            }
        }
    }

    pub(in crate::launcher::view) fn poll_task_detail(
        &mut self,
        receiver: HostRequest<ExecutionDetail>,
        request_id: u64,
        task_id: String,
        cx: &mut Context<Self>,
    ) {
        self.poll_tool_request(
            receiver,
            move |this| {
                this.tasks.model.finish_detail_request(request_id)
                    && this.screen == Screen::Tasks
                    && this.presence.presented
                    && this
                        .tasks
                        .model
                        .selected_row()
                        .is_some_and(|row| row.id == task_id)
            },
            |this, event, cx| match event {
                Ok(detail) => {
                    this.tasks.model.apply_detail(detail);
                    if this.tasks.model.follow_output {
                        this.tasks.model.request_follow_output();
                    }
                    // The list may have advanced while the detail was loading.
                    this.refresh_selected_task_detail(cx);
                }
                Err(error) => {
                    this.tasks.model.clear_detail();
                    let message = error.unwrap_or_else(|| "task detail request closed".to_owned());
                    this.set_notice(message, components::NoticeKind::Error);
                }
            },
            cx,
        );
    }

    pub(in crate::launcher::view) fn stop_selected_execution(&mut self, cx: &mut Context<Self>) {
        if self.tasks.model.stop_confirmation.is_some() {
            return;
        }
        let Some(confirmation) = self
            .tasks
            .model
            .selected_row()
            .filter(|row| row.status == anywhere_protocol::ExecutionSessionStatus::Running)
            .map(|row| StopTaskConfirmation {
                task_id: row.id.clone(),
                title: row.title.clone(),
                target: row.directory.clone(),
            })
        else {
            return;
        };
        self.tasks.model.stop_confirmation = Some(confirmation);
        self.tasks.model.stop_confirmation_choice = StopConfirmationChoice::Cancel;
        self.tasks.model.tool_options_open = false;
        self.tasks.model.tool_option_selected = 0;
        self.tasks.model.task_actions_open = false;
        self.tasks.model.task_action_selected = 0;
        self.focus_stop_confirmation_button(false, cx);
        cx.notify();
    }

    fn focus_stop_confirmation_button(&mut self, confirm: bool, cx: &mut Context<Self>) {
        self.defer_on_window(cx, move |this, window, cx| {
            if this.screen != Screen::Tasks || !this.tasks.model.stop_confirmation_open() {
                return;
            }
            let selected =
                this.tasks.model.stop_confirmation_choice == StopConfirmationChoice::Stop;
            if selected == confirm {
                if let Some(focus) = &this.tasks.controls.stop_confirm_focus {
                    let target = if confirm {
                        &focus.confirm
                    } else {
                        &focus.cancel
                    };
                    target.focus(window, cx);
                }
            }
        });
    }

    fn set_stop_confirmation_choice(&mut self, stop: bool, cx: &mut Context<Self>) {
        let choice = if stop {
            StopConfirmationChoice::Stop
        } else {
            StopConfirmationChoice::Cancel
        };
        if self.tasks.model.stop_confirmation_choice == choice {
            return;
        }
        self.tasks.model.stop_confirmation_choice = choice;
        self.focus_stop_confirmation_button(stop, cx);
        cx.notify();
    }

    pub(in crate::launcher::view) fn capture_stop_confirmation_return_focus(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.tasks.model.stop_confirmation.is_none()
            || self.tasks.controls.stop_return_focus.is_some()
        {
            return;
        }
        let modal_focus = self.tasks.controls.stop_confirm_focus.as_ref();
        self.tasks.controls.stop_return_focus = window.focused(cx).filter(|focused| {
            modal_focus.is_none_or(|focus| focused != &focus.cancel && focused != &focus.confirm)
        });
    }

    fn restore_stop_confirmation_focus(&mut self, cx: &mut Context<Self>) {
        let target = self
            .tasks
            .controls
            .stop_return_focus
            .take()
            .unwrap_or_else(|| self.surface_focus_handle.clone());
        self.defer_on_window(cx, move |this, window, cx| {
            if this.screen == Screen::Tasks && !this.tasks.model.stop_confirmation_open() {
                target.focus(window, cx);
            }
        });
    }

    pub(in crate::launcher::view) fn cancel_stop_execution(&mut self, cx: &mut Context<Self>) {
        if self.tasks.model.stop_confirmation.take().is_none() {
            return;
        }
        self.tasks.model.stop_confirmation_choice = StopConfirmationChoice::Cancel;
        self.restore_stop_confirmation_focus(cx);
        cx.notify();
    }

    pub(in crate::launcher::view) fn confirm_stop_execution(&mut self, cx: &mut Context<Self>) {
        let Some(confirmation) = self.tasks.model.stop_confirmation.take() else {
            self.tasks.model.stop_confirmation_choice = StopConfirmationChoice::Cancel;
            return;
        };
        self.tasks.model.stop_confirmation_choice = StopConfirmationChoice::Cancel;
        if self
            .tasks
            .model
            .stoppable_row(&confirmation.task_id)
            .is_some()
        {
            if let Some(live) = self.live.clone() {
                let receiver = live.stop_execution(confirmation.task_id);
                self.poll_screen_host(
                    receiver,
                    |this| this.screen == Screen::Tasks,
                    |_, (), _| {},
                    cx,
                );
            }
        }
        self.restore_stop_confirmation_focus(cx);
        cx.notify();
    }

    pub(in crate::launcher::view) fn remove_selected_execution(&mut self, cx: &mut Context<Self>) {
        if let (Some(live), Some(row)) = (self.live.clone(), self.tasks.model.selected_row()) {
            if row.status.is_active() {
                return;
            }
            let receiver = live.remove_execution(row.id.clone());
            self.poll_screen_host(
                receiver,
                |this| this.screen == Screen::Tasks,
                |_, (), _| {},
                cx,
            );
            cx.notify();
        }
    }

    fn save_tasks_return_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.page_actions_visible() {
            self.tasks.controls.actions_return_focus = window.focused(cx);
        }
    }

    fn activate_tasks_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tasks.model.tool_option_selected = 0;
        self.notice = None;
        self.surface_focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(in crate::launcher::view) fn open_tool_options(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_tasks_return_focus(window, cx);
        self.tasks.model.tool_options_open = true;
        self.tasks.model.task_actions_open = false;
        self.tasks.model.task_action_selected = 0;
        self.activate_tasks_overlay(window, cx);
    }

    pub(in crate::launcher::view) fn close_tool_options(&mut self, cx: &mut Context<Self>) {
        self.tasks.model.tool_options_open = false;
        self.tasks.model.tool_option_selected = 0;
        cx.notify();
    }

    pub(in crate::launcher::view) fn move_tool_option(
        &mut self,
        down: bool,
        cx: &mut Context<Self>,
    ) {
        self.tasks.model.tool_option_selected =
            (self.tasks.model.tool_option_selected + if down { 1 } else { 2 }) % 3;
        cx.notify();
    }

    pub(in crate::launcher::view) fn execute_tool_option(
        &mut self,
        option: usize,
        cx: &mut Context<Self>,
    ) {
        self.tasks.model.tool_options_open = false;
        self.tasks.model.tool_option_selected = 0;
        match option {
            0 => self.start_tasks_refresh(cx),
            1 => cx.emit(LauncherEvent::RestoreLauncher),
            2 => self.set_notice(
                l10n::task_keyboard_help(
                    self.locale,
                    &crate::platform::primary_shortcut_label("F"),
                    &crate::platform::primary_shortcut_label("."),
                ),
                components::NoticeKind::Info,
            ),
            _ => {}
        }
        cx.notify();
    }

    pub(in crate::launcher::view) fn open_task_actions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(detail) = self.tasks.model.detail.as_ref() else {
            return;
        };
        if detail.row.status.is_active() {
            self.tasks.model.task_action_selected = 0;
        } else {
            self.tasks.model.task_action_selected = self
                .tasks
                .model
                .task_action_selected
                .min(Self::task_action_count(detail.row.status) - 1);
        }
        self.save_tasks_return_focus(window, cx);
        self.tasks.model.task_actions_open = true;
        self.tasks.model.tool_options_open = false;
        self.activate_tasks_overlay(window, cx);
    }

    pub(in crate::launcher::view) fn close_task_actions(&mut self, cx: &mut Context<Self>) {
        self.tasks.model.task_actions_open = false;
        self.tasks.model.task_action_selected = 0;
        cx.notify();
    }

    pub(in crate::launcher::view) fn task_action_count(
        status: anywhere_protocol::ExecutionSessionStatus,
    ) -> usize {
        if status.is_active() {
            1
        } else {
            2
        }
    }

    pub(in crate::launcher::view) fn move_task_action(
        &mut self,
        direction: i8,
        cx: &mut Context<Self>,
    ) {
        let Some(detail) = self.tasks.model.detail.as_ref() else {
            self.close_task_actions(cx);
            return;
        };
        let actions = Self::task_action_count(detail.row.status);
        if actions == 0 {
            return;
        }
        self.tasks.model.task_action_selected = if direction < 0 {
            (self.tasks.model.task_action_selected + actions - 1) % actions
        } else {
            (self.tasks.model.task_action_selected + 1) % actions
        };
        cx.notify();
    }

    pub(in crate::launcher::view) fn execute_task_action(
        &mut self,
        action: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(detail) = self.tasks.model.detail.clone() else {
            self.close_task_actions(cx);
            return;
        };
        self.tasks.model.task_actions_open = false;
        self.tasks.model.task_action_selected = 0;
        match action {
            0 => {
                cx.write_to_clipboard(ClipboardItem::new_string(detail.row.command));
                self.set_notice(
                    l10n::command_copied(self.locale),
                    components::NoticeKind::Success,
                );
                cx.notify();
            }
            1 if !detail.row.status.is_active() => self.remove_selected_execution(cx),
            _ => {}
        }
    }

    pub(in crate::launcher::view) fn start_tasks_refresh(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.clone() else {
            return;
        };
        self.tasks.stop_follow();
        self.clear_notice();
        self.tasks.model.refresh_generation = self.tasks.model.refresh_generation.wrapping_add(1);
        let generation = self.tasks.model.refresh_generation;
        let (cancel, mut cancelled) = oneshot::channel();
        self.tasks.model.refresh_cancel = Some(cancel);
        let mut receiver = live.follow_executions();
        cx.spawn(async move |this, cx| loop {
            let event = {
                let shared = receiver.borrow_and_update();
                shared.clone()
            };
            if let Some(event) = event {
                let should_continue = this
                    .update(cx, |this, cx| {
                        if generation != this.tasks.model.refresh_generation
                            || this.screen != Screen::Tasks
                            || !this.presence.presented
                        {
                            return false;
                        }
                        match event {
                            Ok(rows) => {
                                this.apply_tasks_rows(rows, cx);
                                cx.notify();
                            }
                            Err(error) => {
                                this.set_notice(error, components::NoticeKind::Error);
                                cx.notify();
                            }
                        }
                        true
                    })
                    .unwrap_or(false);
                if !should_continue {
                    break;
                }
            }
            tokio::select! {
                _ = &mut cancelled => break,
                change = receiver.changed() => if change.is_err() { break; },
            }
        })
        .detach();
    }

    pub(in crate::launcher::view) fn apply_tasks_rows(
        &mut self,
        rows: Vec<crate::host::ExecutionRow>,
        cx: &mut Context<Self>,
    ) {
        let had_tasks = !self.tasks.model.rows.is_empty();
        let previous_selection = self.tasks.model.selected_row().map(|row| row.id.clone());
        self.tasks.model.apply_rows(rows);
        if had_tasks && self.tasks.model.rows.is_empty() {
            self.defer_on_window(cx, |this, window, cx| {
                if this.screen == Screen::Tasks && this.tasks.model.rows.is_empty() {
                    this.surface_focus_handle.focus(window, cx);
                }
            });
        }
        let reveal_selection = self.apply_pending_task_selection(cx);
        self.refresh_selected_task_detail(cx);
        if reveal_selection
            || self.tasks.model.selected_row().map(|row| row.id.as_str())
                != previous_selection.as_deref()
        {
            self.reveal_result_row(self.tasks.model.selected);
        }
    }

    fn apply_pending_task_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(task_id) = self.tasks.model.pending_selection.as_deref() else {
            return false;
        };
        let Some(index) = self
            .tasks
            .model
            .rows
            .iter()
            .position(|row| row.id == task_id)
        else {
            return false;
        };
        self.tasks.model.pending_selection = None;
        if !self.tasks.model.visible_indices().contains(&index) {
            self.tasks.model.set_filter(String::new());
            let previous_input = self.tasks.input_value(cx);
            self.defer_on_window(cx, move |this, window, cx| {
                if this.screen == Screen::Tasks
                    && this.tasks.model.filter.is_empty()
                    && this.tasks.input_value(cx) == previous_input
                {
                    this.tasks.clear_input(window, cx);
                }
            });
        }
        self.tasks.model.selected = index;
        self.tasks.model.clear_detail();
        self.tasks.model.tool_options_open = false;
        self.tasks.model.tool_option_selected = 0;
        self.tasks.model.task_actions_open = false;
        self.tasks.model.task_action_selected = 0;
        true
    }

    pub(in crate::launcher::view) fn cancel_tasks_refresh(&mut self) {
        self.tasks.stop_follow();
        self.tasks.model.clear_detail();
    }

    pub(in crate::launcher::view) fn handle_tasks_overlay_keys(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        cx: &mut Context<Self>,
    ) -> crate::launcher::view::input::KeyFlow {
        use crate::launcher::view::input::KeyFlow;
        if self.screen != Screen::Tasks {
            return KeyFlow::Continue;
        }
        if self.tasks.model.stop_confirmation.is_some() {
            match input.key {
                "left" if !input.modifiers.modified && !input.repeated => {
                    self.set_stop_confirmation_choice(false, cx);
                }
                "right" if !input.modifiers.modified && !input.repeated => {
                    self.set_stop_confirmation_choice(true, cx);
                }
                "tab"
                    if !input.modifiers.command
                        && !input.modifiers.control
                        && !input.modifiers.alt
                        && !input.repeated =>
                {
                    let stop =
                        self.tasks.model.stop_confirmation_choice != StopConfirmationChoice::Stop;
                    self.set_stop_confirmation_choice(stop, cx);
                }
                "enter" | "return" | "space" | " "
                    if !input.modifiers.modified && !input.repeated =>
                {
                    if self.tasks.model.stop_confirmation_choice == StopConfirmationChoice::Stop {
                        self.confirm_stop_execution(cx);
                    } else {
                        self.cancel_stop_execution(cx);
                    }
                }
                "escape" if !input.modifiers.modified && !input.repeated => {
                    self.cancel_stop_execution(cx);
                }
                _ => {}
            }
            return KeyFlow::Handled;
        }
        if self.tasks.model.tool_options_open {
            if input.modifiers.primary_only() && input.key.eq_ignore_ascii_case("k") {
                self.close_tool_options(cx);
                return KeyFlow::Handled;
            }
            if !input.modifiers.modified {
                match input.key {
                    "down" | "up" => self.move_tool_option(input.key == "down", cx),
                    "enter" | "return" => {
                        self.execute_tool_option(self.tasks.model.tool_option_selected, cx)
                    }
                    "escape" => self.close_tool_options(cx),
                    _ => {}
                }
            }
            return KeyFlow::Handled;
        }
        if self.tasks.model.task_actions_open {
            if input.modifiers.primary_only() && input.key.eq_ignore_ascii_case("k") {
                self.close_task_actions(cx);
                return KeyFlow::Handled;
            }
            if !input.modifiers.modified {
                match input.key {
                    "down" => self.move_task_action(1, cx),
                    "up" => self.move_task_action(-1, cx),
                    "enter" | "return" => {
                        self.execute_task_action(self.tasks.model.task_action_selected, cx)
                    }
                    "escape" => self.close_task_actions(cx),
                    _ => {}
                }
            }
            return KeyFlow::Handled;
        }
        KeyFlow::Continue
    }

    pub(in crate::launcher::view) fn handle_tasks_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match key {
            "down" | "up" => {
                let down = key == "down";
                self.tasks.model.pending_selection = None;
                if !self.tasks.model.visible_indices().is_empty() {
                    let previous = self.tasks.model.selected;
                    if down {
                        self.tasks.model.select_next_visible();
                    } else {
                        self.tasks.model.select_previous_visible();
                    }
                    self.reveal_result_row(self.tasks.model.selected);
                    if self.tasks.model.selected != previous {
                        self.tasks.model.clear_detail();
                        if let Some(task_id) =
                            self.tasks.model.selected_row().map(|row| row.id.clone())
                        {
                            self.request_task_detail(task_id, cx);
                        }
                    }
                    cx.notify();
                }
            }
            "enter" | "return" => {
                if self.tasks_is_narrow(window)
                    && !self.tasks.controls.show_narrow_detail
                    && !self.tasks.model.visible_indices().is_empty()
                {
                    self.tasks.controls.show_narrow_detail = true;
                    if self.tasks.model.follow_output {
                        self.tasks.model.request_follow_output();
                    }
                    self.surface_focus_handle.focus(window, cx);
                    cx.notify();
                    return;
                }
                if self.tasks.has_focus(window, cx) {
                    self.surface_focus_handle.focus(window, cx);
                } else {
                    self.open_selected_execution(cx);
                }
            }
            "escape" => {
                if self.tasks.controls.show_narrow_detail && self.tasks_is_narrow(window) {
                    self.tasks.controls.show_narrow_detail = false;
                    self.tasks.focus_input(window, cx);
                    cx.notify();
                } else if !self.tasks.model.filter.is_empty() {
                    self.tasks.clear_input(window, cx);
                    self.tasks.model.set_filter(String::new());
                    self.surface_focus_handle.focus(window, cx);
                    cx.notify();
                } else {
                    self.go_back(window, cx);
                }
            }
            _ => {}
        }
    }
}
