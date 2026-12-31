use super::*;
use crate::host::{
    HostRequest, NativePackage, WebPackage, WebPackageOperation as PackageOperation,
};

impl LauncherView {
    pub(in crate::launcher::view) fn poll_web_packages(
        &mut self,
        receiver: HostRequest<Vec<WebPackage>>,
        cx: &mut Context<Self>,
    ) {
        self.poll_host_result(
            receiver,
            |this, result, _| {
                if this.screen == Screen::WebPackages {
                    this.apply_package_result(result);
                }
            },
            cx,
        );
    }

    pub(in crate::launcher::view) fn apply_package_result(
        &mut self,
        result: Result<Vec<WebPackage>, String>,
    ) {
        match result {
            Ok(packages) => {
                self.web
                    .refresh(packages, &mut self.web_surface.uninstall_target);
                self.clear_notice();
            }
            Err(error) => self.set_notice(error, components::NoticeKind::Error),
        }
    }

    pub(in crate::launcher::view) fn poll_native_packages(
        &mut self,
        receiver: HostRequest<Vec<NativePackage>>,
        cx: &mut Context<Self>,
    ) {
        self.poll_host_result(
            receiver,
            |this, result, _| {
                if this.screen == Screen::WebPackages {
                    this.apply_native_package_result(result);
                }
            },
            cx,
        );
    }

    pub(in crate::launcher::view) fn apply_native_package_result(
        &mut self,
        result: Result<Vec<NativePackage>, String>,
    ) {
        match result {
            Ok(packages) => {
                let native = &mut self.web_surface.native;
                native.model.refresh(packages, &mut native.uninstall_target);
                self.clear_notice();
            }
            Err(error) => self.set_notice(error, components::NoticeKind::Error),
        }
    }

    pub(in crate::launcher::view) fn switch_package_tab(
        &mut self,
        tab: PackageTab,
        cx: &mut Context<Self>,
    ) {
        if self.web_surface.package_tab == tab || self.web_surface.package_review_pending() {
            return;
        }
        self.web_surface.package_tab = tab;
        let selected = match tab {
            PackageTab::All => self.all_package_selected_index(&self.all_package_entries()),
            PackageTab::Native => self.web_surface.native.model.selected,
            PackageTab::Web => self.web.selected,
        };
        self.scrolls.web_packages.set_offset(Default::default());
        self.scrolls.web_packages.scroll_to_item(selected);
        self.web_surface.uninstall_target = None;
        self.web_surface.native.uninstall_target = None;
        if self.screen == Screen::WebPackages {
            if let Some(live) = self.live.clone() {
                match tab {
                    PackageTab::All => {
                        self.poll_web_packages(live.web_packages(), cx);
                        self.poll_native_packages(live.native_packages(), cx);
                    }
                    PackageTab::Web => self.poll_web_packages(live.web_packages(), cx),
                    PackageTab::Native => self.poll_native_packages(live.native_packages(), cx),
                }
            }
        }
        cx.notify();
    }

    pub(super) fn toggle_selected_package(&mut self, tab: PackageTab, cx: &mut Context<Self>) {
        if let Some(package) = self.selected_package(tab) {
            let operation = if package.enabled {
                PackageOperation::Disable
            } else {
                PackageOperation::Enable
            };
            self.change_package(tab, package.id.to_owned(), operation, cx);
        }
    }

    pub(crate) fn open_package_review(
        &mut self,
        path: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.screen != Screen::WebPackages || !self.presence.presented {
            if !self.open_settings(window, cx) {
                return false;
            }
            self.open_screen(Screen::WebPackages, window, cx);
        }
        self.inspect_package(path, cx);
        true
    }

    pub(in crate::launcher::view) fn open_package_manager(
        &mut self,
        tab: PackageTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen == Screen::WebPackages {
            self.switch_package_tab(tab, cx);
            return;
        }
        self.web_surface.package_tab = tab;
        self.open_screen(Screen::WebPackages, window, cx);
    }

