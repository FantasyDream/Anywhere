use super::*;
use crate::host::{
    NativePackageCommandRuntime, NativePackageReview, NativePackageSameVersion,
    WebPackageOperation as PackageOperation, WebPackageReview,
};
use anywhere_core::application::web_plugins::SameWebPackageVersion;

struct PackageReviewView<'a> {
    tab: PackageTab,
    token: &'a str,
    id: &'a str,
    version: &'a str,
    name: &'a str,
    digest: &'a str,
    updating: bool,
    command_count: usize,
    commands_text: String,
    runtime_summary: Option<String>,
    permissions: Vec<String>,
    added: Vec<String>,
    removed: Vec<String>,
    scope_changes: Vec<(String, String)>,
    extra_warnings: Vec<String>,
    same_version_enabled: Option<bool>,
}
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};

// Keep host DTOs and authorization separate. Borrow only the fields used by the list.
#[derive(Clone, Copy)]
pub(super) struct PackageRow<'a> {
    pub(super) id: &'a str,
    name: &'a str,
    version: &'a str,
    installation: (&'a str, &'a str),
    pub(super) enabled: bool,
    available: bool,
    pub(super) builtin: bool,
    rollback: bool,
    permission_count: usize,
    open_action_id: Option<&'a str>,
    diagnostics: &'a [String],
}

#[derive(Clone)]
struct PackageTarget {
    tab: PackageTab,
    id: String,
    source: String,
    digest: String,
}

impl PackageRow<'_> {
    fn target(&self, tab: PackageTab) -> PackageTarget {
        PackageTarget {
            tab,
            id: self.id.into(),
            source: self.installation.0.into(),
            digest: self.installation.1.into(),
        }
    }
}

