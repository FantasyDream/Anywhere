//! Window construction and runtime attachment.
use super::*;

impl LauncherView {
    pub(crate) fn set_startup_error(&mut self, error: String, cx: &mut Context<Self>) {
        self.runtime_state = RuntimeState::Failed;
        self.set_notice(error, components::NoticeKind::Error);
        self.model.loading = false;
        cx.notify();
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let view = Self::build(
            window,
            cx,
            LauncherModel::preview(Locale::En),
            Locale::En,
            None,
            None,
            ViewKind::Main,
        );
        view.focus_launcher_input(window, cx);
        view.resize_window_for_screen(window, cx);
        view
    }

    pub fn starting(window: &mut Window, cx: &mut Context<Self>, locale: Locale) -> Self {
        let mut view = Self::build(
            window,
            cx,
            LauncherModel::loading(locale),
            locale,
            None,
            None,
            ViewKind::Main,
        );
        view.focus_launcher_input(window, cx);
        view.runtime_state = RuntimeState::Starting;
        view
    }

    pub fn live(
        window: &mut Window,
        cx: &mut Context<Self>,
        live: Arc<LiveLauncher>,
        locale: Locale,
    ) -> Self {
        let locale = live
            .preferences()
            .map(|preferences| locale_for_language(preferences.ui_language))
            .unwrap_or(locale);
        let view = Self::build(
            window,
            cx,
            LauncherModel::loading(locale),
            locale,
            Some(live),
            None,
            ViewKind::Main,
        );
        view.focus_launcher_input(window, cx);
        view
    }

    pub(crate) fn attach_runtime(
        &mut self,
        live: Arc<LiveLauncher>,
        hotkeys: Option<HotKeyController>,
        hotkey_error: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let preferences = live.preferences().unwrap_or_default();
        let locale = locale_for_language(preferences.ui_language);
        let settings_error = live.search_access_error();
        if self.settings_editor.initialized {
            let mut settings = live
                .settings_snapshot()
                .ok()
                .map(SettingsModel::from_snapshot)
                .unwrap_or_default();
            settings.selected = self.settings_editor.model.selected;
            settings.error = settings_error.clone();
            self.settings_editor.draft = preferences.clone();
            self.settings_editor.model = settings;
        }
        self.sync_settings_editor_inputs(&preferences, false, window, cx);
        self.locale = locale;
        self.model.set_locale(locale);
        self.refresh_editor_placeholders(window, cx);
        self.home_state.sync_loaded(preferences.home.clone());
        self.preferences = preferences;
        self.input_placeholder = l10n::search_apps_actions(locale);
        self.hotkey_error = hotkey_error;
        self.notice = settings_error.or_else(|| self.hotkey_error_message());
        self.notice_kind = components::NoticeKind::Error;
        Self::listen_web_host(&live, window, cx);
        self.live = Some(live);
        self.hotkeys = hotkeys;
        self.runtime_state = RuntimeState::Ready;
        cx.notify();
    }

    pub(crate) fn global_hotkey_action(
        &self,
        event: global_hotkey::GlobalHotKeyEvent,
    ) -> Option<crate::host::HotKeyAction> {
        self.hotkeys.as_ref()?.action_for_event(event)
    }

    pub(super) fn hotkey_error_message(&self) -> Option<String> {
        self.hotkey_error.as_ref().map(|error| {
            let cleaned = error
                .split("HotKey {")
                .next()
                .map(str::trim)
                .map(|head| head.trim_end_matches(':').trim())
                .filter(|head| !head.is_empty())
                .unwrap_or(error.as_str());
            // Only condense known conflicts after successful rollback. Preserve other diagnostics.
            if let Some((stage, reason)) = cleaned.split_once("; previous bindings restored: ") {
                if reason.starts_with("HotKey already registered") {
                    let name = match stage {
                        "register Current App shortcut" => Some(l10n::current_app(self.locale)),
                        "register Universal Search shortcut" => {
                            Some(l10n::universal_search(self.locale))
                        }
                        _ => None,
                    };
                    if let Some(name) = name {
                        return l10n::shortcut_in_use(self.locale, &name);
                    }
                }
            }
            l10n::global_shortcut_registration_failed(self.locale, cleaned)
        })
    }

