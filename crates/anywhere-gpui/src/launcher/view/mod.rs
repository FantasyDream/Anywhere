use gpui_kit::assets::IconName;
use gpui_kit::base::{InteractiveElementExt as _, Selectable as _};
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants as _},
        input::{Input, InputEditsEvent, InputEvent, InputState, Textarea, TextareaState},
        scroll::ScrollableElement as _,
        spinner::Spinner,
        switch::Switch,
        Disableable as _, Icon, Sizable as _,
    },
    div, img,
    prelude::*,
    px, AnyElement, AnyWindowHandle, ClipboardItem, Context, Div, Entity, FocusHandle,
    Focusable as _, FontWeight, IntoElement, MouseButton, ObjectFit, Render, ScrollHandle,
    SharedString, Styled, Subscription, TestSupportExt as _, Window,
};

#[cfg(feature = "legacy-webview")]
use crate::web_tool::{
    bootstrap_script, canvas_script, plain_response, reply_script, state_script, visibility_script,
    web_theme_script, WebDocumentPolicy,
};
use crate::{
    host::{
        registered_preferences, ActionShortcutBinding, ActionShortcutRoute, HostPreferences,
        HotKeyController, LiveLauncher, ShortcutCatalogAction, UiLanguage, UiTextScale, UiTheme,
    },
    l10n::{self, Locale},
    platform::{open_privacy_settings, PreviewHost, PreviewPoll, PrivacySettingsPane},
    settings::{SettingsCategory, SettingsModel},
    ui::{design_tokens::metrics, styles::AppStyle as _, theme, LAUNCHER_WIDTH},
    PRODUCT_NAME,
};

use super::{
    components, icon_cache::ApplicationIconCache, presentation::*, LauncherModel, LauncherRow,
    LauncherWorkspace, SnapshotGate,
};
use anywhere_protocol::{
    CandidateKind, ContextCaptureStatus, ContextSource, FileSearchFilter, InputMode,
};

