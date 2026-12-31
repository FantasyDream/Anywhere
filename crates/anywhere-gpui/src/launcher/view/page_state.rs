use super::*;
use gpui_kit::UniformListScrollHandle;

pub(super) fn step_clamped(current: usize, len: usize, forward: bool) -> usize {
    if forward {
        current.saturating_add(1).min(len.saturating_sub(1))
    } else {
        current.saturating_sub(1)
    }
}

pub(super) fn step_wrapped(current: usize, len: usize, forward: bool) -> usize {
    if len == 0 {
        return 0;
    }
    if forward {
        (current + 1) % len
    } else if current == 0 {
        len - 1
    } else {
        current - 1
    }
}

pub(super) fn preserve_selected_id<T>(
    items: &[T],
    previous_id: Option<&str>,
    id_of: impl Fn(&T) -> &str,
) -> usize {
    previous_id
        .and_then(|id| items.iter().position(|item| id_of(item) == id))
        .unwrap_or(0)
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct PendingQueryStats {
    pub(super) created: u64,
    pub(super) cancelled: u64,
    pub(super) fired: u64,
    pub(super) dispatched: u64,
    pub(super) accepted: u64,
}

#[derive(Default)]
pub(super) struct PendingQuery {
    revision: u64,
    timer: Option<gpui_kit::Task<()>>,
    #[cfg(test)]
    pub(super) stats: PendingQueryStats,
}

impl PendingQuery {
    pub(super) fn schedule(
        &mut self,
        delay: Duration,
        cx: &mut Context<LauncherView>,
        on_fire: impl FnOnce(&mut LauncherView, u64, &mut Context<LauncherView>) + 'static,
    ) -> u64 {
        if self.timer.take().is_some() {
            #[cfg(test)]
            {
                self.stats.cancelled += 1;
            }
        }
        self.revision = self.revision.wrapping_add(1);
        let revision = self.revision;
        #[cfg(test)]
        {
            self.stats.created += 1;
        }
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |this, cx| on_fire(this, revision, cx));
        }));
        revision
    }

    pub(super) fn cancel(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        if self.timer.take().is_some() {
            #[cfg(test)]
            {
                self.stats.cancelled += 1;
            }
        }
    }

    pub(super) fn take_if_current(&mut self, revision: u64) -> bool {
        if self.revision == revision {
            self.timer = None;
            #[cfg(test)]
            {
                self.stats.fired += 1;
            }
            true
        } else {
            false
        }
    }

    #[inline]
    pub(super) fn record_dispatched(&mut self) {
        #[cfg(test)]
        {
            self.stats.dispatched += 1;
        }
    }

    #[inline]
    pub(super) fn record_accepted(&mut self) {
        #[cfg(test)]
        {
            self.stats.accepted += 1;
        }
    }
}

pub(super) struct SearchTool<Model, Controls = ()> {
    pub(super) model: Model,
    input: Option<Entity<InputState>>,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) actions_scroll: ScrollHandle,
    pub(super) pending: PendingQuery,
    pub(super) controls: Controls,
    _input_event: Option<Subscription>,
}

impl LauncherView {
    pub(in crate::launcher::view) fn defer_on_window(
        &self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let window_handle = self.window_handle;
        let view = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = window_handle.update(cx, |_, window, cx| {
                let _ = view.update(cx, |this, cx| update(this, window, cx));
            });
        });
    }

    pub(in crate::launcher::view) fn build_standalone(
        window: &mut Window,
        cx: &mut Context<Self>,
        live: Arc<LiveLauncher>,
        locale: Locale,
        kind: ViewKind,
        screen: Screen,
    ) -> Self {
        let locale = live
            .presentation_preferences()
            .map(|preferences| locale_for_language(preferences.ui_language))
            .unwrap_or(locale);
        let mut view = Self::build(
            window,
            cx,
            LauncherModel::loading(locale),
            locale,
            Some(live),
            None,
            kind,
        );
        view.screen = screen;
        view
    }

    pub(super) fn poll_tool_request<Reply: 'static>(
        &mut self,
        request: crate::host::HostRequest<Reply>,
        is_valid: impl FnOnce(&mut Self) -> bool + 'static,
        apply: impl FnOnce(&mut Self, Result<Reply, Option<String>>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let result = match request.await {
                Ok(Ok(reply)) => Ok(reply),
                Ok(Err(error)) => Err(Some(error)),
                Err(_) => Err(None),
            };
            let _ = this.update(cx, |this, cx| {
                if !is_valid(this) {
                    return;
                }
                apply(this, result, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::launcher::view) fn handle_action_menu_key(
        &mut self,
        key: &str,
        actions_scroll: &ScrollHandle,
        step: impl FnOnce(&mut Self, bool) -> usize,
        on_enter: impl FnOnce(&mut Self, &mut Context<Self>) -> bool,
        on_close: impl FnOnce(&mut Self),
        cx: &mut Context<Self>,
    ) -> crate::launcher::view::input::KeyFlow {
        match key {
            "down" | "up" => {
                let selected = step(self, key == "down");
                actions_scroll.scroll_to_item(selected);
                cx.notify();
            }
            "enter" | "return" => {
                if on_enter(self, cx) {
                    cx.notify();
                }
            }
            "escape" => {
                on_close(self);
                cx.notify();
            }
            _ => {}
        }
        crate::launcher::view::input::KeyFlow::Handled
    }

    pub(in crate::launcher::view) fn select_and_reveal(
        &mut self,
        select: impl FnOnce(&mut Self) -> usize,
        cx: &mut Context<Self>,
    ) {
        let index = select(self);
        self.reveal_result_row(index);
        cx.notify();
    }

    pub(in crate::launcher::view) fn clear_query_or_go_back(
        &mut self,
        has_query: bool,
        clear_and_requery: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if has_query {
            clear_and_requery(self, window, cx);
            cx.notify();
        } else {
            self.go_back(window, cx);
        }
    }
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
            pending: PendingQuery::default(),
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
        use crate::test_support::open_window;

        pub(super) fn build_tool_window_view(
            kind: ViewKind,
            cx: &mut gpui_kit::TestAppContext,
        ) -> (gpui_kit::AnyWindowHandle, Entity<LauncherView>) {
            cx.update(gpui_kit::init);
            open_window(
                cx,
                gpui_kit::WindowOptions {
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                move |window, cx| {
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
