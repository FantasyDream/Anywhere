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

    pub fn with_model(
        window: &mut Window,
        cx: &mut Context<Self>,
        model: LauncherModel,
        locale: Locale,
    ) -> Self {
        let view = Self::build(window, cx, model, locale, None, None, ViewKind::Main);
        view.focus_launcher_input(window, cx);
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

    pub fn live_with_hotkeys(
        window: &mut Window,
        cx: &mut Context<Self>,
        live: Arc<LiveLauncher>,
        locale: Locale,
        hotkeys: HotKeyController,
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
            Some(hotkeys),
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
        let mut settings = live
            .settings_snapshot()
            .ok()
            .map(SettingsModel::from_snapshot)
            .unwrap_or_default();
        settings.error = settings_error.clone();

        set_textarea_value(
            &self.settings_editor.controls().excluded_apps_input,
            preferences.excluded_apps.join("\n"),
            window,
            cx,
        );
        set_textarea_value(
            &self.settings_editor.controls().file_roots_input,
            readable_search_roots(&preferences.file_search_roots).join("\n"),
            window,
            cx,
        );
        set_textarea_value(
            &self.settings_editor.controls().file_exclusions_input,
            preferences.file_search_excluded_names.join("\n"),
            window,
            cx,
        );
        set_input_value(
            &self.shortcuts.controls().current_input,
            preferences.current_app_shortcut.clone(),
            window,
            cx,
        );
        set_input_value(
            &self.shortcuts.controls().universal_input,
            preferences.universal_shortcut.clone(),
            window,
            cx,
        );
        self.locale = locale;
        self.model.set_locale(locale);
        self.refresh_editor_placeholders(window, cx);
        self.preferences = preferences.clone();
        self.settings_editor.draft = preferences;
        self.settings_editor.model = settings;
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
        self.hotkey_error
            .as_ref()
            .map(|error| l10n::global_shortcut_registration_failed(self.locale, error))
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
        let mut settings = live
            .as_ref()
            .and_then(|live| live.settings_snapshot().ok())
            .map(SettingsModel::from_snapshot)
            .unwrap_or_default();
        let search_access_error = live.as_ref().and_then(|live| live.search_access_error());
        if let Some(error) = &search_access_error {
            settings.error = Some(error.clone());
        }
        let preferences = live
            .as_ref()
            .and_then(|live| live.preferences().ok())
            .unwrap_or_default();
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
        let editor_sync_guard = Rc::new(Cell::new(false));
        let shortcuts = ShortcutState::new(main, &preferences, locale, window, cx);
        let settings_editor = SettingsPage::new(main, settings, &preferences, locale, window, cx);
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
            icons: IconLoader::default(),
            object_action_generation: 0,
            object_panel: None,
            preferences,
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
            locale,
            notice: search_access_error,
            notice_kind: components::NoticeKind::Error,
            measured_notice_height: metrics::NOTICE_MIN_HEIGHT,
            search_header_layout: SearchHeaderLayout::Full,
            hud_toast: HudToastState::default(),
            preview: PreviewState::default(),
            live,
            hotkey_error: hotkeys
                .as_ref()
                .and_then(HotKeyController::registration_error)
                .map(str::to_owned),
            hotkeys,
            kind,
            tool_windows: Vec::new(),
            runtime_state,
            live_state: LiveState::default(),
            activation_prefill: ActivationPrefill::default(),
            presence: WindowPresence::default(),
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
                    this.mark_query_user_controlled();
                    let value = input.read(cx).value().to_string();
                    this.model.set_query(value);
                    if this.model.selected_row().is_some_and(|row| !row.enabled) {
                        this.set_notice(
                            l10n::this_action_unavailable(this.locale),
                            components::NoticeKind::Warning,
                        );
                    } else {
                        this.clear_notice();
                    }
                    this.request_live_update(cx);
                    cx.notify();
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
                    this.mark_query_user_controlled();
                    this.model
                        .set_query(this.content_input().read(cx).value().to_string());
                    if this.model.selected_row().is_some_and(|row| !row.enabled) {
                        this.set_notice(
                            l10n::this_action_unavailable(this.locale),
                            components::NoticeKind::Warning,
                        );
                    } else {
                        this.clear_notice();
                    }
                    this.request_live_update(cx);
                    cx.notify();
                }
            },
        );
        [
            input_subscription,
            input_edits_subscription,
            content_subscription,
        ]
    }
}