    pub(in crate::launcher::view) fn inspect_package(
        &mut self,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        if !self.presence.presented || self.screen != Screen::WebPackages {
            return;
        }
        if self.web_surface.package_review_pending() {
            self.set_notice(
                l10n::plugin_review_pending(self.locale),
                components::NoticeKind::Warning,
            );
            cx.notify();
            return;
        }
        let Some(live) = self.live.clone() else {
            return;
        };
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.scrolls.package_review.set_offset(Default::default());
        self.web_surface.review_loading = true;
        self.web_surface.review_cancel = Some(cancel.clone());
        self.web_surface.review_generation = self.web_surface.review_generation.wrapping_add(1);
        let generation = self.web_surface.review_generation;
        let prefer_native = self.web_surface.package_tab == PackageTab::Native;
        let receiver = live.inspect_package(path, cancel, prefer_native);
        cx.notify();
        cx.spawn(async move |view, cx| {
            let mut event = receiver.await.ok();
            let _ = view.update(cx, |this, cx| {
                if this.web_surface.review_generation != generation
                    || this.screen != Screen::WebPackages
                    || !this.presence.presented
                {
                    return;
                }
                this.web_surface.review_loading = false;
                this.web_surface.review_cancel = None;
                match event.take() {
                    Some(Ok(Some(crate::host::InspectedPackage::Native(review)))) => {
                        this.web_surface.package_tab = PackageTab::Native;
                        this.web_surface.native.review = Some(review);
                        this.notice = None;
                    }
                    Some(Ok(Some(crate::host::InspectedPackage::Web(review)))) => {
                        this.web_surface.package_tab = PackageTab::Web;
                        this.web_surface.review = Some(review);
                        this.notice = None;
                    }
                    Some(Err(error)) => this.set_notice(error, components::NoticeKind::Error),
                    Some(Ok(None)) | None => {}
                }
                cx.notify();
            });
            if let Some(Ok(Some(package))) = event {
                match package {
                    crate::host::InspectedPackage::Native(review) => {
                        live.cancel_native_review(review.token);
                    }
                    crate::host::InspectedPackage::Web(review) => {
                        live.cancel_web_review(review.token);
                    }
                }
            }
        })
        .detach();
    }