    pub(super) fn registered_preferences(&self) -> HostPreferences {
        registered_preferences(&self.preferences, self.hotkeys.as_ref())
    }

    pub(super) fn build(
        window: &mut Window,
        cx: &mut Context<Self>,
        model: LauncherModel,
        locale: Locale,
        live: Option<Arc<LiveLauncher>>,
        hotkeys: Option<HotKeyController>,
        kind: ViewKind,
    ) -> Self {
        actions::bind_keys(cx);
        let auxiliary = kind.is_auxiliary();
        let main = kind == ViewKind::Main;
        if let Some(live) = live.as_ref().filter(|_| !auxiliary) {
            Self::listen_web_host(live, window, cx);
        }
        let runtime_state = if live.is_some() {
            RuntimeState::Ready
        } else {
            RuntimeState::Preview
        };
        let search_access_error = main
            .then(|| live.as_ref().and_then(|live| live.search_access_error()))
            .flatten();
        let preferences = if main {
            live.as_ref()
                .and_then(|live| live.preferences().ok())
                .unwrap_or_default()
        } else {
            live.as_ref()
                .and_then(|live| live.presentation_preferences().ok())
                .map(HostPreferences::from_presentation)
                .unwrap_or_default()
        };
        let input = main.then(|| {
            cx.new(|cx| InputState::new(window, cx).placeholder(l10n::search_apps_actions(locale)))
        });
        let content_input = main.then(|| {
            cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder(l10n::edit_captured_content(locale))
                    .auto_grow(2, 2)
            })
        });
        let clipboard = SearchTool::clipboard(kind, locale, window, cx);
        let app_history = SearchTool::history(kind, locale, window, cx);
        let browser = SearchTool::browser(kind, locale, window, cx);
        let tasks = SearchTool::tasks(kind, locale, window, cx);
        let web_list = SearchTool::web_list(kind, locale, window, cx);
        let text_pad = text_pad::TextPadPage::new(kind, locale, window, cx);
        let editor_sync_guard = Rc::new(Cell::new(false));
        let shortcuts = ShortcutState::default();
        let settings_editor = SettingsPage::empty();
        let input_subscriptions =
            input
                .as_ref()
                .zip(content_input.as_ref())
                .map(|(input, content_input)| {
                    Self::build_editor_subscriptions(input, content_input, &editor_sync_guard, cx)
                });
        let key_interceptor = Self::build_key_interceptor(cx);
        let window_appearance_subscription = {
            let this = cx.weak_entity();
            window.observe_window_appearance(move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.window_appearance_changed(window, cx);
                });
            })
        };
        let window_display_subscription = {
            let this = cx.weak_entity();
            window.observe_window_display(move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.resize_current_window(cx);
                    cx.notify();
                    window.refresh();
                });
            })
        };
        Self {
            input,
            content_input,
            model,
            file_search: FileSearchPageModel::default(),
            clipboard,
            app_history,
            browser,
            tasks,
            web: WebPageModel::default(),
            web_list,
            web_surface: WebSurfaceState::default(),
            plugin_workspace: Default::default(),
            text_pad,
            icons: IconLoader::default(),
            object_action_generation: 0,
            object_panel: None,
            preferences: preferences.clone(),
            home_state: {
                let mut state = crate::launcher::home_tools::HomeState::default();
                state.sync_loaded(preferences.home);
                state
            },
            shortcuts,
            pending_shortcut_execution: None,
            parent_workspace: None,
            input_mode: InputMode::Environment,
            scope_selection_intent: ScopeSelectionIntent::PendingCurrentApp,
            input_placeholder: l10n::search_apps_actions(locale),
            root_navigation_open: false,
            root_navigation_mode: InputMode::Environment,
            scrolls: ScrollHandles::default(),
            settings_editor,
            screen: Screen::Launcher,
            tool_return_origin: None,
            locale,
            notice: search_access_error,
            notice_kind: components::NoticeKind::Error,
            measured_notice_height: metrics::NOTICE_MIN_HEIGHT,
            search_header_layout: SearchHeaderLayout::Full,
            show_quick_indices: false,
            hud_toast: HudToastState::default(),
            preview: PreviewState::default(),
            live,
            hotkey_error: hotkeys
                .as_ref()
                .and_then(HotKeyController::registration_error)
                .map(str::to_owned),
            hotkeys,
            kind,
            tool_windows: tool_window::ToolWindowState::default(),
            runtime_state,
            live_state: LiveState::default(),
            activation_prefill: ActivationPrefill::default(),
            presence: WindowPresence {
                last_window_background: Some(crate::platform::sync_product_backdrop(
                    window,
                    Some(crate::platform::product_window_background()),
                )),
                ..WindowPresence::default()
            },
            focus_transitions: Cell::new(0),
            suppress_composing_keydown: Cell::new(false),
            window_handle: window.window_handle(),
            surface_focus_handle: cx.focus_handle(),
            _editor_sync_guard: editor_sync_guard,
            _input_subscriptions: input_subscriptions,
            _key_interceptor: key_interceptor,
            _window_appearance_subscription: window_appearance_subscription,
            _window_display_subscription: window_display_subscription,
        }
    }

    pub(super) fn build_editor_subscriptions(
        input: &Entity<InputState>,
        content_input: &Entity<TextareaState>,
        editor_sync_guard: &Rc<Cell<bool>>,
        cx: &mut Context<Self>,
    ) -> [Subscription; 3] {
        let input_sync_guard = editor_sync_guard.clone();
        let input_edits_subscription =
            cx.subscribe(input, |this: &mut Self, _, event: &InputEditsEvent, cx| {
                if this.screen != Screen::FileSearch
                    || (!this.preview.open && !this.file_search_selection_active())
                {
                    return;
                }
                let Some((restored_value, cursor)) =
                    plain_space_insertion(event, &this.model.query)
                else {
                    return;
                };
                this.file_search.space_edit = Some((restored_value, cursor));
                if crate::platform::current_key_event_is_repeat() {
                    return;
                }
                if this.preview.open {
                    this.close_preview(cx);
                } else {
                    this.request_preview(cx);
                }
            });
        let input_subscription = cx.subscribe(
            input,
            move |this: &mut Self, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    if input_sync_guard.get() {
                        return;
                    }
                    if let Some((restored_value, cursor)) = this.file_search.space_edit.take() {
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
                    if this.screen == Screen::FileSearch {
                        this.reset_file_search_browsing(cx);
                    }
                    if this.model.object_actions_active {
                        this.model.hide_object_actions();
                    }
                    this.apply_launcher_query_change(input.read(cx).value().to_string(), cx);
                }
            },
        );
        let content_sync_guard = editor_sync_guard.clone();
        let content_subscription = cx.subscribe(
            content_input,
            move |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    if content_sync_guard.get() {
                        return;
                    }
                    let value = this.content_input().read(cx).value().to_string();
                    this.apply_launcher_query_change(value, cx);
                }
            },
        );
        [
            input_subscription,
            input_edits_subscription,
            content_subscription,
        ]
    }

    fn apply_launcher_query_change(&mut self, value: String, cx: &mut Context<Self>) {
        if self.screen == Screen::Launcher {
            self.root_navigation_open = false;
            self.home_state.region = crate::launcher::home_tools::HomeRegion::SearchInput;
        }
        self.pending_shortcut_execution = None;
        self.shortcuts.cancel_resolving();
        self.model.clear_shortcut_choices();
        self.mark_query_user_controlled();
        self.model.set_query(value);
        if self.model.selected_row().is_some_and(|row| !row.enabled) {
            self.set_notice(
                l10n::this_action_unavailable(self.locale),
                components::NoticeKind::Warning,
            );
        } else {
            self.clear_notice();
        }
        self.request_live_update(cx);
        cx.notify();
    }
}
