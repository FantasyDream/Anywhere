use super::*;
use crate::launcher::presentation;

impl LauncherView {
    pub(in crate::launcher::view) fn application_history_settings(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Div {
        let filter = self
            .settings_editor
            .controls()
            .history_filter_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        let enabled_only = self.settings_editor.history_enabled_only;
        let sources = self
            .app_history
            .model
            .sources
            .clone()
            .into_iter()
            .filter(|source| !enabled_only || source.action_enabled)
            .filter(|source| {
                filter.is_empty()
                    || source.id.to_ascii_lowercase().contains(&filter)
                    || source.title.to_ascii_lowercase().contains(&filter)
                    || source.file_hint.to_ascii_lowercase().contains(&filter)
                    || source.path.as_ref().is_some_and(|path| {
                        path.to_string_lossy()
                            .to_ascii_lowercase()
                            .contains(&filter)
                    })
            })
            .collect::<Vec<_>>();
        let has_source_filter = !filter.is_empty() || enabled_only;
        let sources_empty = sources.is_empty();
        let filter_input = self.settings_editor.controls().history_filter_input.clone();
        let window_handle = self.window_handle;
        let mut rows = div().flex().flex_col().gap(px(metrics::SPACE_SM));
        for source in sources {
            rows = rows.child(self.render_app_history_source_card(source, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_MD))
            .child(
                div()
                    .text_size(px(metrics::CAPTION_SIZE))
                    .text_color(theme::secondary())
                    .child(l10n::app_history_source_description(self.locale)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(metrics::SPACE_SM))
                    .child(components::search_field(
                        "history-settings-filter",
                        &self.settings_editor.controls().history_filter_input,
                        l10n::app_history_filter_sources(self.locale),
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(metrics::SPACE_SM))
                            .child(
                                Button::new("history-filter-all")
                                    .when(!enabled_only, |button| button.primary())
                                    .when(enabled_only, |button| button.secondary())
                                    .label(l10n::app_history_all_sources(self.locale))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_editor.history_enabled_only = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("history-filter-enabled")
                                    .when(enabled_only, |button| button.primary())
                                    .when(!enabled_only, |button| button.secondary())
                                    .label(l10n::enabled(self.locale))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_editor.history_enabled_only = true;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                Button::new("history-adapters-disclosure")
                    .ghost()
                    .icon(if self.settings_editor.history_adapters_open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .label(l10n::app_history_custom_adapters(self.locale))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings_editor.history_adapters_open =
                            !this.settings_editor.history_adapters_open;
                        cx.notify();
                    })),
            )
            .when(self.settings_editor.history_adapters_open, |page| {
                page.child(
                    self.settings_field_row(
                        l10n::adapter_directory(self.locale),
                        l10n::app_history_custom_adapters_help(self.locale),
                        "app-history-custom-adapters-row",
                        div()
                            .flex()
                            .items_center()
                            .gap(px(metrics::SPACE_SM))
                            .flex_wrap()
                            .when_some(self.live.as_ref(), |row, live| {
                                row.child(
                                    div()
                                        .min_w(px(120.))
                                        .flex_1()
                                        .max_w(px(360.))
                                        .truncate()
                                        .text_size(px(metrics::CAPTION_SIZE))
                                        .text_color(theme::muted())
                                        .child(
                                            live.app_history_adapters_directory()
                                                .display()
                                                .to_string(),
                                        ),
                                )
                            })
                            .child(
                                Button::new("open-app-history-adapters")
                                    .disabled(self.live.is_none())
                                    .secondary()
                                    .label(l10n::app_history_open_adapters(self.locale))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let Some(live) = this.live.clone() else {
                                            return;
                                        };
                                        let receiver = live.open_app_history_adapters_directory();
                                        this.poll_screen_host(
                                            receiver,
                                            LauncherView::is_settings_surface,
                                            |this, directory, _| {
                                                this.set_notice(
                                                    l10n::opened_folder(this.locale, &directory),
                                                    components::NoticeKind::Success,
                                                );
                                            },
                                            cx,
                                        );
                                        cx.notify();
                                    })),
                            ),
                    ),
                )
            })
            .child(rows)
            .when(sources_empty, |element| {
                element.child(
                    div()
                        .p(px(metrics::SPACE_MD))
                        .rounded(px(metrics::CARD_RADIUS))
                        .text_size(px(metrics::CAPTION_SIZE))
                        .text_color(theme::secondary())
                        .child(if has_source_filter {
                            l10n::no_matching_entries(self.locale)
                        } else {
                            l10n::app_history_not_detected(self.locale)
                        }),
                )
            })
            .when(has_source_filter && sources_empty, |element| {
                element.child(
                    Button::new("history-clear-source-filter")
                        .secondary()
                        .label(l10n::app_history_show_all_sources(self.locale))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.settings_editor.history_enabled_only = false;
                            let _ = cx.update_window(window_handle, |_, window, cx| {
                                set_input_value(&filter_input, String::new(), window, cx);
                            });
                            cx.notify();
                        })),
                )
            })
    }

    fn render_app_history_source_card(
        &self,
        source: crate::host::AppHistorySource,
        cx: &mut Context<Self>,
    ) -> Div {
        use anywhere_core::features::application_history::model::SourceMode;
        let editing =
            self.settings_editor.history_path_editing.as_deref() == Some(source.id.as_str());
        let id = source.id.clone();
        let source_menu = self.history_source_mode_menu(&source, editing, cx);
        let enabled_id = id.clone();
        let custom_id = id;
        let install_row = self.render_app_history_install_row(&source, cx);
        let action_accessibility = format!(
            "{} {}",
            source.title,
            l10n::app_history_action_enabled(self.locale)
        );
        let path = source
            .path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| source.file_hint.clone());
        div()
            .p(px(metrics::SPACE_MD))
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_SM))
            .rounded(px(metrics::CARD_RADIUS))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(metrics::SPACE_MD))
                    .child(
                        div()
                            .min_w(px(0.))
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .truncate()
                                    .body_text()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(source.title),
                            )
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .truncate()
                                    .caption_text()
                                    .text_color(theme::secondary())
                                    .child(path),
                            ),
                    )
                    .child(source_menu)
                    .child(
                        Switch::new(SharedString::from(format!("history-action-{enabled_id}")))
                            .checked(source.action_enabled)
                            .accessibility_label(action_accessibility)
                            .on_change(cx.listener(move |this, checked, _, cx| {
                                if let Some(live) = this.live.clone() {
                                    let receiver = live.set_app_history_action_enabled(
                                        enabled_id.clone(),
                                        *checked,
                                    );
                                    this.poll_history_sources(receiver, cx);
                                }
                            })),
                    ),
            )
            .when_some(install_row, |card, row| card.child(row))
            .when(editing, |card| {
                card.child(self.settings_input_row(
                    l10n::app_history_source_path(self.locale),
                    l10n::app_history_unsaved_path(self.locale),
                    &self.settings_editor.controls().history_path_input,
                    "history-custom-path",
                    "~/Library/Application Support/...",
                ))
                .child(
                    Button::new(SharedString::from(format!("history-custom-{custom_id}")))
                        .primary()
                        .label(l10n::app_history_save_custom(self.locale))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.settings_editor.history_path_editing.as_deref()
                                != Some(custom_id.as_str())
                            {
                                return;
                            }
                            let path = this
                                .settings_editor
                                .controls()
                                .history_path_input
                                .read(cx)
                                .value()
                                .trim()
                                .to_owned();
                            if let Some(live) = this.live.as_ref() {
                                let receiver = live.configure_app_history(
                                    custom_id.clone(),
                                    path,
                                    SourceMode::Custom,
                                );
                                this.poll_history_sources(receiver, cx);
                            }
                        })),
                )
            })
    }

    fn history_source_mode_menu(
        &self,
        source: &crate::host::AppHistorySource,
        editing: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        use anywhere_core::features::application_history::model::SourceMode;
        let locale = self.locale;
        let view = cx.weak_entity();
        let id = source.id.clone();
        let current = if editing {
            SourceMode::Custom
        } else {
            source.mode
        };
        let label = |mode| match mode {
            SourceMode::Automatic => l10n::source_mode_automatic(locale),
            SourceMode::Custom => l10n::source_mode_custom(locale),
            SourceMode::Disabled => l10n::source_mode_disabled(locale),
        };
        let choices = [
            SourceMode::Automatic,
            SourceMode::Custom,
            SourceMode::Disabled,
        ]
        .map(|mode| (mode, label(mode)));
        Button::new(format!("history-source-mode-{id}"))
            .secondary()
            .label(label(current))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (mode, label) in &choices {
                    let mode = *mode;
                    let view = view.clone();
                    let id = id.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label.clone())
                            .checked(mode == current)
                            .on_click(move |_, window, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    if mode == SourceMode::Custom
                                        && this.settings_editor.history_path_editing.as_deref()
                                            != Some(&id)
                                    {
                                        this.settings_editor.history_path_editing =
                                            Some(id.clone());
                                        let path = this
                                            .app_history
                                            .model
                                            .sources
                                            .iter()
                                            .find(|source| source.id == id)
                                            .and_then(|source| source.path.as_ref())
                                            .map(|path| path.display().to_string())
                                            .unwrap_or_default();
                                        let input =
                                            &this.settings_editor.controls().history_path_input;
                                        set_input_value(input, path, window, cx);
                                        input.update(cx, |input, cx| input.focus(window, cx));
                                    } else {
                                        this.settings_editor.history_path_editing = None;
                                        if let Some(live) = this
                                            .live
                                            .as_ref()
                                            .filter(|_| mode != SourceMode::Custom)
                                        {
                                            let receiver = live.configure_app_history(
                                                id.clone(),
                                                String::new(),
                                                mode,
                                            );
                                            this.poll_history_sources(receiver, cx);
                                        }
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            })
    }

    fn render_app_history_install_row(
        &self,
        source: &crate::host::AppHistorySource,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if source.installations.len() <= 1 && source.application_path.is_none() {
            return None;
        }
        let (hint_prefix, subtitle, subtitle_color, button_label) =
            self.app_history_install_summary(source);
        let view = cx.weak_entity();
        let locale = self.locale;
        let source_id = source.id.clone();
        let selected_path = source.application_path.clone();
        let installations = source.installations.clone();
        Some(
            div()
                .pt(px(metrics::SPACE_XS))
                .border_t(px(metrics::DIVIDER_WIDTH))
                .border_color(theme::divider())
                .flex()
                .items_center()
                .gap(px(metrics::SPACE_MD))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(metrics::SPACE_XS))
                        .child(
                            div()
                                .truncate()
                                .caption_text()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme::primary())
                                .child(l10n::app_history_installation(locale)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("{hint_prefix}-{}", source.id)))
                                .test_support()
                                .caption_text()
                                .text_color(subtitle_color)
                                .child(subtitle),
                        ),
                )
                .child(
                    div().flex_shrink_0().child(
                        Button::new(SharedString::from(format!("history-install-{}", source.id)))
                            .secondary()
                            .label(button_label)
                            .dropdown_caret(true)
                            .dropdown_menu(move |menu, _, _| {
                                populate_app_history_install_menu(
                                    menu,
                                    locale,
                                    &view,
                                    &source_id,
                                    selected_path.as_deref(),
                                    &installations,
                                )
                            }),
                    ),
                ),
        )
    }

    fn app_history_install_summary(
        &self,
        source: &crate::host::AppHistorySource,
    ) -> (&'static str, String, gpui_kit::Hsla, String) {
        let selected_install = source.application_path.as_deref().and_then(|configured| {
            source
                .installations
                .iter()
                .find(|item| same_install_path(&item.path, configured))
        });
        match (selected_install, source.application_path.as_deref()) {
            (None, Some(configured)) => {
                let truncated =
                    presentation::format_path_middle_truncated(&configured.display().to_string());
                (
                    "history-install-unavailable",
                    format!(
                        "{} · {truncated}",
                        l10n::app_history_install_unavailable(self.locale)
                    ),
                    theme::danger(),
                    truncated,
                )
            }
            (Some(install), _) => {
                let truncated =
                    presentation::format_path_middle_truncated(&install.path.display().to_string());
                let duplicate_name = source
                    .installations
                    .iter()
                    .filter(|other| other.name.eq_ignore_ascii_case(&install.name))
                    .count()
                    > 1;
                let button_label = if duplicate_name {
                    truncated.clone()
                } else {
                    install.name.clone()
                };
                (
                    "history-install-selected",
                    format!(
                        "{} · {truncated}",
                        l10n::app_history_install_selected_help(self.locale)
                    ),
                    theme::secondary(),
                    button_label,
                )
            }
            (None, None) => (
                "history-install-multiple",
                l10n::app_history_install_multiple_hint(self.locale),
                theme::warning(),
                l10n::app_history_install_auto(self.locale),
            ),
        }
    }
}

