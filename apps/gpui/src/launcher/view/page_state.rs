use super::*;
use gpui_kit::UniformListScrollHandle;

pub(super) struct SearchTool<Model, Controls = ()> {
    pub(super) model: Model,
    input: Option<Entity<InputState>>,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) actions_scroll: ScrollHandle,
    pub(super) controls: Controls,
    _input_event: Option<Subscription>,
}

impl<Model: Default, Controls: Default> SearchTool<Model, Controls> {
    fn empty(controls: Controls) -> Self {
        Self::new(None, None, controls)
    }

    fn new(
        input: Option<Entity<InputState>>,
        _input_event: Option<Subscription>,
        controls: Controls,
    ) -> Self {
        Self {
            input,
            model: Model::default(),
            scroll: UniformListScrollHandle::new(),
            actions_scroll: ScrollHandle::new(),
            controls,
            _input_event,
        }
    }

    fn create_input(
        placeholder: String,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
        on_event: impl Fn(&mut LauncherView, Entity<InputState>, &InputEvent, &mut Context<LauncherView>)
            + 'static,
    ) -> (Entity<InputState>, Subscription) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe(&input, on_event);
        (input, subscription)
    }
}

impl<Model: Default> SearchTool<Model> {
    fn main_query_tool(
        kind: ViewKind,
        screen: Screen,
        placeholder: String,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
        on_change: fn(&mut LauncherView, String, &mut Context<LauncherView>),
    ) -> Self {
        if kind != ViewKind::Main {
            return Self::empty(());
        }
        let (input, subscription) = Self::create_input(
            placeholder,
            window,
            cx,
            move |this: &mut LauncherView, input, event: &InputEvent, cx| {
                if this.screen == screen && matches!(event, InputEvent::Change) {
                    on_change(this, input.read(cx).value().to_string(), cx);
                    cx.notify();
                }
            },
        );
        Self::new(Some(input), Some(subscription), ())
    }
}

impl<Model, Controls> SearchTool<Model, Controls> {
    pub(super) fn editor(&self) -> Option<&Entity<InputState>> {
        self.input.as_ref()
    }

    #[cfg(test)]
    pub(super) fn has_input(&self) -> bool {
        self.input.is_some()
    }

    pub(super) fn has_focus(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.input
            .as_ref()
            .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }

    pub(super) fn input_value(&self, cx: &gpui_kit::App) -> String {
        self.input
            .as_ref()
            .map_or_else(String::new, |input| input.read(cx).value().to_string())
    }

    pub(super) fn set_input_value(
        &self,
        value: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        if let Some(input) = &self.input {
            super::set_input_value(input, value, window, cx);
        }
    }

    pub(super) fn clear_input(&self, window: &mut Window, cx: &mut Context<LauncherView>) {
        self.set_input_value("", window, cx);
    }

    pub(super) fn focus_input(&self, window: &mut Window, cx: &mut Context<LauncherView>) {
        if let Some(input) = &self.input {
            input.update(cx, |input, cx| input.focus(window, cx));
        }
    }

    pub(super) fn focus_and_select_all(&self, window: &mut Window, cx: &mut Context<LauncherView>) {
        if let Some(input) = &self.input {
            input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        }
    }

    pub(super) fn set_placeholder(
        &self,
        placeholder: String,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        if let Some(input) = &self.input {
            input.update(cx, |input, cx| {
                input.set_placeholder(placeholder, window, cx)
            });
        }
    }

    pub(super) fn scroll_base(&self) -> ScrollHandle {
        ScrollHandles::base(&self.scroll)
    }

    #[cfg(test)]
    pub(super) fn test_input(&self) -> &Entity<InputState> {
        self.input
            .as_ref()
            .expect("test requested SearchTool input on a view kind without one")
    }
}

#[derive(Default)]
pub(super) struct ClipboardControls {
    pub(super) shelf_scroll: UniformListScrollHandle,
    pub(super) inspector_scroll: ScrollHandle,
    pub(super) inspector: Option<state::ClipboardInspector>,
    pub(super) confirmation: Option<ClipboardConfirmation>,
    pub(super) detail_overlay_open: bool,
    pub(super) narrow_layout: bool,
    pub(super) delete_cancel_focus: Option<FocusHandle>,
    pub(super) delete_confirm_focus: Option<FocusHandle>,
    pub(super) delete_return_focus: Option<FocusHandle>,
    pub(super) search_task: Option<gpui_kit::Task<()>>,
    _input_edits: Option<Subscription>,
}

#[derive(Default)]
pub(super) struct TasksControls {
    pub(super) show_narrow_detail: bool,
    pub(super) output_scroll: UniformListScrollHandle,
    pub(super) actions_return_focus: Option<FocusHandle>,
}