use std::{
    cell::Cell,
    collections::HashMap,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
#[cfg(feature = "legacy-webview")]
use tokio::sync::mpsc::Receiver;
use tokio::sync::oneshot;

mod actions;
mod activation_prefill;
mod appearance;
mod application_history;
mod browser;
mod clipboard;
mod dispatch;
mod editor;
mod file_search;
mod home;
mod home_tools;
mod key_router;
mod keyboard;
mod render;
mod snapshot;
mod startup;
mod tasks;
mod text_pad;
mod web;
mod web_list;
mod window;

pub use application_history::AppHistoryPageModel;
pub use browser::{BrowserPageModel, BrowserRowAction};
pub use clipboard::{ClipboardKindFilter, ClipboardPageModel};
pub use file_search::FileSearchPageModel;
pub use tasks::TasksPageModel;
pub use web::WebPageModel;
pub use web_list::WebListPageModel;
mod candidate_row;
mod icons;
mod input;
mod live_state;
mod navigation;
mod object_panel;
mod observability;
mod page_shell;
mod page_state;
mod plugin_workspace;
use plugin_workspace::PluginWorkspacePane;
mod preview;
mod screen_routes;
mod settings;
mod state;
mod streams;
mod tool_window;
mod unsupported_tool;

pub(crate) use actions::bind_keys;
use clipboard::ClipboardControls;
use live_state::LiveState;
use page_state::SearchTool;
use state::{
    ActivationPrefill, HudToastState, IconLoader, PreviewState, ScrollHandles, SettingsPage,
    ShortcutState, WindowPresence,
};
use tasks::TasksControls;
use web::WebSurfaceState;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewKind {
    Main,
    ToolWindow,
    ClipboardShelf,
    Tasks,
}

impl ViewKind {
    fn is_auxiliary(self) -> bool {
        matches!(self, Self::ClipboardShelf | Self::Tasks)
    }
}

#[cfg(feature = "legacy-webview")]
const WEB_FRAME_BYTES: usize = 64 * 1024;
#[cfg(feature = "legacy-webview")]
const WEB_IPC_QUEUE_CAPACITY: usize = 32;
const MAX_APPLICATION_ICON_REQUESTS: usize = 4;

#[derive(Clone)]
struct ApplicationIconRequest {
    ticket: u64,
    cache_key: String,
}

#[derive(Clone, Debug)]
struct ParentWorkspace {
    input_mode: InputMode,
    input_value: String,
    content_value: String,
    launcher: LauncherWorkspace,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SettingsExitIntent {
    Close,
    Dismiss,
    Wake(InputMode),
    Quit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TextPadLeaveIntent {
    GoBack,
    DismissMainWindow,
    CloseToolWindow,
    OpenSettings(bool),
    WakeLauncher(InputMode),
    Quit,
}

#[derive(Clone, Copy, Debug)]
enum ClipboardOperationFailure {
    Copy,
    Delete,
    Settings,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ShortcutSlot {
    CurrentApp,
    Universal,
    Action,
    ContextShortcut,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ClipboardSettingsChoice {
    Retention,
    Pause,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ClipboardConfirmation {
    Clear,
    SetRetention(u32),
}

fn clipboard_confirmation_is_submittable(
    loading: bool,
    presented: Option<ClipboardConfirmation>,
    requested: ClipboardConfirmation,
) -> bool {
    !loading && presented == Some(requested)
}

#[derive(Clone, Debug)]
struct ContextShortcutDraft {
    action_id: String,
    title: String,
    shortcut: Option<String>,
    global: bool,
    routes: Vec<ActionShortcutRoute>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct KeyModifiers {
    command: bool,
    control: bool,
    shift: bool,
    alt: bool,
    modified: bool,
}

impl KeyModifiers {
    fn primary(self) -> bool {
        crate::platform::primary_modifier_only(self.command, self.control)
    }

    fn primary_only(self) -> bool {
        self.primary() && !self.alt && !self.shift
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum ScopeSelectionIntent {
    #[default]
    UserControlled,
    PendingCurrentApp,
    PendingCurrentAppNavigation,
}

fn key_modifiers(event: &gpui_kit::KeyDownEvent) -> KeyModifiers {
    KeyModifiers {
        command: event.keystroke.modifiers.platform,
        control: event.keystroke.modifiers.control,
        shift: event.keystroke.modifiers.shift,
        alt: event.keystroke.modifiers.alt,
        modified: event.keystroke.modifiers.modified(),
    }
}

fn window_size_changed(
    current: gpui_kit::Size<gpui_kit::Pixels>,
    target: gpui_kit::Size<gpui_kit::Pixels>,
) -> bool {
    (current.width.as_f32() - target.width.as_f32()).abs() > 0.5
        || (current.height.as_f32() - target.height.as_f32()).abs() > 0.5
}

fn effective_window_size(
    natural: gpui_kit::Size<gpui_kit::Pixels>,
    available: gpui_kit::Size<gpui_kit::Pixels>,
) -> gpui_kit::Size<gpui_kit::Pixels> {
    let (width, height) = crate::platform::constrained_window_extent(
        available.width.as_f32(),
        available.height.as_f32(),
        natural.width.as_f32(),
        natural.height.as_f32(),
        metrics::SPACE_LG,
    );
    gpui_kit::size(px(width), px(height))
}

fn is_scope_tab_shortcut(key: &str, modifiers: KeyModifiers) -> bool {
    key.eq_ignore_ascii_case("tab") && !modifiers.command && !modifiers.alt
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Screen {
    #[default]
    Launcher,
    FileSearch,
    Clipboard,
    ClipboardShelf,
    ApplicationHistory,
    BrowserWorkbench,
    Tasks,
    WebPackages,
    WebTool,
    WebList,
    PluginWorkspace,
    TextPad,
    UnsupportedTool,
    Settings,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RuntimeState {
    Preview,
    Starting,
    Ready,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LauncherEvent {
    RestoreLauncher,
    OpenClipboardShelf,
    OpenTasks(String),
    WebViewEscapeRequested,
    QuitRequested,
    PreferencesApplied {
        locale: Locale,
        preferences: HostPreferences,
    },
}

impl gpui_kit::EventEmitter<LauncherEvent> for LauncherView {}

/// Coordinates the GPUI workspace and delegates matching, ranking and
/// authorization to an authoritative `LauncherState` snapshot.
pub struct LauncherView {
    input: Option<Entity<InputState>>,
    content_input: Option<Entity<TextareaState>>,
    model: LauncherModel,
    file_search: FileSearchPageModel,
    clipboard: SearchTool<ClipboardPageModel, ClipboardControls>,
    app_history: SearchTool<AppHistoryPageModel>,
    browser: SearchTool<BrowserPageModel>,
    tasks: SearchTool<TasksPageModel, TasksControls>,
    web: WebPageModel,
    web_list: SearchTool<WebListPageModel>,
    web_surface: WebSurfaceState,
    plugin_workspace: plugin_workspace::PluginWorkspacePage,
    text_pad: text_pad::TextPadPage,
    icons: IconLoader,
    object_action_generation: u64,
    object_panel: Option<object_panel::ObjectPanel>,
    preferences: HostPreferences,
    home_state: crate::launcher::home_tools::HomeState,
    shortcuts: ShortcutState,
    pending_shortcut_execution: Option<ActionShortcutBinding>,
    parent_workspace: Option<ParentWorkspace>,
    input_mode: InputMode,
    scope_selection_intent: ScopeSelectionIntent,
    input_placeholder: String,
    root_navigation_open: bool,
    root_navigation_mode: InputMode,
    scrolls: ScrollHandles,
    settings_editor: SettingsPage,
    screen: Screen,
    tool_return_origin: Option<clipboard::WorkspaceReturnOrigin>,
    locale: Locale,
    notice: Option<String>,
    notice_kind: components::NoticeKind,
    measured_notice_height: f32,
    search_header_layout: SearchHeaderLayout,
    hud_toast: HudToastState,
    preview: PreviewState,
    live: Option<Arc<LiveLauncher>>,
    hotkeys: Option<HotKeyController>,
    hotkey_error: Option<String>,
    kind: ViewKind,
    tool_windows: tool_window::ToolWindowState,
    runtime_state: RuntimeState,
    live_state: LiveState,
    activation_prefill: ActivationPrefill,
    presence: WindowPresence,
    focus_transitions: Cell<u64>,
    suppress_composing_keydown: Cell<bool>,
    window_handle: AnyWindowHandle,
    surface_focus_handle: FocusHandle,
    _editor_sync_guard: Rc<Cell<bool>>,
    _input_subscriptions: Option<[Subscription; 3]>,
    _key_interceptor: Subscription,
    _window_appearance_subscription: Subscription,
    _window_display_subscription: Subscription,
}

impl LauncherView {
    pub fn set_query(&mut self, query: impl Into<String>) {
        let query = query.into();
        self.model.set_query(query);
    }

    pub fn locale(&self) -> Locale {
        self.locale
    }

    pub fn live_launcher(&self) -> Option<Arc<LiveLauncher>> {
        self.live.clone()
    }

    pub(crate) fn is_presented(&self) -> bool {
        self.presence.presented
    }

    #[cfg(test)]
    pub(crate) fn set_presented_for_test(&mut self, presented: bool) {
        self.presence.presented = presented;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SearchHeaderLayout {
    Full,
    CompactButton,
    Wrapped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LauncherEmptyAction {
    SearchAllScopes,
    SearchFiles,
}

pub fn launcher_window_size() -> gpui_kit::Size<gpui_kit::Pixels> {
    gpui_kit::size(px(LAUNCHER_WIDTH), px(metrics::PAGE_HEADER_HEIGHT))
}

fn event_handle_matches(view: &LauncherView, handle: &str) -> bool {
    view.web_surface
        .document
        .as_ref()
        .is_some_and(|document| document.handle == handle)
}

fn action_result_notice_kind(result: &anywhere_protocol::ActionResult) -> components::NoticeKind {
    if result.error.is_some() {
        components::NoticeKind::Error
    } else if result.warning.is_some() {
        components::NoticeKind::Warning
    } else if matches!(
        result.view,
        Some(anywhere_protocol::HostView::WebPlugin { .. })
    ) {
        components::NoticeKind::Info
    } else if result.succeeded() {
        components::NoticeKind::Success
    } else {
        components::NoticeKind::Error
    }
}

#[cfg(feature = "legacy-webview")]
fn accepted_web_acknowledgement_values(
    request: &serde_json::Value,
    response: &serde_json::Value,
) -> Option<String> {
    let method = request.get("method")?.as_str()?;
    if !matches!(method, "lifecycle.ready" | "state.subscribe")
        || request.get("requestId")? != response.get("requestId")?
        || response.get("error").is_some()
        || !response.get("result")?.is_object()
    {
        return None;
    }
    if method == "lifecycle.ready" {
        let result = response.get("result")?.as_object()?;
        if result.len() != 1 || !result.contains_key("value") || !result.get("value")?.is_null() {
            return None;
        }
    }
    Some(method.to_owned())
}

#[cfg(feature = "legacy-webview")]
fn web_state_version(frame: &str) -> Option<u64> {
    serde_json::from_str::<serde_json::Value>(frame)
        .ok()?
        .get("version")?
        .as_u64()
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum PreviewTarget {
    File { candidate_id: String, revision: u32 },
    Clipboard(i64),
    WebDocument(String),
}

#[derive(Clone, Debug)]
struct PreviewRequest {
    generation: u64,
    session_generation: u64,
    screen: Screen,
    target: PreviewTarget,
}

enum PreviewReservation {
    Ready(PreviewHost, u64),
    Busy,
    Stale,
}

fn preview_error_message(locale: Locale, error: &anyhow::Error) -> String {
    #[cfg(windows)]
    if let Some(error) = error.downcast_ref::<crate::platform::WindowsPreviewError>() {
        return match error {
            crate::platform::WindowsPreviewError::NotRunning => {
                l10n::windows_quick_look_unavailable(locale)
            }
            crate::platform::WindowsPreviewError::ExistingWindow => {
                l10n::windows_quick_look_existing_window(locale)
            }
        };
    }
    l10n::preview_unavailable_with(locale, &format!("{error:#}"))
}

fn privacy_pane_for_capture(
    source: ContextSource,
    status: ContextCaptureStatus,
) -> Option<PrivacySettingsPane> {
    if status != ContextCaptureStatus::PermissionDenied {
        return None;
    }
    match source {
        ContextSource::FinderSelection | ContextSource::BrowserCurrentPage => {
            Some(PrivacySettingsPane::Automation)
        }
        ContextSource::SelectedText => Some(PrivacySettingsPane::Accessibility),
        ContextSource::Clipboard => Some(PrivacySettingsPane::Clipboard),
        ContextSource::UserInput
        | ContextSource::ForegroundApplication
        | ContextSource::ApplicationContext => None,
    }
}

#[cfg(test)]
mod tests;
