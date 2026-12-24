#[cfg(feature = "legacy-webview")]
use super::{components, visibility_script, LauncherView, NativePackagesState, PackageTab, Screen};
#[cfg(not(feature = "legacy-webview"))]
use super::{components, LauncherView, NativePackagesState, PackageTab, Screen};
use crate::host::{HostRequest, WebDocument, WebPackageReview};
use crate::l10n;
use gpui_kit::Context;
#[cfg(feature = "legacy-webview")]
use gpui_kit::Entity;
#[cfg(feature = "legacy-webview")]
use gpui_webview::WebView;
use std::sync::Arc;
#[cfg(feature = "legacy-webview")]
use std::sync::Mutex;

#[cfg(feature = "legacy-webview")]
pub(in crate::launcher::view) struct WebIpcRequest {
    pub handle: String,
    pub origin: String,
    pub frame: String,
}

#[cfg(feature = "legacy-webview")]
pub(in crate::launcher::view) struct ActiveWebBinding {
    pub handle: String,
    pub origin: String,
}

pub(in crate::launcher::view) struct WebPackageFocus {
    pub package_more_focus: gpui_kit::FocusHandle,
    pub confirm_cancel_focus: gpui_kit::FocusHandle,
    pub confirm_accept_focus: gpui_kit::FocusHandle,
}

impl WebPackageFocus {
    fn new(cx: &mut Context<LauncherView>) -> Self {
        Self {
            package_more_focus: cx.focus_handle(),
            confirm_cancel_focus: cx.focus_handle(),
            confirm_accept_focus: cx.focus_handle(),
        }
    }
}

#[derive(Default)]
pub(in crate::launcher::view) struct WebSurfaceState {
    pub opaque_canvas: bool,
    pub package_tab: PackageTab,
    pub all_selected: Option<(PackageTab, String)>,
    pub native: NativePackagesState,
    pub(in crate::launcher::view) package_focus: Option<Box<WebPackageFocus>>,
    pub(in crate::launcher::view) interaction:
        Option<anywhere_core::application::web_plugins::HostInteraction>,
    pub(in crate::launcher::view) interaction_expanded: bool,
    pub(in crate::launcher::view) interaction_generation: u64,
    pub(in crate::launcher::view) interaction_focus: Option<gpui_kit::FocusHandle>,
    pub(in crate::launcher::view) interaction_cancel_focus: Option<gpui_kit::FocusHandle>,
    pub(in crate::launcher::view) interaction_confirm_focus: Option<gpui_kit::FocusHandle>,
    pub review: Option<WebPackageReview>,
    pub review_generation: u64,
    pub review_loading: bool,
    pub review_approving: bool,
    pub review_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub uninstall_target: Option<String>,
    pub invocation_id: Option<String>,
    pub document: Option<WebDocument>,
    #[cfg(feature = "legacy-webview")]
    pub view: Option<Entity<WebView>>,
    pub ready: bool,
    pub error: Option<String>,
    pub actions_open: bool,
    pub actions_replace_body: bool,
    pub action_selected: usize,
    pub state_handle: Option<String>,
    pub state_version: u64,
    #[cfg(feature = "legacy-webview")]
    pub binding: Option<Arc<Mutex<ActiveWebBinding>>>,
    pub resume_generation: u64,
    pub resume_busy: bool,
    pub needs_resume: bool,
    pub open_generation: u64,
    pub opening: bool,
    pub unsupported_tool: Option<(String, String)>,
}

impl WebSurfaceState {
    pub(super) fn package_review_pending(&self) -> bool {
        self.review_loading
            || self.review_approving
            || self.review.is_some()
            || self.native.review.is_some()
    }

    pub(super) fn uninstall_target(&self, tab: PackageTab) -> Option<&str> {
        match tab {
            PackageTab::All => None,
            PackageTab::Web => self.uninstall_target.as_deref(),
            PackageTab::Native => self.native.uninstall_target.as_deref(),
        }
    }

    pub(super) fn uninstall_target_mut(&mut self, tab: PackageTab) -> Option<&mut Option<String>> {
        match tab {
            PackageTab::All => None,
            PackageTab::Web => Some(&mut self.uninstall_target),
            PackageTab::Native => Some(&mut self.native.uninstall_target),
        }
    }

    pub(in crate::launcher::view) fn ensure_package_focus(
        &mut self,
        cx: &mut Context<LauncherView>,
    ) -> &WebPackageFocus {
        self.package_focus
            .get_or_insert_with(|| Box::new(WebPackageFocus::new(cx)))
    }

    pub(in crate::launcher::view) fn package_focus(&self) -> Option<&WebPackageFocus> {
        self.package_focus.as_deref()
    }

    pub(in crate::launcher::view) fn has_web_view(&self) -> bool {
        #[cfg(feature = "legacy-webview")]
        {
            self.view.is_some()
        }
        #[cfg(not(feature = "legacy-webview"))]
        {
            false
        }
    }

    pub(in crate::launcher::view) fn retire_document(&mut self) {
        self.document = None;
        #[cfg(feature = "legacy-webview")]
        {
            self.view = None;
        }
        self.ready = false;
        self.error = None;
        self.invocation_id = None;
        self.actions_open = false;
        self.actions_replace_body = false;
        self.action_selected = 0;
        self.state_handle = None;
        self.state_version = 0;
        #[cfg(feature = "legacy-webview")]
        {
            self.binding = None;
        }
        self.resume_generation = self.resume_generation.wrapping_add(1);
        self.resume_busy = false;
        self.needs_resume = false;
        self.open_generation = self.open_generation.wrapping_add(1);
        self.opening = false;
    }
}

