//! Web and native tool windows own independent sessions.
use super::*;
use crate::launcher::ToolWindowView;

pub(super) struct OpenToolWindow {
    pub(super) key: String,
    pub(super) handle: AnyWindowHandle,
    pub(super) view: gpui_kit::WeakEntity<LauncherView>,
}

#[derive(Default)]
pub(super) struct ToolWindowState {
    pub(super) open: Vec<OpenToolWindow>,
    pub(super) opening: Option<String>,
}

#[derive(Clone, Debug)]
pub(super) enum ToolWindowOpenOrigin {
    PluginWorkspace {
        invocation_id: String,
        generation: u64,
        session_id: Option<anywhere_protocol::SessionId>,
        workspace_generation: u64,
    },
    TextPad {
        key: String,
        generation: u64,
        session_id: Option<anywhere_protocol::SessionId>,
    },
}

impl ToolWindowOpenOrigin {
    fn key(&self) -> &str {
        match self {
            Self::PluginWorkspace { invocation_id, .. } => invocation_id,
            Self::TextPad { key, .. } => key,
        }
    }

    fn keeps_parent_open(&self) -> bool {
        matches!(self, Self::PluginWorkspace { .. } | Self::TextPad { .. })
    }
}

impl LauncherView {
    pub(crate) fn tool_window_handles(
        &self,
    ) -> impl Iterator<Item = (AnyWindowHandle, gpui_kit::WeakEntity<Self>)> + '_ {
        self.tool_windows
            .open
            .iter()
            .map(|tool| (tool.handle, tool.view.clone()))
    }

    #[cfg(test)]
    pub(crate) fn register_tool_window_for_test(
        &mut self,
        key: impl Into<String>,
        handle: AnyWindowHandle,
        view: gpui_kit::WeakEntity<Self>,
    ) {
        self.tool_windows.open.push(OpenToolWindow {
            key: key.into(),
            handle,
            view,
        });
    }

    pub(super) fn activate_existing_tool_window(
        &mut self,
        key: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        self.tool_windows.open.retain(|tool| {
            tool.view.upgrade().is_some_and(|view| {
                let view = view.read(cx);
                view.live_state
                    .session_id
                    .zip(view.live.as_ref())
                    .is_some_and(|(id, live)| live.window_application().is_session_active(id))
            })
        });
        self.tool_windows
            .open
            .iter()
            .find(|tool| tool.key == key)
            .is_some_and(|tool| {
                tool.handle
                    .update(cx, |_, window, _| window.activate_window())
                    .is_ok()
            })
    }

    fn watch_session_access(&self, live: &LiveLauncher, native: bool, cx: &mut Context<Self>) {
        let id = live.session_id();
        let application = live.window_application();
        let weak = Arc::downgrade(&application);
        let mut updates = application.state_updates();
        cx.spawn(async move |this, cx| {
            while weak.upgrade().is_some_and(|app| app.is_session_active(id)) {
                if updates.changed().await.is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |view, cx| {
                if view.presence.presented && view.live_state.session_id == Some(id) {
                    view.prepare_hide(cx);
                    view.screen = Screen::UnsupportedTool;
                    if native {
                        view.web_surface.unsupported_tool =
                            Some(("plugin.workspace".into(), String::new()));
                    }
                    view.presence.presented = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn can_open_tool_window(&self) -> bool {
        if self.kind == ViewKind::ToolWindow
            || self.live.is_none()
            || self.tool_windows.opening.is_some()
        {
            return false;
        }
        self.screen == Screen::TextPad
    }

    pub(super) fn matches_tool_window_origin(&self, origin: &ToolWindowOpenOrigin) -> bool {
        let current = |generation, session_id| {
            self.presence.presented
                && self.live_state.generation == generation
                && self.live_state.session_id == session_id
        };
        match origin {
            ToolWindowOpenOrigin::PluginWorkspace {
                invocation_id,
                generation,
                session_id,
                workspace_generation,
            } => {
                self.screen == Screen::PluginWorkspace
                    && current(*generation, *session_id)
                    && self
                        .plugin_workspace
                        .model
                        .workspace()
                        .is_some_and(|workspace| {
                            workspace.invocation_id == *invocation_id
                                && workspace.generation == *workspace_generation
                        })
            }
            ToolWindowOpenOrigin::TextPad {
                generation,
                session_id,
                ..
            } => self.screen == Screen::TextPad && current(*generation, *session_id),
        }
    }

    fn clear_opening_if_matches(&mut self, expected_handle: &str) {
        if self.tool_windows.opening.as_deref() == Some(expected_handle) {
            self.tool_windows.opening = None;
        }
    }

    fn record_opened_tool_window(
        &mut self,
        origin: &ToolWindowOpenOrigin,
        opened: Option<OpenToolWindow>,
    ) {
        self.clear_opening_if_matches(origin.key());
        self.tool_windows.open.extend(opened);
    }

    pub(super) fn finish_open_tool_window_ok(
        &mut self,
        origin: &ToolWindowOpenOrigin,
        opened: Option<OpenToolWindow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.record_opened_tool_window(origin, opened);
        if self.matches_tool_window_origin(origin) && !origin.keeps_parent_open() {
            self.go_back(window, cx);
        }
    }

    pub(super) fn finish_open_tool_window_err(
        &mut self,
        origin: &ToolWindowOpenOrigin,
        error: String,
        cx: &mut Context<Self>,
    ) {
        self.clear_opening_if_matches(origin.key());
        if self.matches_tool_window_origin(origin) {
            self.set_notice(error, components::NoticeKind::Error);
            cx.notify();
        }
    }

    pub(in crate::launcher::view) fn spawn_tool_window(
        &mut self,
        title: String,
        origin: ToolWindowOpenOrigin,
        live: Arc<LiveLauncher>,
        locale: Locale,
        configure: impl FnOnce(&mut Self, &Arc<LiveLauncher>, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let options = crate::app::tool_window_options(title, cx);
        let parent = cx.weak_entity();
        let native = origin.keeps_parent_open();
        let close_parent_window = (!native).then_some(self.window_handle);
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            crate::platform::configure_tool_window(window);
            let launcher = cx.new(|cx| {
                let mut view = Self::build(
                    window,
                    cx,
                    LauncherModel::empty(locale),
                    locale,
                    Some(live.clone()),
                    None,
                    ViewKind::ToolWindow,
                );
                view.presence.presented = true;
                view.live_state.session_id = Some(live.session_id());
                configure(&mut view, &live, window, cx);
                view.watch_session_access(&live, native, cx);
                view
            });
            cx.new(|cx| ToolWindowView::new(launcher, parent, window, cx))
        });
        cx.spawn(async move |this, cx| match opened.await {
            Ok((handle, shell)) => {
                let _ = this.update(cx, |view, cx| {
                    let opened = OpenToolWindow {
                        key: origin.key().to_owned(),
                        handle,
                        view: shell.read(cx).launcher.downgrade(),
                    };
                    view.record_opened_tool_window(&origin, Some(opened));
                    cx.notify();
                });
                if let Some(main_window) = close_parent_window {
                    // The main launcher remains the global search entry point while the
                    // copied tool owns its document and session.
                    let _ = main_window.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |view, cx| {
                            view.finish_open_tool_window_ok(&origin, None, window, cx);
                        });
                    });
                }
            }
            Err(error) => {
                let _ = this.update(cx, |view, cx| {
                    view.finish_open_tool_window_err(&origin, error.to_string(), cx);
                });
            }
        })
        .detach();
    }

    pub(super) fn open_tool_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_open_tool_window() {
            return;
        }
        if self.screen == Screen::TextPad {
            self.open_text_pad_tool_window(window, cx);
        }
    }

    pub(super) fn open_text_pad_tool_window(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.clone() else {
            return;
        };
        let child_live = match live.standalone_tool_window() {
            Ok(child) => child,
            Err(error) => {
                self.set_notice(error.to_string(), components::NoticeKind::Error);
                cx.notify();
                return;
            }
        };
        let draft_id = self.text_pad.active_draft_id();
        let key = format!("text.pad.{draft_id}");
        if self.activate_existing_tool_window(&key, cx) {
            return;
        }
        let initial = self.text_pad.text(cx);
        let title = l10n::text_pad_title(self.locale);
        let locale = self.locale;
        let origin = ToolWindowOpenOrigin::TextPad {
            key: key.clone(),
            generation: self.live_state.generation,
            session_id: self.live_state.session_id,
        };
        self.tool_windows.opening = Some(key);
        self.spawn_tool_window(
            title,
            origin,
            child_live,
            locale,
            move |view, _, window, cx| {
                view.open_text_pad(&initial, window, cx);
                view.text_pad.focus_editor(window, cx);
            },
            cx,
        );
        cx.notify();
    }
}