fn populate_app_history_install_menu(
    mut menu: gpui_kit::component::menu::PopupMenu,
    locale: Locale,
    view: &gpui_kit::WeakEntity<LauncherView>,
    source_id: &str,
    selected_path: Option<&std::path::Path>,
    installations: &[crate::host::AppHistoryInstallation],
) -> gpui_kit::component::menu::PopupMenu {
    let auto_view = view.clone();
    let auto_source = source_id.to_owned();
    menu = menu.item(
        PopupMenuItem::new(l10n::app_history_install_auto(locale))
            .checked(selected_path.is_none())
            .on_click(move |_, _, cx| {
                let _ = auto_view.update(cx, |this, cx| {
                    if let Some(live) = this.live.as_ref() {
                        let receiver =
                            live.configure_app_history_application(auto_source.clone(), None);
                        this.poll_history_sources(receiver, cx);
                    }
                });
            }),
    );
    for item in installations {
        let checked = selected_path.is_some_and(|path| same_install_path(&item.path, path));
        let item_view = view.clone();
        let item_source = source_id.to_owned();
        let item_path = item.path.to_string_lossy().into_owned();
        let label = format!(
            "{} — {}",
            item.name,
            presentation::format_path_middle_truncated(&item_path)
        );
        menu = menu.item(
            PopupMenuItem::new(label)
                .checked(checked)
                .on_click(move |_, _, cx| {
                    let _ = item_view.update(cx, |this, cx| {
                        if let Some(live) = this.live.as_ref() {
                            let receiver = live.configure_app_history_application(
                                item_source.clone(),
                                Some(item_path.clone()),
                            );
                            this.poll_history_sources(receiver, cx);
                        }
                    });
                }),
        );
    }
    menu
}

fn same_install_path(left: &std::path::Path, right: &std::path::Path) -> bool {
    if cfg!(windows) {
        let trim = |path: &std::path::Path| {
            path.to_string_lossy()
                .trim_end_matches(['/', '\\'])
                .to_owned()
        };
        trim(left).eq_ignore_ascii_case(&trim(right))
    } else {
        left == right
    }
}
