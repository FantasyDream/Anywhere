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
    pub(super) web_owner: Option<String>,
    pub(super) host: Option<PreviewHost>,
    pub(super) busy: bool,
    pub(super) generation: u64,
    pub(super) request_generation: u64,
    pub(super) open: bool,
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
    pub(super) recording: Option<ShortcutSlot>,
    pub(super) pending_action: Option<ShortcutCatalogAction>,
    pub(super) pending_value: Option<String>,
    pub(super) pending_global: bool,
    pub(super) context_draft: Option<ContextShortcutDraft>,
    pub(super) catalog: Vec<ShortcutCatalogAction>,
    pub(super) catalog_loading: bool,
    pub(super) resolving: Option<String>,
}

impl ShortcutState {
    pub(super) fn new(
        enabled: bool,
        preferences: &HostPreferences,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Self {
        let controls = enabled.then(|| {
            let action_input =
                cx.new(|cx| InputState::new(window, cx).placeholder(l10n::find_an_action(locale)));
            let context_name_input = cx
                .new(|cx| InputState::new(window, cx).placeholder(l10n::e_gopen_terminal(locale)));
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
            Box::new(ShortcutControls {
                action_input,
                context_name_input,
                current_input,
                universal_input,
                _input_subscriptions: subscriptions,
            })
        });
        Self {
            controls,
            ..Self::default()
        }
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
    pub(super) sidebar_focus: FocusHandle,
    pub(super) action_picker_focus: FocusHandle,
    pub(super) keep_editing_focus: FocusHandle,
    pub(super) discard_focus: FocusHandle,
    pub(super) save_focus: FocusHandle,
    pub(super) package_more_focus: FocusHandle,
    pub(super) confirm_cancel_focus: FocusHandle,
    pub(super) confirm_accept_focus: FocusHandle,
    pub(super) scrolls: [ScrollHandle; 7],
    pub(super) focus_handle: FocusHandle,
    _history_filter_subscription: Subscription,
}

pub(super) struct SettingsPage {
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
    pub(super) fn new(
        enabled: bool,
        model: SettingsModel,
        preferences: &HostPreferences,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<LauncherView>,
    ) -> Self {
        let controls =
            enabled.then(|| Box::new(SettingsControls::new(preferences, locale, window, cx)));
        Self {
            controls,
            model,
            draft: preferences.clone(),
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
        let history_filter_subscription =
            cx.subscribe(&history_filter_input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
        Self {
            excluded_apps_input,
            file_roots_input,
            file_exclusions_input,
            history_path_input,
            history_filter_input,
            quick_add_inputs: std::array::from_fn(|_| {
                cx.new(|cx| InputState::new(window, cx).placeholder(l10n::quick_add(locale)))
            }),
            sidebar_focus: cx.focus_handle(),
            action_picker_focus: cx.focus_handle(),
            keep_editing_focus: cx.focus_handle(),
            discard_focus: cx.focus_handle(),
            save_focus: cx.focus_handle(),
            package_more_focus: cx.focus_handle(),
            confirm_cancel_focus: cx.focus_handle(),
            confirm_accept_focus: cx.focus_handle(),
            scrolls: std::array::from_fn(|_| ScrollHandle::new()),
            focus_handle: cx.focus_handle(),
            _history_filter_subscription: history_filter_subscription,
        }
    }
}

pub(super) struct ClipboardInspector {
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
