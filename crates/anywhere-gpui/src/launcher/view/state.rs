use super::*;

#[derive(Default)]
pub(super) struct ToolListScrolls {
    pub(super) launcher: gpui_kit::UniformListScrollHandle,
    pub(super) file_search: gpui_kit::UniformListScrollHandle,
}

#[derive(Default)]
pub(super) struct ScrollHandles {
    pub(super) scope: ScrollHandle,
    pub(super) notice: ScrollHandle,
    pub(super) web_packages: ScrollHandle,
    pub(super) package_review: ScrollHandle,
    pub(super) unsupported_tool: ScrollHandle,
    pub(super) tool_lists: ToolListScrolls,
}

impl ScrollHandles {
    pub(super) fn base(handle: &gpui_kit::UniformListScrollHandle) -> ScrollHandle {
        handle.0.borrow().base_handle.clone()
    }

    pub(super) fn launcher_base(&self) -> ScrollHandle {
        Self::base(&self.tool_lists.launcher)
    }

    pub(super) fn file_search_base(&self) -> ScrollHandle {
        Self::base(&self.tool_lists.file_search)
    }
}

#[derive(Default)]
pub(super) struct IconLoader {
    pub(super) cache: ApplicationIconCache,
    pub(super) requested: HashMap<String, ApplicationIconRequest>,
    pub(super) generation: u64,
}

impl IconLoader {
    pub(super) fn trim_for_idle(&mut self) -> Vec<Arc<gpui_kit::RenderImage>> {
        self.requested.clear();
        self.cache.trim_for_idle()
    }
}

#[derive(Default)]
pub(super) struct PreviewState {
    pub(super) content: Option<super::preview_content::BuiltinPreview>,
    pub(super) active_resource_id: Option<String>,
    pub(super) scroll: ScrollHandle,
    pub(super) busy: bool,
    pub(super) generation: u64,
    pub(super) request_generation: u64,
    pub(super) open: bool,
    pub(super) load_task: Option<gpui_kit::Task<()>>,
    pub(super) selection_task: Option<gpui_kit::Task<()>>,
}

#[derive(Default)]
pub(super) struct HudToastState {
    pub(super) message: Option<String>,
    pub(super) icon: Option<IconName>,
    pub(super) kind: components::NoticeKind,
    pub(super) generation: u64,
    pub(super) task: Option<gpui_kit::Task<()>>,
}

#[derive(Default)]
pub(super) struct WindowPresence {
    pub(super) presented: bool,
    pub(super) retained_workspace: bool,
    pub(super) hidden_at: Option<Instant>,
    pub(super) retention_task: Option<gpui_kit::Task<()>>,
    pub(super) resize_pending: bool,
    pub(super) last_window_background: Option<gpui_kit::WindowBackgroundAppearance>,
    pub(super) background_updates: u64,
}

impl WindowPresence {
    pub(super) fn clear_retention(&mut self) {
        self.retention_task = None;
        self.hidden_at = None;
        self.retained_workspace = false;
    }
}

#[derive(Default)]
pub(super) struct ActivationPrefill {
    pub(super) epoch: u64,
    pub(super) enabled: bool,
    pub(super) grace_passed: bool,
    pub(super) pending: bool,
    pub(super) reconsider: bool,
    pub(super) inflight_captures: Option<Vec<anywhere_protocol::ContextCapturePresentation>>,
    pub(super) last_captures: Option<Vec<anywhere_protocol::ContextCapturePresentation>>,
    pub(super) last_allow_pending_selection: bool,
}

impl ActivationPrefill {
    pub(super) fn begin(&mut self, enabled: bool) -> u64 {
        self.cancel();
        self.enabled = enabled;
        self.epoch
    }

    pub(super) fn cancel(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.enabled = false;
        self.grace_passed = false;
        self.pending = false;
        self.reconsider = false;
        self.inflight_captures = None;
        self.last_captures = None;
        self.last_allow_pending_selection = false;
    }
}

pub(super) struct ShortcutControls {
    pub(super) action_input: Entity<InputState>,
    pub(super) context_name_input: Entity<InputState>,
    pub(super) current_input: Entity<InputState>,
    pub(super) universal_input: Entity<InputState>,
    _input_subscriptions: [Subscription; 2],
}

#[derive(Default)]
pub(super) struct ShortcutState {
    pub(super) controls: Option<Box<ShortcutControls>>,
    pub(super) catalog_generation: u64,
    pub(super) recording: Option<ShortcutSlot>,
    pub(super) pending_action: Option<ShortcutCatalogAction>,
    pub(super) pending_value: Option<String>,
    pub(super) pending_global: bool,
    pub(super) context_draft: Option<ContextShortcutDraft>,
    pub(super) catalog: Vec<ShortcutCatalogAction>,
    pub(super) catalog_loading: bool,
    pub(super) resolving: Option<String>,
    pub(super) resolving_screen: Option<Screen>,
    pub(super) resolve_generation: u64,
}