impl LauncherView {
    fn install_web_document(&mut self, document: WebDocument, cx: &mut Context<Self>) {
        if let (Some(previous), Some(live)) =
            (self.web_surface.document.as_ref(), self.live.as_ref())
        {
            if previous.handle != document.handle {
                live.close_web_document(previous.handle.clone());
            }
        }
        #[cfg(feature = "legacy-webview")]
        if let Some(view) = self.web_surface.view.take() {
            let _ = view
                .read(cx)
                .raw()
                .evaluate_script(&visibility_script(false));
        }
        #[cfg(not(feature = "legacy-webview"))]
        let _ = cx;
        self.web_surface.ready = false;
        self.web_surface.error = None;
        self.web_surface.state_handle = None;
        self.web_surface.state_version = 0;
        self.web_surface.document = Some(document);
        self.clear_notice();
    }

    pub(in crate::launcher::view) fn poll_web_document(
        &mut self,
        receiver: HostRequest<WebDocument>,
        cx: &mut Context<Self>,
    ) {
        self.web_surface.open_generation = self.web_surface.open_generation.wrapping_add(1);
        self.web_surface.opening = true;
        self.web_surface.needs_resume = false;
        let request_id = self.web_surface.open_generation;
        let invocation_id = self.web_surface.invocation_id.clone();
        let live = self.live.clone();
        cx.spawn(async move |this, cx| {
            let mut event = receiver.await.ok();
            let _ = this.update(cx, |this, cx| {
                if request_id != this.web_surface.open_generation
                    || this.screen != Screen::WebTool
                    || this.web_surface.invocation_id != invocation_id
                    || (!this.presence.presented && !this.presence.retained_workspace)
                {
                    return;
                }
                this.web_surface.opening = false;
                match event.take() {
                    Some(Ok(document)) => {
                        this.install_web_document(document, cx);
                    }
                    Some(Err(error)) => this.web_surface.error = Some(error),
                    None => this.web_surface.error = Some(crate::l10n::action_failed(this.locale)),
                }
                // Core binds only while the session is interactive. A bind
                // delivered after hide therefore carries a revoked epoch;
                // retain its metadata and resume before mounting or IPC.
                this.resume_web_surface_if_needed(cx);
                cx.notify();
            });
            // Also release an undisplayed binding if the view itself was dropped.
            if let (Some(Ok(document)), Some(live)) = (event, live) {
                live.close_web_document(document.handle);
            }
        })
        .detach();
    }

    pub(in crate::launcher::view) fn poll_web_resume(
        &mut self,
        receiver: HostRequest<WebDocument>,
        previous_handle: String,
        cx: &mut Context<Self>,
    ) {
        self.web_surface.resume_generation = self.web_surface.resume_generation.wrapping_add(1);
        let generation = self.web_surface.resume_generation;
        self.web_surface.resume_busy = true;
        self.web_surface.needs_resume = false;
        let live = self.live.clone();
        cx.spawn(async move |this, cx| {
            let mut event = receiver.await.ok();
            let _ = this.update(cx, |this, cx| {
                if generation != this.web_surface.resume_generation
                    || this.screen != Screen::WebTool
                    || this
                        .web_surface
                        .document
                        .as_ref()
                        .map(|document| document.handle.as_str())
                        != Some(previous_handle.as_str())
                {
                    return;
                }
                this.web_surface.resume_busy = false;
                match event.take() {
                    Some(Ok(document)) => {
                        #[cfg(feature = "legacy-webview")]
                        if let Some(binding) = &this.web_surface.binding {
                            if let Ok(mut binding) = binding.lock() {
                                binding.handle = document.handle.clone();
                                binding.origin = document.origin.clone();
                            }
                        }
                        this.web_surface.document = Some(document);
                        this.web_surface.ready = false;
                        this.web_surface.error = None;
                        this.web_surface.state_handle = None;
                        this.web_surface.state_version = 0;
                        if this.presence.presented && !this.web_surface.needs_resume {
                            this.sync_web_view_visibility(cx);
                            #[cfg(feature = "legacy-webview")]
                            let _ = this.evaluate_web_script(&visibility_script(true), cx);
                        }
                    }
                    Some(Err(error)) => {
                        this.web_surface.error = Some(error.clone());
                        this.set_notice(error, components::NoticeKind::Error);
                    }
                    None => this.web_surface.error = Some(l10n::action_failed(this.locale)),
                }
                this.resume_web_surface_if_needed(cx);
                cx.notify();
            });
            if let (Some(Ok(document)), Some(live)) = (event, live) {
                live.close_web_document(document.handle);
            }
        })
        .detach();
    }

    pub(in crate::launcher::view) fn resume_web_surface_if_needed(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.screen != Screen::WebTool
            || !self.presence.presented
            || !self.web_surface.needs_resume
            || self.web_surface.opening
            || self.web_surface.resume_busy
        {
            return;
        }
        if self.web_surface.document.is_some() {
            self.resume_retained_web(cx);
        } else {
            self.reload_web_tool(cx);
        }
    }
}
