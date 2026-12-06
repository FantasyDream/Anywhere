use super::*;
use crate::host::WebPackageOperation;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};

impl LauncherView {
    fn render_web_package_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let package = &self.web.packages[index];
        let selected = self.web.selected == index;
        let package_id = package.id.clone();
        let package_name = package.name.clone();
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
        let row = components::ListRow::new(format!("web-package-{index}"))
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
                    .flex()
                    .items_center()
                    .gap(px(metrics::SPACE_XS))
                    .when(package.builtin, |row| {
                        row.child(components::status_badge_scaled(
                            l10n::built_in(self.locale),
                            badge_ink(theme::secondary()),
                            IconName::Puzzle,
                            scale,
                        ))
                    })
                    .when(!selected, |row| {
                        row.child(components::status_badge_scaled(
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
                        ))
                    }),
            );
        let row = if selected && (package_available || package_enabled) {
            let slot_id = format!("web-toggle-slot-{package_id}");
            let toggle_label = if package_enabled {
                l10n::disable_action(self.locale)
            } else {
                l10n::enable_action(self.locale)
            };
            let toggle_id = SharedString::from(format!("web-toggle-{package_id}"));
            let operation = if package_enabled {
                WebPackageOperation::Disable
            } else {
                WebPackageOperation::Enable
            };
            let toggle_button =
                components::row_action_button_scaled(toggle_id, toggle_label.clone(), scale)
                    .test_support()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.change_web_package_operation(package_id.clone(), operation, cx);
                    }))
                    .child(toggle_label);
            row.trailing(
                div()
                    .id(slot_id)
                    .test_support()
                    .pl(px(metrics::SPACE_SM))
                    .child(toggle_button),
            )
        } else {
            row
        };
        row.build()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.web.selected = index;
                cx.notify();
            }))
            .test_support()
            .into_any_element()
    }

    pub(in crate::launcher::view) fn render_web_packages(
        &mut self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = if let Some(review) = &self.web_surface.review {
            self.render_web_package_review(review, cx)
        } else {
            self.render_web_package_list(cx)
        };
        let page = self.render_page_shell(
            SharedString::from(l10n::web_tools(self.locale)),
            SharedString::default(),
            None,
            body.into_any_element(),
            cx,
        );
        let confirmation = self.render_uninstall_confirmation(cx);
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

    fn render_web_package_list(&self, cx: &mut Context<Self>) -> Div {
        let content = if self.web.packages.is_empty() {
            self.empty_page_state(l10n::no_web_tools_installed(self.locale), None)
        } else {
            let mut list = div()
                .id("web-package-list")
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .gap(px(metrics::ROW_INSET_Y_COMPACT))
                .px(px(metrics::LIST_PADDING_X))
                .py(px(metrics::SPACE_XS))
                .track_scroll(&self.scrolls.web_packages)
                .overflow_y_scroll();
            for index in 0..self.web.packages.len() {
                list = list.child(self.render_web_package_row(index, cx));
            }
            list.vertical_scrollbar(&self.scrolls.web_packages)
                .into_any_element()
        };
        let selected = self.web.packages.get(self.web.selected).cloned();
        let diagnostics = selected
            .as_ref()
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
                    .font_family(fonts::FONT_MONO)
                    .text_size(px(metrics::CAPTION_SIZE))
                    .text_color(theme::secondary())
                    .child(package.diagnostics.join("\n"))
            });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(content)
            .children(diagnostics)
            .child(self.render_web_packages_footer(selected, cx))
    }

    fn render_uninstall_confirmation(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let id = self.web_surface.uninstall_target.as_deref()?;
        let package = self
            .web
            .packages
            .iter()
            .find(|package| package.id == id && !package.builtin)?;
        let id = package.id.clone();
        Some(components::modal_shell(
            "web-uninstall-confirmation",
            IconName::Trash,
            theme::danger(),
            l10n::plugin_removal_title(self.locale, &package.name),
            l10n::plugin_removal_detail(self.locale),
            None,
            div()
                .p(px(metrics::SPACE_LG))
                .flex()
                .justify_end()
                .gap(px(metrics::SPACE_SM))
                .child(
                    Button::new("web-uninstall-cancel")
                        .secondary()
                        .track_focus(&self.settings_editor.controls().confirm_cancel_focus)
                        .label(l10n::cancel(self.locale))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_web_uninstall_prompt(window, cx);
                        })),
                )
                .child(
                    Button::new("web-uninstall-confirm")
                        .danger()
                        .track_focus(&self.settings_editor.controls().confirm_accept_focus)
                        .label(l10n::remove(self.locale))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.confirm_web_uninstall(&id, window, cx);
                        })),
                ),
        ))
    }

    fn selected_managed_package(&self, id: &str) -> Option<&crate::host::WebPackage> {
        self.web.packages.get(self.web.selected).filter(|p| {
            self.screen == Screen::WebPackages
                && self.web_surface.review.is_none()
                && !p.builtin
                && p.id == id
        })
    }

    fn render_web_packages_footer(
        &self,
        selected: Option<crate::host::WebPackage>,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .px(px(metrics::SPACE_MD))
            .py(px(metrics::SPACE_SM))
            .border_t(px(0.5))
            .border_color(theme::divider())
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_SM))
            .child(
                Button::new("import-web-package")
                    .secondary()
                    .label(l10n::import_package(self.locale))
                    .disabled(self.web_surface.review_loading || self.web_surface.review_approving)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let dialog = rfd::AsyncFileDialog::new()
                            .set_title(l10n::import_local_web_tool(this.locale))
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
                    })),
            )
            .child(div().flex_1())
            .when_some(
                selected
                    .as_ref()
                    .and_then(|package| package.open_action_id.clone()),
                |row, action_id| {
                    row.child(
                        Button::new("open-installed-plugin")
                            .secondary()
                            .label(l10n::open_approved_tool(self.locale))
                            .disabled(self.settings_dirty(cx) || self.settings_editor.model.saving)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if this.settings_dirty(cx) || this.settings_editor.model.saving {
                                    return;
                                }
                                this.retire_package_review();
                                this.settings_editor.dismiss_on_done = false;
                                this.screen = Screen::Launcher;
                                crate::platform::configure_main_window_after_update(PRODUCT_NAME);
                                this.activate_action_shortcut(
                                    crate::host::ActionShortcutBinding {
                                        action_id: action_id.clone(),
                                        title: String::new(),
                                        shortcut: String::new(),
                                        global: false,
                                        routes: Vec::new(),
                                    },
                                    window,
                                    cx,
                                );
                            })),
                    )
                },
            )
            .children(selected.filter(|package| !package.builtin).map(|package| {
                let view = cx.weak_entity();
                let locale = self.locale;
                Button::new("web-package-more")
                    .track_focus(&self.settings_editor.controls().package_more_focus)
                    .ghost()
                    .label(l10n::more_actions(locale))
                    .dropdown_caret(true)
                    .dropdown_menu(move |mut menu, _, _| {
                        if package.rollback {
                            let view = view.clone();
                            let id = package.id.clone();
                            menu = menu.item(PopupMenuItem::new(l10n::rollback(locale)).on_click(
                                move |_, _, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        if this
                                            .selected_managed_package(&id)
                                            .is_some_and(|p| p.rollback)
                                        {
                                            this.change_web_package_operation(
                                                id.clone(),
                                                WebPackageOperation::Rollback,
                                                cx,
                                            );
                                        }
                                    });
                                },
                            ));
                        }
                        let view = view.clone();
                        let id = package.id.clone();
                        menu.item(PopupMenuItem::new(l10n::remove(locale)).on_click(
                            move |_, window, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    if this.selected_managed_package(&id).is_none() {
                                        return;
                                    }
                                    this.web_surface.uninstall_target = Some(id.clone());
                                    cx.defer_in(window, |this, window, cx| {
                                        if this.screen == Screen::WebPackages
                                            && this.web_surface.uninstall_target.is_some()
                                        {
                                            this.settings_editor
                                                .controls()
                                                .confirm_cancel_focus
                                                .focus(window, cx);
                                        }
                                    });
                                    cx.notify();
                                });
                            },
                        ))
                    })
            }))
    }

    fn render_web_package_review(
        &self,
        review: &crate::host::WebPackageReview,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("web-package-review")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .size_full()
                            .overflow_y_scrollbar()
                            .child(self.render_web_review_body(review)),
                    ),
            )
            .child(self.render_web_review_footer(review, cx))
    }

    fn render_web_review_body(&self, review: &crate::host::WebPackageReview) -> Div {
        use anywhere_core::application::web_plugins::SameWebPackageVersion;

        let language = if self.locale == Locale::Zh {
            "zh"
        } else {
            "en"
        };
        let commands = review
            .details
            .commands
            .iter()
            .map(|(title, localized)| localized.get(language).unwrap_or(title).as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let scale = self.reading_scale();
        div()
            .w_full()
            .min_w(px(0.))
            .p(px(metrics::SPACE_LG))
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_MD))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(metrics::SPACE_MD))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(metrics::HEADING_SIZE * scale))
                                    .line_height(px(metrics::HEADING_SIZE
                                        * metrics::BODY_LINE_HEIGHT
                                        * scale))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(if review.updating {
                                        l10n::update_tool_review(self.locale, &review.name)
                                    } else {
                                        l10n::install_tool_review(self.locale, &review.name)
                                    }),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .body_text_scaled(scale)
                                    .text_color(theme::secondary())
                                    .child(format!("{} · {}", review.id, review.version)),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px(px(metrics::SPACE_SM))
                            .py(px(2.))
                            .rounded(px(5.0))
                            .font_family(fonts::FONT_MONO)
                            .body_text_scaled(scale)
                            .text_color(theme::secondary())
                            .child(review.digest.chars().take(16).collect::<String>()),
                    ),
            )
            .child(
                div()
                    .text_color(theme::primary())
                    .body_text_scaled(scale)
                    .child(l10n::plugin_command_count(
                        self.locale,
                        &review.details.command_count.to_string(),
                    )),
            )
            .when(!commands.is_empty(), |card| {
                card.child(
                    div()
                        .body_text_scaled(scale)
                        .text_color(theme::secondary())
                        .child(commands),
                )
            })
            .when(
                review.details.resolver_count > 0 || review.details.background_actions > 0,
                |card| {
                    card.child(
                        div()
                            .body_text_scaled(scale)
                            .text_color(theme::secondary())
                            .child(l10n::plugin_background_activity(
                                self.locale,
                                &review.details.resolver_count.to_string(),
                                &review.details.background_actions.to_string(),
                            )),
                    )
                },
            )
            .child(self.render_review_permissions(review))
            .child(
                div()
                    .body_text_scaled(scale)
                    .text_color(theme::secondary())
                    .child(l10n::plugin_execution_boundary(self.locale)),
            )
            .when(review.updating, |element| {
                element.child(
                    div()
                        .body_text_scaled(scale)
                        .text_color(theme::warning())
                        .child(l10n::this_replaces_the_installed_code_closes_its(
                            self.locale,
                        )),
                )
            })
            .when_some(review.same_version, |element, installed| {
                element.child(
                    div()
                        .body_text_scaled(scale)
                        .text_color(theme::secondary())
                        .child(match installed {
                            SameWebPackageVersion::Enabled => {
                                l10n::plugin_version_installed(self.locale)
                            }
                            SameWebPackageVersion::Disabled => {
                                l10n::plugin_version_disabled(self.locale)
                            }
                        }),
                )
            })
            .child(
                div()
                    .body_text_scaled(scale)
                    .text_color(theme::secondary())
                    .child(l10n::approval_applies_to_this_package_digest(self.locale)),
            )
    }

    fn render_web_review_footer(
        &self,
        review: &crate::host::WebPackageReview,
        cx: &mut Context<Self>,
    ) -> Div {
        use anywhere_core::application::web_plugins::SameWebPackageVersion;

        let approve_token = review.token.clone();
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
                Button::new("cancel-web-review")
                    .ghost()
                    .label(l10n::cancel(self.locale))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.cancel_web_package_review(window, cx);
                    })),
            )
            .child(
                Button::new("approve-web-package")
                    .primary()
                    .label(match review.same_version {
                        Some(SameWebPackageVersion::Disabled) => {
                            l10n::approve_and_enable(self.locale)
                        }
                        Some(SameWebPackageVersion::Enabled) => l10n::approve(self.locale),
                        None => l10n::approve_and_install(self.locale),
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this
                            .web_surface
                            .review
                            .as_ref()
                            .is_some_and(|review| review.token == approve_token)
                        {
                            if let Some(live) = this.live.clone() {
                                let receiver = live.approve_web_package(approve_token.clone());
                                this.web_surface.review = None;
                                this.web_surface.review_approving = true;
                                let generation = this.live_state.generation;
                                cx.spawn(async move |view, cx| {
                                    let result = receiver.await;
                                    let _ = view.update(cx, |this, cx| {
                                        this.web_surface.review_approving = false;
                                        if let Ok(result) = result {
                                            if this.live_state.generation == generation {
                                                this.apply_package_result(result);
                                            }
                                        }
                                        cx.notify();
                                    });
                                })
                                .detach();
                                cx.notify();
                            }
                        }
                    })),
            )
    }

    fn render_review_permissions(&self, review: &crate::host::WebPackageReview) -> Div {
        let scale = self.reading_scale();
        let grant_labels = |grants: &[String]| {
            grants
                .iter()
                .map(|value| web_permission_label(value, self.locale))
                .collect::<Vec<_>>()
                .join("\n")
        };
        div()
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_SM))
            .child(
                div()
                    .body_text_scaled(scale)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::primary())
                    .child(l10n::requested_access(self.locale)),
            )
            .child(
                div()
                    .body_text_scaled(scale)
                    .text_color(theme::secondary())
                    .child(if review.permissions.is_empty() {
                        l10n::no_host_permissions(self.locale)
                    } else {
                        review
                            .permissions
                            .iter()
                            .map(|permission| {
                                format!("• {}", web_permission_label(permission, self.locale))
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    }),
            )
            .when(review.updating, |card| {
                card.when(!review.details.added.is_empty(), |card| {
                    card.child(
                        div()
                            .body_text_scaled(scale)
                            .text_color(theme::warning())
                            .child(l10n::plugin_added_grants(
                                self.locale,
                                &grant_labels(&review.details.added),
                            )),
                    )
                })
                .when(!review.details.removed.is_empty(), |card| {
                    card.child(
                        div()
                            .body_text_scaled(scale)
                            .text_color(theme::secondary())
                            .child(l10n::plugin_removed_grants(
                                self.locale,
                                &grant_labels(&review.details.removed),
                            )),
                    )
                })
                .children(review.details.scope_changes.iter().map(|(old, new)| {
                    div()
                        .body_text_scaled(scale)
                        .text_color(theme::warning())
                        .child(l10n::plugin_scope_changed(
                            self.locale,
                            &web_permission_label(old, self.locale),
                            &web_permission_label(new, self.locale),
                        ))
                }))
            })
            .when(review.details.data_to_url, |card| {
                card.child(
                    div()
                        .body_text_scaled(scale)
                        .text_color(theme::warning())
                        .child(l10n::plugin_data_external_risk(self.locale)),
                )
            })
            .when(review.details.any_origin, |card| {
                card.child(
                    div()
                        .body_text_scaled(scale)
                        .text_color(theme::warning())
                        .child(l10n::plugin_any_origin_risk(self.locale)),
                )
            })
            .when(review.details.insecure_http, |card| {
                card.child(
                    div()
                        .body_text_scaled(scale)
                        .text_color(theme::warning())
                        .child(l10n::plugin_http_risk(self.locale)),
                )
            })
    }
}