impl ShortcutState {
    pub(super) fn cancel_resolving(&mut self) {
        self.resolving = None;
        self.resolving_screen = None;
        self.resolve_generation = self.resolve_generation.wrapping_add(1);
    }
    pub(super) fn ensure_controls(
        &mut self,
        preferences: &HostPreferences,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        if self.controls.is_some() {
            return;
        }
        self.catalog_generation = self.catalog_generation.wrapping_add(1);
        let action_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(l10n::find_an_action(locale)));
        let context_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(l10n::e_gopen_terminal(locale)));
        let current_input = cx.new(|cx| {
            InputState::new(window, cx).default_value(preferences.current_app_shortcut.clone())
        });
        let universal_input = cx.new(|cx| {
            InputState::new(window, cx).default_value(preferences.universal_shortcut.clone())
        });
        let subscribe = |cx: &mut Context<LauncherView>, input: &Entity<InputState>| {
            cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
        };
        let subscriptions = [
            subscribe(cx, &action_input),
            subscribe(cx, &context_name_input),
        ];
        self.controls = Some(Box::new(ShortcutControls {
            action_input,
            context_name_input,
            current_input,
            universal_input,
            _input_subscriptions: subscriptions,
        }));
    }

    pub(super) fn unload_controls(&mut self) {
        self.catalog_generation = self.catalog_generation.wrapping_add(1);
        self.controls = None;
        self.recording = None;
        self.pending_action = None;
        self.pending_value = None;
        self.context_draft = None;
        self.catalog.clear();
        self.catalog_loading = false;
    }

    pub(super) fn controls(&self) -> &ShortcutControls {
        self.controls
            .as_deref()
            .expect("shortcuts editor requires the main window")
    }
}

pub(super) struct SettingsControls {
    pub(super) excluded_apps_input: Entity<TextareaState>,
    pub(super) file_roots_input: Entity<TextareaState>,
    pub(super) file_exclusions_input: Entity<TextareaState>,
    pub(super) history_path_input: Entity<InputState>,
    pub(super) history_filter_input: Entity<InputState>,
    pub(super) quick_add_inputs: [Entity<InputState>; 3],
    pub(super) theme_focus: [FocusHandle; 3],
    pub(super) sidebar_focus: FocusHandle,
    pub(super) action_picker_focus: FocusHandle,
    pub(super) keep_editing_focus: FocusHandle,
    pub(super) discard_focus: FocusHandle,
    pub(super) save_focus: FocusHandle,
    pub(super) confirm_cancel_focus: FocusHandle,
    pub(super) confirm_accept_focus: FocusHandle,
    pub(super) scrolls: [ScrollHandle; 7],
    pub(super) focus_handle: FocusHandle,
    _input_subscriptions: [Subscription; 4],
}

pub(super) struct SettingsPage {
    pub(super) initialized: bool,
    pub(super) lifecycle_generation: u64,
    pub(super) controls: Option<Box<SettingsControls>>,
    pub(super) model: SettingsModel,
    pub(super) draft: HostPreferences,
    pub(super) history_enabled_only: bool,
    pub(super) history_adapters_open: bool,
    pub(super) history_path_editing: Option<String>,
    pub(super) bulk_editor: Option<&'static str>,
    pub(super) action_picker_open: bool,
    pub(super) close_pending: bool,
    pub(super) exit_intent: Option<SettingsExitIntent>,
    pub(super) dismiss_on_done: bool,
    pub(super) modal_return_focus: Option<FocusHandle>,
    pub(super) save_generation: u64,
    pub(super) draft_save_queued: bool,
    pub(super) saving_instant_preferences: bool,
}

impl SettingsPage {
    pub(super) fn empty() -> Self {
        Self {
            initialized: false,
            lifecycle_generation: 0,
            controls: None,
            model: SettingsModel::default(),
            draft: HostPreferences::default(),
            history_enabled_only: false,
            history_adapters_open: false,
            history_path_editing: None,
            bulk_editor: None,
            action_picker_open: false,
            close_pending: false,
            exit_intent: None,
            dismiss_on_done: false,
            modal_return_focus: None,
            save_generation: 0,
            draft_save_queued: false,
            saving_instant_preferences: false,
        }
    }