impl SearchTool<ClipboardPageModel, ClipboardControls> {
    pub(super) fn release_workspace(&mut self) {
        self.controls.search_task = None;
        self.controls.inspector = None;
        self.controls.confirmation = None;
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

impl SearchTool<AppHistoryPageModel> {
    pub(super) fn close(&mut self, live: Option<&LiveLauncher>) {
        self.model.session_generation = self.model.session_generation.wrapping_add(1);
        self.model.query_generation = self.model.query_generation.wrapping_add(1);
        self.model.close_object_actions();
        self.model.loading = false;
        if let (Some(live), Some(session_id)) = (live, self.model.session_id.take()) {
            live.cancel_app_history_session(session_id);
        }
    }

    pub(super) fn history(
        kind: ViewKind,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Self {
        Self::main_query_tool(
            kind,
            Screen::ApplicationHistory,
            l10n::app_history_search(locale),
            window,
            cx,
            |this, query, cx| {
                this.app_history.model.set_query(query);
                this.schedule_app_history_search(cx);
            },
        )
    }
}

impl SearchTool<BrowserPageModel> {
    pub(super) fn close(&mut self, live: Option<&LiveLauncher>) {
        let session = self.model.session_id;
        self.model.close();
        if let (Some(live), Some(session_id)) = (live, session) {
            live.cancel_browser_session(session_id);
        }
    }

    pub(super) fn browser(
        kind: ViewKind,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Self {
        Self::main_query_tool(
            kind,
            Screen::BrowserWorkbench,
            l10n::browser_search_tabs_placeholder(locale),
            window,
            cx,
            |this, query, cx| {
                this.browser.model.set_query(query);
                this.schedule_browser_query(cx);
            },
        )
    }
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
        Self::new(Some(input), Some(subscription), Default::default())
    }
}

impl SearchTool<WebListPageModel> {
    pub(super) fn close(&mut self, live: Option<&LiveLauncher>) {
        let previous = self.model.invocation_id.take();
        self.model.close();
        if let (Some(live), Some(invocation_id)) = (live, previous) {
            live.close_web_list(invocation_id);
        }
    }

    pub(super) fn web_list(
        kind: ViewKind,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Self {
        Self::main_query_tool(
            kind,
            Screen::WebList,
            l10n::web_list_search_placeholder(locale),
            window,
            cx,
            |this, query, cx| {
                this.web_list.model.set_query(query);
                this.schedule_web_list_query(cx);
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tests_helper::build_tool_window_view;

    mod tests_helper {
        use super::*;

        pub(super) fn build_tool_window_view(
            kind: ViewKind,
            cx: &mut gpui_kit::TestAppContext,
        ) -> (gpui_kit::AnyWindowHandle, Entity<LauncherView>) {
            cx.update(gpui_kit::init);
            cx.update(|cx| {
                gpui_kit::open_window(
                    gpui_kit::WindowOptions {
                        show: false,
                        focus: false,
                        ..Default::default()
                    },
                    cx,
                    |window, cx| {
                        cx.new(|cx| {
                            LauncherView::build(
                                window,
                                cx,
                                LauncherModel::preview(Locale::En),
                                Locale::En,
                                None,
                                None,
                                kind,
                            )
                        })
                    },
                )
            })
            .unwrap()
        }
    }

    #[gpui_kit::test]
    fn search_tool_input_helpers_manage_focus_selection_and_absent_noops(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (window, view) = build_tool_window_view(ViewKind::Main, cx);
        cx.update_window(window, |_, window, cx| {
            view.update(cx, |view, cx| {
                assert!(view.input.is_some());
                assert!(view.clipboard.editor().is_some());
                view.clipboard.set_input_value("clip item", window, cx);
                assert_eq!(view.clipboard.input_value(cx), "clip item");
                view.clipboard.focus_and_select_all(window, cx);
                assert!(view.clipboard.has_focus(window, cx));
                assert_eq!(view.clipboard.test_input().read(cx).selected_range(), 0..9);
                view.clipboard.clear_input(window, cx);
                assert_eq!(view.clipboard.input_value(cx), "");
                view.clipboard
                    .set_placeholder("Updated".to_owned(), window, cx);
            });
        })
        .unwrap();

        let (tool_win, tool_view) = build_tool_window_view(ViewKind::ToolWindow, cx);
        cx.update_window(tool_win, |_, window, cx| {
            tool_view.update(cx, |view, cx| {
                assert!(view.input.is_none());
                assert!(view.clipboard.editor().is_none());
                view.clipboard.set_input_value("ignored", window, cx);
                view.clipboard.focus_and_select_all(window, cx);
                assert!(!view.clipboard.has_focus(window, cx));
                assert_eq!(view.clipboard.input_value(cx), "");
                view.clipboard.clear_input(window, cx);
            });
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn search_tool_cleanup_methods_reset_sessions_and_cancel_refresh(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (_window, view) = build_tool_window_view(ViewKind::Main, cx);
        cx.update(|cx| {
            view.update(cx, |view, _| {
                view.app_history.model.session_generation = 4;
                view.app_history.model.query_generation = 9;
                view.app_history.model.session_id = Some(42);
                view.app_history.close(None);
                assert_eq!(view.app_history.model.session_generation, 5);
                assert_eq!(view.app_history.model.query_generation, 10);
                assert!(view.app_history.model.session_id.is_none());

                view.browser.model.session_id = Some(77);
                view.browser.model.loading = true;
                view.browser.close(None);
                assert!(view.browser.model.session_id.is_none());
                assert!(!view.browser.model.loading);

                view.web_list.model.invocation_id = Some("inv-1".to_owned());
                view.web_list.model.loading = true;
                view.web_list.close(None);
                assert!(view.web_list.model.invocation_id.is_none());
                assert!(!view.web_list.model.loading);

                let (tx, mut rx) = tokio::sync::oneshot::channel();
                view.tasks.model.refresh_cancel = Some(tx);
                view.tasks.stop_follow();
                assert!(view.tasks.model.refresh_cancel.is_none());
                assert!(rx.try_recv().is_ok());

                view.clipboard.model.query = "abc".to_owned();
                view.clipboard.release_workspace();
                assert!(view.clipboard.model.query.is_empty());
                assert!(view.clipboard.controls.inspector.is_none());
            });
        });
    }
}