    pub(in crate::launcher::view) fn retire_package_review(&mut self) -> bool {
        self.web_surface.review_generation = self.web_surface.review_generation.wrapping_add(1);
        if let Some(cancel) = self.web_surface.review_cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Release);
        }
        let checking = std::mem::take(&mut self.web_surface.review_loading);
        let web_review = self.web_surface.review.take();
        let native_review = self.web_surface.native.review.take();
        let cancelled = checking || web_review.is_some() || native_review.is_some();
        if let Some(live) = &self.live {
            if let Some(review) = web_review {
                live.cancel_web_review(review.token);
            }
            if let Some(review) = native_review {
                live.cancel_native_review(review.token);
            }
        }
        cancelled
    }

    pub(in crate::launcher::view) fn cancel_web_package_review(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.retire_package_review() {
            return false;
        }
        self.surface_focus_handle.focus(window, cx);
        cx.notify();
        true
    }

    pub(super) fn change_package(
        &mut self,
        tab: PackageTab,
        id: String,
        operation: PackageOperation,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = &self.live else { return };
        match tab {
            PackageTab::All => {}
            PackageTab::Web => {
                if let Some(package) = self.web.packages.iter().find(|p| p.id == id) {
                    self.poll_web_packages(live.change_web_package(package, operation), cx);
                }
            }
            PackageTab::Native => {
                let packages = &self.web_surface.native.model.packages;
                if let Some(package) = packages.iter().find(|p| p.id == id) {
                    self.poll_native_packages(live.change_native_package(package, operation), cx);
                }
            }
        }
    }

    pub(in crate::launcher::view) fn approve_package_review(
        &mut self,
        tab: PackageTab,
        token: String,
        cx: &mut Context<Self>,
    ) {
        let matches = match tab {
            PackageTab::All => false,
            PackageTab::Web => self
                .web_surface
                .review
                .as_ref()
                .is_some_and(|review| review.token == token),
            PackageTab::Native => self
                .web_surface
                .native
                .review
                .as_ref()
                .is_some_and(|review| review.token == token),
        };
        if !matches {
            return;
        }
        let Some(live) = self.live.clone() else {
            return;
        };
        match tab {
            PackageTab::All => return,
            PackageTab::Web => self.web_surface.review = None,
            PackageTab::Native => self.web_surface.native.review = None,
        }
        self.web_surface.review_approving = true;
        match tab {
            PackageTab::All => {}
            PackageTab::Web => self.finish_package_approval(
                live.approve_web_package(token),
                false,
                Self::apply_package_result,
                cx,
            ),
            PackageTab::Native => self.finish_package_approval(
                live.approve_native_package(token),
                true,
                |this, result| {
                    if result.is_ok() {
                        this.web_surface.package_tab = PackageTab::Native;
                    }
                    this.apply_native_package_result(result);
                },
                cx,
            ),
        }
        cx.notify();
    }

    fn finish_package_approval<T: 'static>(
        &self,
        receiver: HostRequest<T>,
        notice_on_disconnect: bool,
        apply: impl FnOnce(&mut Self, Result<T, String>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let generation = self.live_state.generation;
        cx.spawn(async move |view, cx| {
            let result = receiver.await;
            let _ = view.update(cx, |this, cx| {
                this.web_surface.review_approving = false;
                if this.live_state.generation == generation {
                    match result {
                        Ok(result) => apply(this, result),
                        Err(_) if notice_on_disconnect => this.set_notice(
                            l10n::action_failed(this.locale),
                            components::NoticeKind::Error,
                        ),
                        Err(_) => {}
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::launcher::view) fn close_uninstall_prompt(
        &mut self,
        tab: PackageTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(target) = self.web_surface.uninstall_target_mut(tab) {
            *target = None;
        }
        if self.selected_package(tab).is_some_and(|pkg| !pkg.builtin) {
            self.web_surface
                .ensure_package_focus(cx)
                .package_more_focus
                .focus(window, cx);
        } else {
            self.surface_focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    pub(in crate::launcher::view) fn confirm_uninstall(
        &mut self,
        tab: PackageTab,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.web_surface.uninstall_target(tab) != Some(id) {
            return;
        }
        self.close_uninstall_prompt(tab, window, cx);
        if self.removable_package_name(tab, id).is_some() {
            self.change_package(tab, id.to_owned(), PackageOperation::Uninstall, cx);
        }
    }

    pub(in crate::launcher::view) fn handle_package_review_key(
        &mut self,
        input: &input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Never accept an install via plain Return, including the key that opened the review.
        if input.modifiers.primary_only()
            && matches!(input.key, "enter" | "return")
            && !input.repeated
        {
            let tab = self.web_surface.package_tab;
            let token = match tab {
                PackageTab::Web => self
                    .web_surface
                    .review
                    .as_ref()
                    .map(|review| review.token.clone()),
                PackageTab::Native => self
                    .web_surface
                    .native
                    .review
                    .as_ref()
                    .map(|review| review.token.clone()),
                PackageTab::All => None,
            };
            if let Some(token) = token {
                self.approve_package_review(tab, token, cx);
            }
            return;
        }
        if input.modifiers.modified {
            return;
        }
        if input.key == "escape" && !input.repeated {
            self.cancel_web_package_review(window, cx);
            return;
        }
        let scroll = &self.scrolls.package_review;
        let top = scroll.offset().y;
        let step = px(metrics::MENU_ROW_HEIGHT * self.reading_scale());
        let page = (scroll.bounds().size.height - step).max(step);
        let bottom = -scroll.max_offset().y;
        let y = match input.key {
            "up" => top + step,
            "down" => top - step,
            "pageup" => top + page,
            "pagedown" => top - page,
            "home" => gpui_kit::Pixels::ZERO,
            "end" => bottom,
            _ => return,
        };
        scroll.set_offset(gpui_kit::point(
            gpui_kit::Pixels::ZERO,
            y.clamp(bottom, gpui_kit::Pixels::ZERO),
        ));
        cx.notify();
    }

    pub(in crate::launcher::view) fn handle_web_packages_key(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = self.web_surface.package_tab;
        match input.key {
            "escape" => self.go_back(window, cx),
            _ if self.web_surface.package_review_pending() => {}
            "tab"
                if !input.modifiers.command && !input.modifiers.control && !input.modifiers.alt =>
            {
                let tabs = [PackageTab::All, PackageTab::Native, PackageTab::Web];
                let current = tabs.iter().position(|item| *item == tab).unwrap_or(0);
                let next = crate::launcher::view::page_state::step_wrapped(
                    current,
                    tabs.len(),
                    !input.modifiers.shift,
                );
                self.switch_package_tab(tabs[next], cx);
            }
            "left" | "right" if !input.modifiers.modified => {
                let tabs = [PackageTab::All, PackageTab::Native, PackageTab::Web];
                let current = tabs.iter().position(|item| *item == tab).unwrap_or(0);
                let next = crate::launcher::view::page_state::step_wrapped(
                    current,
                    tabs.len(),
                    input.key == "right",
                );
                self.switch_package_tab(tabs[next], cx);
            }
            "down" | "up" if !input.modifiers.modified => {
                let forward = input.key == "down";
                let selected = match tab {
                    PackageTab::All => {
                        let entries = self.all_package_entries();
                        let current = self.all_package_selected_index(&entries);
                        let next = crate::launcher::view::page_state::step_wrapped(
                            current,
                            entries.len(),
                            forward,
                        );
                        if let Some((source_tab, _, row)) = entries.get(next) {
                            self.web_surface.all_selected = Some((*source_tab, row.id.to_owned()));
                        }
                        next
                    }
                    PackageTab::Web => self.web.step(forward),
                    PackageTab::Native => self.web_surface.native.model.step(forward),
                };
                self.reveal_result_row(selected);
                cx.notify();
            }
            "enter" | "return" if input.modifiers.primary_only() && !input.repeated => {
                self.open_selected_package_action(tab, window, cx);
            }
            "space" | " " if !input.modifiers.modified && !input.repeated => {
                if tab != PackageTab::All {
                    self.toggle_selected_package(tab, cx);
                }
            }
            "enter" | "return" => {
                if tab == PackageTab::All {
                    if let Some((source_tab, source_index)) = self.selected_all_package_source() {
                        match source_tab {
                            PackageTab::Native => {
                                self.web_surface.native.model.selected = source_index;
                            }
                            PackageTab::Web => {
                                self.web.selected = source_index;
                            }
                            PackageTab::All => {}
                        }
                        self.switch_package_tab(source_tab, cx);
                    }
                } else {
                    self.toggle_selected_package(tab, cx);
                }
            }
            _ => {}
        }
    }
}