impl LauncherView {
    fn package_at(&self, tab: PackageTab, index: usize) -> Option<PackageRow<'_>> {
        use super::model::PackageIdentity;
        match tab {
            PackageTab::All => None,
            PackageTab::Web => self.web.packages.get(index).map(|p| PackageRow {
                id: &p.id,
                name: &p.name,
                version: &p.version,
                installation: p.installation(),
                enabled: p.enabled,
                available: p.available,
                builtin: p.builtin,
                rollback: p.rollback,
                permission_count: p.permission_count,
                open_action_id: p.open_action_id.as_deref(),
                diagnostics: &p.diagnostics,
            }),
            PackageTab::Native => {
                self.web_surface
                    .native
                    .model
                    .packages
                    .get(index)
                    .map(|p| PackageRow {
                        id: &p.id,
                        name: &p.name,
                        version: &p.version,
                        installation: p.installation(),
                        enabled: p.enabled,
                        available: p.available,
                        builtin: p.builtin,
                        rollback: p.rollback,
                        permission_count: p.permissions.len(),
                        open_action_id: p.open_action_id.as_deref(),
                        diagnostics: &[],
                    })
            }
        }
    }

    pub(super) fn all_package_entries(&self) -> Vec<(PackageTab, usize, PackageRow<'_>)> {
        let mut entries = Vec::with_capacity(
            self.web_surface.native.model.packages.len() + self.web.packages.len(),
        );
        for index in 0..self.web_surface.native.model.packages.len() {
            if let Some(row) = self.package_at(PackageTab::Native, index) {
                entries.push((PackageTab::Native, index, row));
            }
        }
        for index in 0..self.web.packages.len() {
            if let Some(row) = self.package_at(PackageTab::Web, index) {
                entries.push((PackageTab::Web, index, row));
            }
        }
        entries
    }

    pub(in crate::launcher::view) fn package_entry_count(&self) -> usize {
        self.all_package_entries().len()
    }

    pub(super) fn all_package_selected_index(
        &self,
        entries: &[(PackageTab, usize, PackageRow<'_>)],
    ) -> usize {
        if entries.is_empty() {
            return 0;
        }
        if let Some((tab, id)) = self.web_surface.all_selected.as_ref() {
            if let Some(pos) = entries
                .iter()
                .position(|(source_tab, _, row)| source_tab == tab && row.id == id.as_str())
            {
                return pos;
            }
        }
        0
    }

    pub(super) fn selected_all_package_source(&self) -> Option<(PackageTab, usize)> {
        let entries = self.all_package_entries();
        let idx = self.all_package_selected_index(&entries);
        entries
            .get(idx)
            .map(|(tab, source_index, _)| (*tab, *source_index))
    }

    fn package_selection(&self, tab: PackageTab) -> (usize, usize) {
        match tab {
            PackageTab::All => {
                let entries = self.all_package_entries();
                (self.all_package_selected_index(&entries), entries.len())
            }
            PackageTab::Web => (self.web.selected, self.web.packages.len()),
            PackageTab::Native => {
                let model = &self.web_surface.native.model;
                (model.selected, model.packages.len())
            }
        }
    }

    pub(super) fn selected_package(&self, tab: PackageTab) -> Option<PackageRow<'_>> {
        self.package_at(tab, self.package_selection(tab).0)
    }

    pub(super) fn removable_package_name(&self, tab: PackageTab, id: &str) -> Option<&str> {
        (0..self.package_selection(tab).1)
            .filter_map(|i| self.package_at(tab, i))
            .find(|p| p.id == id && !p.builtin)
            .map(|p| p.name)
    }

    fn current_package(&self, target: &PackageTarget) -> Option<PackageRow<'_>> {
        if self.screen != Screen::WebPackages
            || self.web_surface.review.is_some()
            || self.web_surface.native.review.is_some()
        {
            return None;
        }
        let package = match self.web_surface.package_tab {
            PackageTab::All => {
                let entries = self.all_package_entries();
                let index = self.all_package_selected_index(&entries);
                let (source_tab, _, package) = entries.get(index)?;
                if *source_tab != target.tab {
                    return None;
                }
                *package
            }
            tab if tab == target.tab => self.selected_package(tab)?,
            _ => return None,
        };
        (package.id == target.id && package.installation == (&target.source, &target.digest))
            .then_some(package)
    }

    fn selected_package_open_action(&self, tab: PackageTab) -> Option<(PackageTarget, String)> {
        let (source_tab, package) = match tab {
            PackageTab::All => {
                let entries = self.all_package_entries();
                let index = self.all_package_selected_index(&entries);
                let (source_tab, _, package) = entries.get(index)?;
                (*source_tab, *package)
            }
            PackageTab::Native | PackageTab::Web => {
                let (index, _) = self.package_selection(tab);
                (tab, self.package_at(tab, index)?)
            }
        };
        if source_tab == PackageTab::All {
            return None;
        }
        let action_id = package.open_action_id?;
        Some((package.target(source_tab), action_id.to_owned()))
    }

    fn render_package_row(
        &self,
        render_tab: PackageTab,
        source_tab: PackageTab,
        row_index: usize,
        source_index: usize,
        package: &PackageRow<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.package_selection(render_tab).0 == row_index;
        let prefix = match source_tab {
            PackageTab::Web => "web",
            PackageTab::Native | PackageTab::All => "native",
        };
        let row_id = if render_tab == PackageTab::All {
            format!("all-package-{prefix}-{source_index}")
        } else {
            format!("{prefix}-package-{source_index}")
        };
        let package_id = package.id.to_owned();
        let package_name = package.name.to_owned();
        let package_available = package.available;
        let package_enabled = package.enabled;
        let package_details = if package.available {
            format!(
                "{} · {} {}",
                package.version,
                package.permission_count,
                l10n::permissions(self.locale)
            )
        } else {
            l10n::web_package_damaged(self.locale)
        };
        let scale = self.reading_scale();
        let badge_ink = |fallback: gpui_kit::Hsla| {
            if selected {
                theme::result_ink(true)
            } else {
                fallback
            }
        };
        let row = components::ListRow::new(row_id)
            .density(components::RowDensity::Comfortable)
            .text_scale(scale)
            .selected(selected)
            .aria_label(package_name.clone())
            .leading(components::row_leading_icon(IconName::Puzzle, selected))
            .title(package_name)
            .title_weight(FontWeight::MEDIUM)
            .subtitle(package_details)
            .subtitle_color(if package_available {
                theme::secondary()
            } else {
                theme::warning()
            })
            .trailing(
                div()
                    .row_centered(metrics::SPACE_XS)
                    .when(render_tab == PackageTab::All, |row| {
                        let origin = match source_tab {
                            PackageTab::Native => l10n::native_plugins(self.locale),
                            PackageTab::Web | PackageTab::All => l10n::web_tools(self.locale),
                        };
                        row.child(components::status_badge_scaled(
                            origin,
                            badge_ink(theme::secondary()),
                            IconName::Layers,
                            scale,
                        ))
                    })
                    .when(package.builtin, |row| {
                        row.child(components::status_badge_scaled(
                            l10n::built_in(self.locale),
                            badge_ink(theme::secondary()),
                            IconName::Puzzle,
                            scale,
                        ))
                    })
                    .child(components::status_badge_scaled(
                        if package_enabled {
                            l10n::enabled(self.locale)
                        } else {
                            l10n::disabled(self.locale)
                        },
                        badge_ink(if package_enabled {
                            theme::success()
                        } else {
                            theme::secondary()
                        }),
                        if package_enabled {
                            IconName::Check
                        } else {
                            IconName::Minus
                        },
                        scale,
                    )),
            );
        let row = if render_tab != PackageTab::All
            && selected
            && (package.available || package.enabled)
        {
            let toggle_label = if package.enabled {
                l10n::disable_action(self.locale)
            } else {
                l10n::enable_action(self.locale)
            };
            let target = package.target(source_tab);
            let toggle_button = components::flat_pill_button(SharedString::from(format!(
                "{prefix}-toggle-{}",
                package.id
            )))
            .small()
            .label(toggle_label)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if this
                    .current_package(&target)
                    .is_some_and(|p| p.enabled == package_enabled && (p.enabled || p.available))
                {
                    this.toggle_selected_package(source_tab, cx);
                }
            }));
            row.trailing(
                div()
                    .id(format!("{prefix}-toggle-slot-{}", package.id))
                    .test_support()
                    .pl(px(metrics::SPACE_SM))
                    .child(toggle_button),
            )
        } else {
            row
        };
        row.build()
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.web_surface.package_tab != render_tab {
                    return;
                }
                match render_tab {
                    PackageTab::All => {
                        this.web_surface.all_selected = Some((source_tab, package_id.clone()));
                    }
                    PackageTab::Web => this.web.selected = source_index,
                    PackageTab::Native => this.web_surface.native.model.selected = source_index,
                }
                cx.notify();
            }))
            .test_support()
            .into_any_element()
    }

    pub(in crate::launcher::view) fn render_web_packages(
        &mut self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.web_surface.ensure_package_focus(cx);
        let tab = self.web_surface.package_tab;
        let review = match tab {
            PackageTab::All => None,
            PackageTab::Native => self
                .web_surface
                .native
                .review
                .as_ref()
                .map(|r| self.render_package_review(self.native_review_view(r), cx)),
            PackageTab::Web => self
                .web_surface
                .review
                .as_ref()
                .map(|r| self.render_package_review(self.web_review_view(r), cx)),
        };
        let body = review
            .map(|review| review.into_any_element())
            .unwrap_or_else(|| {
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_package_manager_tabs(cx))
                    .child(self.render_package_list(tab, cx))
                    .into_any_element()
            });
        let page = self.render_page_shell(
            SharedString::from(l10n::tools(self.locale)),
            SharedString::default(),
            None,
            body,
            cx,
        );
        let confirmation = self.render_uninstall_confirmation(tab, cx);
        div()
            .id("web-packages-surface")
            .size_full()
            .relative()
            .child(page)
            .children(confirmation)
            .key_context("WebPackages")
            .track_focus(&self.surface_focus_handle)
            .into_any_element()
    }

    fn render_package_list(&self, tab: PackageTab, cx: &mut Context<Self>) -> Div {
        let all_entries = (tab == PackageTab::All).then(|| self.all_package_entries());
        let (index, len) = match &all_entries {
            Some(entries) => (self.all_package_selected_index(entries), entries.len()),
            None => self.package_selection(tab),
        };
        let native = tab == PackageTab::Native;
        let content = if len == 0 {
            self.empty_page_state(
                if native {
                    l10n::no_native_plugins_installed(self.locale)
                } else {
                    l10n::no_web_tools_installed(self.locale)
                },
                None,
            )
        } else {
            let mut list = div()
                .id(match tab {
                    PackageTab::All => "all-package-list",
                    PackageTab::Native => "native-package-list",
                    PackageTab::Web => "web-package-list",
                })
                .flex_1()
                .min_h_0()
                .stack_vertical(metrics::ROW_INSET_Y_COMPACT)
                .px(px(metrics::LIST_PADDING_X))
                .py(px(metrics::SPACE_XS))
                .track_scroll(&self.scrolls.web_packages)
                .overflow_y_scroll();
            if let Some(entries) = &all_entries {
                for (row_index, (source_tab, source_index, package)) in entries.iter().enumerate() {
                    list = list.child(self.render_package_row(
                        tab,
                        *source_tab,
                        row_index,
                        *source_index,
                        package,
                        cx,
                    ));
                }
            } else {
                for i in 0..len {
                    if let Some(package) = self.package_at(tab, i) {
                        list = list.child(self.render_package_row(tab, tab, i, i, &package, cx));
                    }
                }
            }
            list.vertical_scrollbar(&self.scrolls.web_packages)
                .into_any_element()
        };
        let selected_target = match &all_entries {
            Some(entries) => entries
                .get(index)
                .map(|(source_tab, _, row)| (*source_tab, row.target(*source_tab))),
            None => self.package_at(tab, index).map(|p| (tab, p.target(tab))),
        };
        let owned_selected = (all_entries.is_none())
            .then(|| self.package_at(tab, index))
            .flatten();
        let selected_package = all_entries
            .as_ref()
            .and_then(|entries| entries.get(index).map(|(_, _, row)| row))
            .or(owned_selected.as_ref());
        let diagnostics = selected_package
            .filter(|package| !package.diagnostics.is_empty())
            .map(|package| {
                div()
                    .id("web-package-diagnostics")
                    .test_support()
                    .flex_shrink_0()
                    .max_h(px(120.))
                    .border_t(px(metrics::DIVIDER_WIDTH))
                    .border_color(theme::divider())
                    .px(px(metrics::SPACE_MD))
                    .py(px(metrics::SPACE_SM))
                    .overflow_y_scrollbar()
                    .font_family(crate::platform::mono_font_family())
                    .text_size(px(metrics::CAPTION_SIZE))
                    .text_color(theme::secondary())
                    .child(package.diagnostics.join("\n"))
            });
        let footer = self.render_packages_footer(
            tab,
            selected_target
                .as_ref()
                .map(|(source, target)| (*source, target)),
            selected_package,
            cx,
        );
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(content)
            .children(diagnostics)
            .child(footer)
    }

    fn render_uninstall_confirmation(
        &self,
        tab: PackageTab,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let native = tab == PackageTab::Native;
        let id = self.web_surface.uninstall_target(tab)?.to_owned();
        let name = self.removable_package_name(tab, &id)?;
        let package_focus = self.web_surface.package_focus()?;
        Some(components::modal_shell_scaled(
            if native {
                "native-uninstall-confirmation"
            } else {
                "web-uninstall-confirmation"
            },
            IconName::Trash,
            theme::danger(),
            l10n::plugin_removal_title(self.locale, name),
            l10n::plugin_removal_detail(self.locale),
            None,
            div()
                .p(px(metrics::SPACE_LG))
                .flex()
                .justify_end()
                .gap(px(metrics::SPACE_SM))
                .items_center()
                .child(components::dialog_navigation_hint(
                    self.locale,
                    self.reading_scale(),
                ))
                .child(
                    Button::new(if native {
                        "native-uninstall-cancel"
                    } else {
                        "web-uninstall-cancel"
                    })
                    .secondary()
                    .track_focus(&package_focus.confirm_cancel_focus)
                    .accessibility_label(l10n::cancel(self.locale))
                    .label(l10n::cancel(self.locale))
                    .child(components::keycap_scaled("Esc", self.reading_scale()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_uninstall_prompt(tab, window, cx);
                    })),
                )
                .child(
                    Button::new(if native {
                        "native-uninstall-confirm"
                    } else {
                        "web-uninstall-confirm"
                    })
                    .danger()
                    .rounded(px(metrics::PILL_RADIUS))
                    .border(px(metrics::CONTROL_BORDER_WIDTH))
                    .border_color(theme::danger())
                    .track_focus(&package_focus.confirm_accept_focus)
                    .label(l10n::remove(self.locale))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.confirm_uninstall(tab, &id, window, cx);
                    })),
                ),
            self.reading_scale(),
        ))
    }

    fn render_package_manager_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let tab_chip = |id: &'static str, label: String, target: PackageTab| {
            components::filter_chip(id, label, self.web_surface.package_tab == target)
                .on_click(cx.listener(move |this, _, _, cx| this.switch_package_tab(target, cx)))
        };
        div()
            .id("package-manager-tabs")
            .test_support()
            .flex_none()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(metrics::SPACE_XS))
            .px(px(metrics::SPACE_MD))
            .py(px(metrics::SPACE_LG))
            .bg(theme::sidebar_surface())
            .child(tab_chip(
                "package-tab-all",
                l10n::all_packages_filter(self.locale),
                PackageTab::All,
            ))
            .child(tab_chip(
                "package-tab-native",
                l10n::native_plugins(self.locale),
                PackageTab::Native,
            ))
            .child(tab_chip(
                "package-tab-web",
                l10n::web_tools(self.locale),
                PackageTab::Web,
            ))
            .into_any_element()
    }

    fn render_packages_footer(
        &self,
        tab: PackageTab,
        selected_target: Option<(PackageTab, &PackageTarget)>,
        selected: Option<&PackageRow<'_>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let native = tab == PackageTab::Native;
        let import_label = l10n::import_package(self.locale);
        let import_id = match tab {
            PackageTab::All => "import-all-package",
            PackageTab::Native => "import-native-package",
            PackageTab::Web => "import-web-package",
        };
        let import = components::flat_pill_button(import_id)
            .small()
            .label(import_label.clone())
            .disabled(self.web_surface.review_loading || self.web_surface.review_approving)
            .on_click(cx.listener(move |this, _, window, cx| {
                let dialog = rfd::AsyncFileDialog::new()
                    .set_title(if native {
                        l10n::import_local_native_plugin(this.locale)
                    } else {
                        l10n::import_local_web_tool(this.locale)
                    })
                    .add_filter("Anywhere plugin", &["awplugin"])
                    .set_parent(window);
                cx.spawn(async move |this, cx| {
                    let Some(file) = dialog.pick_file().await else {
                        return;
                    };
                    this.update(cx, |this, cx| {
                        this.inspect_package(file.path().to_owned(), cx);
                    })
                    .ok();
                })
                .detach();
            }));
        let mut actions = div().row_centered(metrics::SPACE_XS);
        if let Some((source_tab, _)) = selected_target.filter(|_| tab == PackageTab::All) {
            actions = actions.child(
                components::flat_pill_button("manage-selected-package-tab")
                    .small()
                    .label(l10n::manage_web_tools(self.locale))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some((st, source_index)) = this.selected_all_package_source() {
                            match st {
                                PackageTab::Native => {
                                    this.web_surface.native.model.selected = source_index;
                                }
                                PackageTab::Web => {
                                    this.web.selected = source_index;
                                }
                                PackageTab::All => {}
                            }
                            this.switch_package_tab(st, cx);
                        } else {
                            this.switch_package_tab(source_tab, cx);
                        }
                    })),
            );
        }
        if let Some((target, action_id)) = self.selected_package_open_action(tab) {
            let open_label = l10n::open_approved_tool(self.locale);
            let open_shortcut = crate::platform::primary_shortcut_label("Enter");
            let open_native = target.tab == PackageTab::Native;
            actions = actions.child(
                components::flat_primary_pill_button(if open_native {
                    "open-installed-native-plugin"
                } else {
                    "open-installed-plugin"
                })
                .small()
                .accessibility_label(l10n::shortcut_hint(
                    self.locale,
                    &open_label,
                    &open_shortcut,
                ))
                .label(open_label)
                .child(
                    div()
                        .text_size(px(metrics::KEYCAP_FONT_SIZE * self.reading_scale()))
                        .child(open_shortcut),
                )
                .disabled(self.settings_dirty(cx) || self.settings_editor.model.saving)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_installed_package_action(&target, &action_id, window, cx);
                })),
            );
        }
        if let Some(package) = selected.filter(|package| tab != PackageTab::All && !package.builtin)
        {
            actions = actions.child(self.package_menu(tab, *package, cx));
        }
        components::footer_bar("web-packages-footer", import, actions).into_any_element()
    }

    pub(super) fn open_selected_package_action(
        &mut self,
        tab: PackageTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((target, action_id)) = self.selected_package_open_action(tab) {
            self.open_installed_package_action(&target, &action_id, window, cx);
        }
    }

    fn open_installed_package_action(
        &mut self,
        target: &PackageTarget,
        action_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.current_package(target).and_then(|p| p.open_action_id) != Some(action_id)
            || self.settings_dirty(cx)
            || self.settings_editor.model.saving
        {
            return;
        }
        self.retire_package_review();
        self.settings_editor.dismiss_on_done = false;
        self.screen = Screen::Launcher;
        crate::platform::configure_main_window_after_update(PRODUCT_NAME);
        self.activate_action_shortcut(
            crate::host::ActionShortcutBinding {
                action_id: action_id.to_owned(),
                title: String::new(),
                shortcut: String::new(),
                global: false,
                routes: Vec::new(),
            },
            window,
            cx,
        );
    }

    fn package_menu(
        &self,
        tab: PackageTab,
        package: PackageRow<'_>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let native = tab == PackageTab::Native;
        let target = package.target(tab);
        let rollback = package.rollback;
        let view = cx.weak_entity();
        let locale = self.locale;
        components::flat_pill_button(if native {
            "native-package-more"
        } else {
            "web-package-more"
        })
        .small()
        .when_some(self.web_surface.package_focus(), |button, focus| {
            button.track_focus(&focus.package_more_focus)
        })
        .icon(IconName::Ellipsis)
        .label(l10n::actions(locale))
        .accessibility_label(l10n::more_actions(locale))
        .tooltip(l10n::more_actions(locale))
        .dropdown_caret(true)
        .dropdown_menu(move |mut menu, _, _| {
            if rollback {
                let view = view.clone();
                let target = target.clone();
                menu = menu.item(PopupMenuItem::new(l10n::rollback(locale)).on_click(
                    move |_, _, cx| {
                        let _ = view.update(cx, |this, cx| {
                            if this
                                .current_package(&target)
                                .is_some_and(|p| !p.builtin && p.rollback)
                            {
                                this.change_package(
                                    tab,
                                    target.id.clone(),
                                    PackageOperation::Rollback,
                                    cx,
                                );
                            }
                        });
                    },
                ));
            }
            let view = view.clone();
            let target = target.clone();
            menu.item(
                PopupMenuItem::new(l10n::remove(locale)).on_click(move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        if !this.current_package(&target).is_some_and(|p| !p.builtin) {
                            return;
                        }
                        if let Some(slot) = this.web_surface.uninstall_target_mut(tab) {
                            *slot = Some(target.id.clone());
                        }
                        cx.defer_in(window, move |this, window, cx| {
                            if this.screen == Screen::WebPackages
                                && this.web_surface.package_tab == tab
                                && this.web_surface.uninstall_target(tab).is_some()
                            {
                                this.web_surface
                                    .ensure_package_focus(cx)
                                    .confirm_cancel_focus
                                    .focus(window, cx);
                            }
                        });
                        cx.notify();
                    });
                }),
            )
        })
    }

    fn web_review_view<'a>(&self, review: &'a WebPackageReview) -> PackageReviewView<'a> {
        let language = if self.locale == Locale::Zh {
            "zh"
        } else {
            "en"
        };
        let commands_text = review
            .commands
            .iter()
            .map(|command| {
                command
                    .localized_titles
                    .get(language)
                    .unwrap_or(&command.title)
                    .as_str()
            })
            .collect::<Vec<_>>()
            .join("\n");
        let runtime_summary = (review.resolver_count > 0 || review.background_action_count > 0)
            .then(|| {
                l10n::plugin_background_activity(
                    self.locale,
                    &review.resolver_count.to_string(),
                    &review.background_action_count.to_string(),
                )
            });
        use anywhere_protocol::web_plugin::WebPermission;
        let label = |value| web_permission_label(value, self.locale);
        let origins = review
            .permissions
            .iter()
            .find_map(|permission| match permission {
                WebPermission::UrlOpen { origins } => Some(origins.as_slice()),
                _ => None,
            });
        let data_to_url = origins.is_some()
            && review.permissions.iter().any(|p| {
                matches!(
                    p,
                    WebPermission::ResourcesRead {} | WebPermission::ClipboardReadText {}
                )
            });
        let any_origin = matches!(origins, Some([origin]) if origin == "*");
        let insecure_http = origins.is_some_and(|urls| {
            urls.iter().any(|url| {
                url.split_once("://")
                    .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("http"))
            })
        });
        let extra_warnings = [
            (data_to_url, l10n::plugin_data_external_risk(self.locale)),
            (any_origin, l10n::plugin_any_origin_risk(self.locale)),
            (insecure_http, l10n::plugin_http_risk(self.locale)),
        ]
        .into_iter()
        .filter_map(|(flagged, text)| flagged.then_some(text))
        .collect();
        PackageReviewView {
            tab: PackageTab::Web,
            token: &review.token,
            id: &review.id,
            version: &review.version,
            name: &review.name,
            digest: &review.digest,
            updating: review.updating,
            command_count: review.command_count,
            commands_text,
            runtime_summary,
            permissions: review.permissions.iter().map(label).collect(),
            added: review.permissions_added.iter().map(label).collect(),
            removed: review.permissions_removed.iter().map(label).collect(),
            scope_changes: review
                .permission_scopes
                .iter()
                .map(|(old, new)| (label(old), label(new)))
                .collect(),
            extra_warnings,
            same_version_enabled: review
                .same_version
                .map(|state| matches!(state, SameWebPackageVersion::Enabled)),
        }
    }

    fn native_review_view<'a>(&self, review: &'a NativePackageReview) -> PackageReviewView<'a> {
        let language = if self.locale == Locale::Zh {
            "zh"
        } else {
            "en"
        };
        let commands_text = review
            .commands
            .iter()
            .map(|command| {
                let title = command
                    .localized_titles
                    .get(language)
                    .unwrap_or(&command.title);
                let runtime = match command.runtime {
                    NativePackageCommandRuntime::Workspace => l10n::workspace(self.locale),
                    NativePackageCommandRuntime::Background => l10n::background(self.locale),
                };
                if command.accepts.is_empty() {
                    format!("{title} · {runtime}")
                } else {
                    format!("{title} · {runtime} · {}", command.accepts.join(", "))
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let runtime_summary = (review.resolver_count > 0
            || review.workspace_count > 0
            || review.background_action_count > 0)
            .then(|| {
                l10n::native_runtime_summary(
                    self.locale,
                    &review.workspace_count.to_string(),
                    &review.background_action_count.to_string(),
                    &review.resolver_count.to_string(),
                )
            });
        let label = |value: &crate::host::NativePackagePermission| {
            native_permission_label(value, self.locale)
        };
        PackageReviewView {
            tab: PackageTab::Native,
            token: &review.token,
            id: &review.id,
            version: &review.version,
            name: &review.name,
            digest: &review.digest,
            updating: review.updating,
            command_count: review.command_count,
            commands_text,
            runtime_summary,
            permissions: review.permissions.iter().map(label).collect(),
            added: review.permissions_added.iter().map(label).collect(),
            removed: review.permissions_removed.iter().map(label).collect(),
            scope_changes: review
                .permission_scopes
                .iter()
                .map(|(old, new)| (label(old), label(new)))
                .collect(),
            extra_warnings: Vec::new(),
            same_version_enabled: review
                .same_version
                .map(|state| matches!(state, NativePackageSameVersion::Enabled)),
        }
    }

    fn render_package_review(&self, review: PackageReviewView<'_>, cx: &mut Context<Self>) -> Div {
        let review_id = match review.tab {
            PackageTab::Native => "native-package-review",
            PackageTab::Web | PackageTab::All => "web-package-review",
        };
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(review_id)
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    // Keep the measured viewport separate from the scrolling permission list.
                    .child(
                        div()
                            .size_full()
                            .id("package-permissions-scroll")
                            .track_scroll(&self.scrolls.package_review)
                            .overflow_y_scroll()
                            .child(self.render_package_review_body(&review)),
                    )
                    .relative()
                    .vertical_scrollbar(&self.scrolls.package_review),
            )
            .child(self.render_package_review_footer(&review, cx))
    }

    pub(super) fn package_review_card(
        &self,
        id: &str,
        version: &str,
        name: &str,
        digest: &str,
        updating: bool,
    ) -> Div {
        let scale = self.reading_scale();
        let line = |color: gpui_kit::Hsla, text: String| {
            div().body_text_scaled(scale).text_color(color).child(text)
        };
        div()
            .w_full()
            .min_w_0()
            .p(px(metrics::SPACE_XL))
            .stack_vertical(metrics::SPACE_LG)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(metrics::SPACE_MD))
                    .pb(px(metrics::SPACE_MD))
                    .border_b(px(metrics::DIVIDER_WIDTH))
                    .border_color(theme::divider())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .stack_vertical(metrics::ROW_TEXT_GAP_COMPACT)
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(metrics::HEADING_SIZE * scale))
                                    .line_height(px(metrics::HEADING_SIZE
                                        * metrics::BODY_LINE_HEIGHT
                                        * scale))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(if updating {
                                        l10n::update_tool_review(self.locale, name)
                                    } else {
                                        l10n::install_tool_review(self.locale, name)
                                    }),
                            )
                            .child(
                                line(theme::secondary(), format!("{id} · {version}")).truncate(),
                            ),
                    )
                    .child(
                        div()
                            .id("package-content-digest")
                            .flex_none()
                            .row_centered(metrics::SPACE_XS)
                            .caption_text_scaled(scale)
                            .text_color(theme::secondary())
                            .tooltip(components::text_tooltip(format!("SHA-256\n{digest}")))
                            .child(l10n::package_content_digest(self.locale))
                            .child(
                                div()
                                    .font_family(crate::platform::mono_font_family())
                                    .child(format!(
                                        "{}…",
                                        digest.chars().take(16).collect::<String>()
                                    )),
                            ),
                    ),
            )
    }

    fn render_package_review_body(&self, review: &PackageReviewView<'_>) -> Div {
        let scale = self.reading_scale();
        let line = |color: gpui_kit::Hsla, text: String| {
            div().body_text_scaled(scale).text_color(color).child(text)
        };
        let note = |color: gpui_kit::Hsla, text: String| {
            div()
                .caption_text_scaled(scale)
                .text_color(color)
                .child(text)
        };
        let commands_section = div()
            .stack_vertical(metrics::SPACE_XS)
            .child(
                line(
                    theme::primary(),
                    l10n::plugin_command_count(self.locale, &review.command_count.to_string()),
                )
                .font_weight(FontWeight::MEDIUM),
            )
            .when(!review.commands_text.is_empty(), |card| {
                card.child(line(theme::secondary(), review.commands_text.clone()))
            })
            .when_some(review.runtime_summary.clone(), |card, summary| {
                card.child(note(theme::muted(), summary))
            });
        let notices = div()
            .pt(px(metrics::SPACE_MD))
            .border_t(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::divider())
            .stack_vertical(metrics::SPACE_XS)
            .child(note(
                theme::muted(),
                l10n::plugin_execution_boundary(self.locale),
            ))
            .when(review.updating, |element| {
                element.child(note(
                    theme::warning(),
                    l10n::this_replaces_the_installed_code_closes_its(self.locale),
                ))
            })
            .when_some(review.same_version_enabled, |element, enabled| {
                element.child(note(
                    theme::muted(),
                    if enabled {
                        l10n::plugin_version_installed(self.locale)
                    } else {
                        l10n::plugin_version_disabled(self.locale)
                    },
                ))
            })
            .child(note(
                theme::muted(),
                l10n::approval_applies_to_this_package_digest(self.locale),
            ));
        self.package_review_card(
            review.id,
            review.version,
            review.name,
            review.digest,
            review.updating,
        )
        .child(commands_section)
        .child(self.render_review_permissions(review))
        .child(notices)
    }

    fn render_package_review_footer(
        &self,
        review: &PackageReviewView<'_>,
        cx: &mut Context<Self>,
    ) -> Div {
        let tab = review.tab;
        let approve_token = review.token.to_owned();
        let approve_label = match review.same_version_enabled {
            Some(false) => l10n::approve_and_enable(self.locale),
            Some(true) => l10n::approve(self.locale),
            None => l10n::approve_and_install(self.locale),
        };
        let (cancel_id, approve_id) = match tab {
            PackageTab::Native => ("cancel-native-review", "approve-native-package"),
            PackageTab::Web | PackageTab::All => ("cancel-web-review", "approve-web-package"),
        };
        div()
            .flex_none()
            .flex()
            .flex_wrap()
            .px(px(metrics::SPACE_LG))
            .py(px(metrics::SPACE_SM))
            .border_t(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::divider())
            .items_center()
            .justify_end()
            .gap(px(metrics::SPACE_SM))
            .child(
                components::flat_pill_button(cancel_id)
                    .accessibility_label(l10n::cancel(self.locale))
                    .label(l10n::cancel(self.locale))
                    .child(components::keycap_scaled("Esc", self.reading_scale()))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.cancel_web_package_review(window, cx);
                    })),
            )
            .child(
                components::flat_primary_pill_button(approve_id)
                    .accessibility_label(approve_label.clone())
                    .label(approve_label)
                    .child(
                        div()
                            .text_size(px(metrics::KEYCAP_FONT_SIZE * self.reading_scale()))
                            .child(crate::platform::primary_shortcut_label("Enter")),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.approve_package_review(tab, approve_token.clone(), cx);
                    })),
            )
    }

    fn render_review_permissions(&self, review: &PackageReviewView<'_>) -> Div {
        let scale = self.reading_scale();
        let line = |color: gpui_kit::Hsla, text: String| {
            div().body_text_scaled(scale).text_color(color).child(text)
        };
        let mut card = div().stack_vertical(metrics::SPACE_XS).child(
            line(theme::primary(), l10n::requested_access(self.locale))
                .font_weight(FontWeight::MEDIUM),
        );
        if review.permissions.is_empty() {
            card = card.child(line(
                theme::secondary(),
                l10n::no_host_permissions(self.locale),
            ));
        } else {
            for permission in &review.permissions {
                card = card.child(line(theme::secondary(), format!("• {permission}")));
            }
        }
        if review.updating {
            card = card
                .when(!review.added.is_empty(), |card| {
                    card.child(line(
                        theme::warning(),
                        l10n::plugin_added_grants(self.locale, &review.added.join("\n")),
                    ))
                })
                .when(!review.removed.is_empty(), |card| {
                    card.child(line(
                        theme::secondary(),
                        l10n::plugin_removed_grants(self.locale, &review.removed.join("\n")),
                    ))
                })
                .children(review.scope_changes.iter().map(|(old, new)| {
                    line(
                        theme::warning(),
                        l10n::plugin_scope_changed(self.locale, old, new),
                    )
                }));
        }
        for warning in &review.extra_warnings {
            card = card.child(line(theme::warning(), warning.clone()));
        }
        card
    }
}
