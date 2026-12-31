use super::{LauncherView, NativePackagesState, PackageTab};
use crate::host::WebPackageReview;
use gpui_kit::Context;

use std::sync::Arc;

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
    pub unsupported_tool: Option<(String, String)>,
}

impl WebSurfaceState {
    pub(in crate::launcher::view) fn package_review_pending(&self) -> bool {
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
}