    pub(super) fn ensure_controls(
        &mut self,
        preferences: &HostPreferences,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        if self.controls.is_none() {
            self.controls = Some(Box::new(SettingsControls::new(
                preferences,
                locale,
                window,
                cx,
            )));
            self.lifecycle_generation = self.lifecycle_generation.wrapping_add(1);
        }
        self.initialized = true;
    }

    pub(super) fn ensure_initialized(
        &mut self,
        model: SettingsModel,
        preferences: &HostPreferences,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) {
        if self.initialized {
            return;
        }
        self.model = model;
        self.draft = preferences.clone();
        self.ensure_controls(preferences, locale, window, cx);
    }

    pub(super) fn can_unload(&self) -> bool {
        !self.model.saving
            && !self.close_pending
            && !self.draft_save_queued
            && self.history_path_editing.is_none()
            && self.bulk_editor.is_none()
            && !self.action_picker_open
    }

    pub(super) fn unload_controls(&mut self) {
        self.lifecycle_generation = self.lifecycle_generation.wrapping_add(1);
        self.controls = None;
        self.initialized = false;
        self.model.error = None;
        self.modal_return_focus = None;
        self.exit_intent = None;
        self.dismiss_on_done = false;
    }

    pub(super) fn controls(&self) -> &SettingsControls {
        self.controls
            .as_deref()
            .expect("settings editor requires the main window")
    }
}

impl SettingsControls {
    fn new(
        preferences: &HostPreferences,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Self {
        let excluded_apps_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .default_value(preferences.excluded_apps.join("\n"))
                .auto_grow(2, 4)
        });
        let file_roots_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .default_value(readable_search_roots(&preferences.file_search_roots).join("\n"))
                .auto_grow(2, 4)
        });
        let file_exclusions_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .default_value(preferences.file_search_excluded_names.join("\n"))
                .auto_grow(2, 4)
        });
        let history_path_input = cx.new(|cx| InputState::new(window, cx));
        let history_filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(l10n::app_history_filter_sources(locale))
        });
        let quick_add_inputs: [Entity<InputState>; 3] = std::array::from_fn(|_| {
            cx.new(|cx| InputState::new(window, cx).placeholder(l10n::quick_add(locale)))
        });
        let mut subscribe_change = |input: &Entity<InputState>| {
            cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
        };
        let [quick_roots, quick_exclusions, quick_apps] = &quick_add_inputs;
        let input_subscriptions = [
            subscribe_change(&history_filter_input),
            subscribe_change(quick_roots),
            subscribe_change(quick_exclusions),
            subscribe_change(quick_apps),
        ];
        Self {
            excluded_apps_input,
            file_roots_input,
            file_exclusions_input,
            history_path_input,
            history_filter_input,
            quick_add_inputs,
            theme_focus: std::array::from_fn(|_| cx.focus_handle()),
            sidebar_focus: cx.focus_handle(),
            action_picker_focus: cx.focus_handle(),
            keep_editing_focus: cx.focus_handle(),
            discard_focus: cx.focus_handle(),
            save_focus: cx.focus_handle(),
            confirm_cancel_focus: cx.focus_handle(),
            confirm_accept_focus: cx.focus_handle(),
            scrolls: std::array::from_fn(|_| ScrollHandle::new()),
            focus_handle: cx.focus_handle(),
            _input_subscriptions: input_subscriptions,
        }
    }
}

pub(super) struct ClipboardThumbnail {
    pub(super) image: Arc<gpui_kit::RenderImage>,
    pub(super) dimensions: String,
}

pub(super) struct ClipboardInspector {
    pub(super) thumbnail: Option<ClipboardThumbnail>,
    pub(super) loading: bool,
    pub(super) item_id: i64,
    pub(super) revision: (u64, u64, u64),
    pub(super) text: Option<String>,
    pub(super) pages: Vec<std::ops::Range<usize>>,
    pub(super) selected_page: usize,
}

impl ClipboardInspector {
    pub(super) fn set_text(&mut self, text: Option<String>) {
        const PAGE_BYTES: usize = 8 * 1024;
        let mut start = 0;
        self.pages.clear();
        if let Some(text) = &text {
            while start < text.len() {
                let limit = text.floor_char_boundary((start + PAGE_BYTES).min(text.len()));
                let end = if limit == text.len() {
                    limit
                } else {
                    text[start..limit]
                        .rfind('\n')
                        .filter(|last_line| *last_line >= PAGE_BYTES / 2)
                        .map_or(limit, |last_line| start + last_line + 1)
                };
                self.pages.push(start..end);
                start = end;
            }
        }
        self.selected_page = 0;
        self.text = text;
    }

    pub(super) fn body(&self) -> Option<&str> {
        let text = self.text.as_deref()?;
        self.pages
            .get(self.selected_page)
            .map(|range| &text[range.clone()])
    }
}
