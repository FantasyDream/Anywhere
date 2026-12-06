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
    pub(super) fn empty(controls: Controls) -> Self {
        Self::new(None, None, controls)
    }

    pub(super) fn new(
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

    pub(super) fn create_input(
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
    pub(super) fn main_query_tool(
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
