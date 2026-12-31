use super::*;

fn display_path_string(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy();
    crate::launcher::presentation::readable_file_path(&raw).to_owned()
}

impl LauncherView {
    fn run_settings_dialog<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        task: impl std::future::Future<Output = T> + 'static,
        on_complete: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.settings_editor.model.saving {
            return;
        }
        let operation = self.begin_settings_operation();
        let window_handle = self.window_handle;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = cx.update_window(window_handle, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if operation != this.settings_editor.save_generation {
                        return;
                    }
                    this.settings_editor.model.saving = false;
                    if this.screen == Screen::Settings {
                        on_complete(this, result, window, cx);
                    }
                    this.resume_queued_draft_save(cx);
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn choose_application_search_paths(
        &mut self,
        folders: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_editor.model.saving {
            return;
        }
        let title = if folders {
            l10n::windows_add_application_folders(self.locale)
        } else {
            l10n::windows_add_application_shortcuts(self.locale)
        };
        let dialog = rfd::AsyncFileDialog::new()
            .set_title(title.clone())
            .set_parent(window);
        self.run_settings_dialog(
            cx,
            async move {
                if folders {
                    dialog.pick_folders().await
                } else {
                    dialog
                        .add_filter(
                            title,
                            crate::platform::capabilities::APPLICATION_SEARCH_FILE_EXTENSIONS,
                        )
                        .pick_files()
                        .await
                }
            },
            |this, selected, _, cx| {
                if let Some(selected) = selected {
                    let selected_paths = selected
                        .iter()
                        .map(|item| display_path_string(item.path()))
                        .collect::<Vec<_>>();
                    let paths = &mut this.settings_editor.draft.application_search_paths;
                    *paths = unique_trimmed(
                        paths
                            .iter()
                            .map(String::as_str)
                            .chain(selected_paths.iter().map(String::as_str)),
                    );
                } else if this.settings_editor.close_pending && !this.settings_dirty(cx) {
                    this.finish_settings_exit_after_save(cx);
                }
            },
        );
    }

    fn choose_search_directories(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_editor.model.saving {
            return;
        }
        let existing = lines(
            self.settings_editor
                .controls()
                .file_roots_input
                .read(cx)
                .value()
                .as_ref(),
        );
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title(l10n::authorize_search_directories(self.locale))
            .set_parent(window);
        if let Some(first) = existing.first() {
            dialog = dialog.set_directory(first);
        }
        let live = self.live.clone();
        let locale = self.locale;
        let previous = existing.clone();
        self.run_settings_dialog(
            cx,
            async move {
                match dialog.pick_folders().await {
                    Some(selected) => {
                        let selected = selected
                            .into_iter()
                            .map(|folder| display_path_string(folder.path()))
                            .collect::<Vec<_>>();
                        let roots =
                            unique_trimmed(existing.iter().chain(&selected).map(String::as_str));
                        if let Some(live) = live {
                            match live.authorize_search_directories(selected, roots).await {
                                Ok(Ok(roots)) => Ok(Some(roots)),
                                Ok(Err(error)) => Err(error),
                                Err(_) => Err(l10n::search_directory_authorization_failed(locale)),
                            }
                        } else {
                            Ok(Some(roots))
                        }
                    }
                    None => Ok(None),
                }
            },
            move |this, result, window, cx| {
                this.finish_search_directory_selection(&previous, result, window, cx);
            },
        );
    }

    pub(in crate::launcher::view) fn finish_search_directory_selection(
        &mut self,
        previous_roots: &[String],
        result: Result<Option<Vec<String>>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Some(roots))
                if lines(
                    self.settings_editor
                        .controls()
                        .file_roots_input
                        .read(cx)
                        .value()
                        .as_ref(),
                ) == previous_roots =>
            {
                let roots = roots
                    .iter()
                    .map(|root| display_path_string(std::path::Path::new(root)))
                    .collect::<Vec<_>>();
                self.settings_editor.draft.file_search_roots = roots.clone();
                set_textarea_value(
                    &self.settings_editor.controls().file_roots_input,
                    roots.join("\n"),
                    window,
                    cx,
                );
                self.set_notice(
                    l10n::search_directories_authorized(self.locale),
                    components::NoticeKind::Success,
                );
            }
            Ok(Some(_)) => self.set_notice(
                l10n::new_edits_were_made_while_saving_save(self.locale),
                components::NoticeKind::Warning,
            ),
            Ok(None) if self.settings_editor.close_pending && !self.settings_dirty(cx) => {
                self.finish_settings_exit_after_save(cx);
            }
            Ok(None) => {}
            Err(error) => {
                self.settings_editor.model.error = Some(error.clone());
                self.set_notice(error, components::NoticeKind::Error);
            }
        }
    }

    fn file_search_engine_settings(
        &self,
        engines: &'static [FileSearchEngine],
        cx: &Context<Self>,
    ) -> Div {
        let locale = self.locale;
        let selected = self.settings_editor.draft.file_search_engine;
        let label =
            move |engine| crate::platform::capabilities::file_search_engine_label(engine, locale);
        self.settings_dropdown_row(
            "cycle-file-engine",
            l10n::search_engine(locale),
            l10n::search_engine_description(locale),
            label(selected),
            engines.iter().map(|&engine| (engine, label(engine))),
            selected,
            |preferences, engine| preferences.file_search_engine = engine,
            cx,
        )
    }

    pub(in crate::launcher::view) fn search_settings(&mut self, cx: &mut Context<Self>) -> Div {
        use super::layout::PreferenceToggleSpec;
        use crate::platform::capabilities;

        const FILE_SEARCH_ENABLED: PreferenceToggleSpec = PreferenceToggleSpec {
            id: "file-search-enabled",
            title: l10n::file_search,
            subtitle: l10n::search_file_names_in_the_file_search,
            get: |preferences| preferences.file_search_enabled,
            set: |preferences, checked| preferences.file_search_enabled = checked,
            enabled_when: |_| true,
        };
        const HOME_SEARCH_FILES: PreferenceToggleSpec = PreferenceToggleSpec {
            id: "home-search-files",
            title: l10n::home_search_files,
            subtitle: l10n::home_search_files_description,
            get: |preferences| preferences.home_search_files,
            set: |preferences, checked| preferences.home_search_files = checked,
            enabled_when: |preferences| preferences.file_search_enabled,
        };
        const FILE_SEARCH_HIDDEN: PreferenceToggleSpec = PreferenceToggleSpec {
            id: "file-search-hidden",
            title: l10n::include_hidden_files,
            subtitle: l10n::include_dotfiles_and_files_in_hidden_directories,
            get: |preferences| preferences.file_search_include_hidden,
            set: |preferences, checked| preferences.file_search_include_hidden = checked,
            enabled_when: |_| true,
        };

        let engines = capabilities::file_search_engines();
        div()
            .stack_vertical(metrics::SPACE_LG)
            .when(
                !capabilities::APPLICATION_SEARCH_FILE_EXTENSIONS.is_empty(),
                |page| page.child(self.application_search_paths_settings(cx)),
            )
            .child(
                self.settings_rows(
                    [
                        self.settings_preference_toggle_row(&FILE_SEARCH_ENABLED, cx),
                        self.settings_preference_toggle_row(&HOME_SEARCH_FILES, cx),
                    ]
                    .into_iter()
                    .chain(
                        (engines.len() > 1).then(|| self.file_search_engine_settings(engines, cx)),
                    )
                    .chain([
                        self.settings_preference_toggle_row(&FILE_SEARCH_HIDDEN, cx),
                        self.settings_stack_row(
                            l10n::directory_access(self.locale),
                            capabilities::file_search_access_description(self.locale),
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap(px(metrics::SPACE_SM))
                                .child(
                                    settings_secondary_button(
                                        "authorize-search-directories",
                                        l10n::authorize_search_directories(self.locale),
                                    )
                                    .disabled(self.settings_editor.model.saving)
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.choose_search_directories(window, cx);
                                        },
                                    )),
                                )
                                .when(capabilities::FILE_SEARCH_PRIVACY_SETTINGS, |row| {
                                    row.child(
                                        settings_secondary_button(
                                            "open-full-disk-access",
                                            l10n::full_disk_access(self.locale),
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                if !open_privacy_settings(
                                                    PrivacySettingsPane::FullDiskAccess,
                                                ) {
                                                    this.set_notice(
                                                        l10n::open_system_settings_failed(
                                                            this.locale,
                                                        ),
                                                        components::NoticeKind::Error,
                                                    );
                                                    cx.notify();
                                                }
                                            }),
                                        ),
                                    )
                                }),
                        ),
                    ]),
                ),
            )
            .child(self.settings_rows([
                self.settings_list_editor(
                    l10n::authorized_directories(self.locale),
                    l10n::authorized_directories_help(self.locale),
                    &self.settings_editor.controls().file_roots_input,
                    "file-search-roots",
                    capabilities::FILE_SEARCH_PATH_EXAMPLES,
                    false,
                    cx,
                ),
                self.settings_list_editor(
                    l10n::excluded_directory_names(self.locale),
                    l10n::one_directory_name_per_line(self.locale),
                    &self.settings_editor.controls().file_exclusions_input,
                    "file-search-exclusions",
                    "node_modules, target, .git",
                    false,
                    cx,
                ),
                self.settings_list_editor(
                    l10n::excluded_applications(self.locale),
                    l10n::excluded_applications_help(self.locale),
                    &self.settings_editor.controls().excluded_apps_input,
                    "excluded-apps",
                    "com.example.Editor, com.example.Terminal",
                    true,
                    cx,
                ),
            ]))
    }

    fn application_search_paths_settings(&self, cx: &Context<Self>) -> Div {
        let controls = div()
            .stack_vertical(metrics::SPACE_SM)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(metrics::SPACE_SM))
                    .children(
                        [
                            (
                                "application-search-add-folders",
                                l10n::windows_add_application_folders(self.locale),
                                true,
                            ),
                            (
                                "application-search-add-shortcuts",
                                l10n::windows_add_application_shortcuts(self.locale),
                                false,
                            ),
                        ]
                        .into_iter()
                        .map(|(id, label, folders)| {
                            settings_secondary_button(id, label)
                                .disabled(self.settings_editor.model.saving)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.choose_application_search_paths(folders, window, cx);
                                }))
                        }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(metrics::SPACE_XS))
                    .children(
                        self.settings_editor
                            .draft
                            .application_search_paths
                            .iter()
                            .enumerate()
                            .map(|(index, path)| {
                                let selected = path.clone();
                                let id = SharedString::from(format!(
                                    "application-search-remove-{index}"
                                ));
                                self.settings_list_chip(
                                    format_path_middle_truncated(path),
                                    path.clone(),
                                    Button::new(id)
                                        .ghost()
                                        .icon(IconName::X)
                                        .accessibility_label(l10n::remove(self.locale))
                                        .disabled(self.settings_editor.model.saving)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.settings_editor
                                                .draft
                                                .application_search_paths
                                                .retain(|path| path != &selected);
                                            cx.notify();
                                        })),
                                )
                            }),
                    ),
            );
        self.settings_rows([self.settings_stack_row(
            l10n::windows_application_search_paths(self.locale),
            l10n::windows_application_search_paths_help(self.locale),
            controls,
        )])
    }

    fn settings_list_chip(
        &self,
        label: String,
        full_value: String,
        remove: impl IntoElement,
    ) -> impl IntoElement {
        div()
            .id(SharedString::from(full_value.clone()))
            .max_w_full()
            .h(px(metrics::CONTROL_HEIGHT))
            .px(px(metrics::SPACE_XS))
            .rounded(px(metrics::CONTROL_RADIUS))
            .bg(theme::selected())
            .border(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::control_border())
            .row_centered(metrics::SPACE_XS)
            .tooltip(components::text_tooltip(full_value))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .caption_text()
                    .text_color(theme::primary())
                    .child(label),
            )
            .child(remove)
    }

    #[allow(clippy::too_many_arguments)]
    fn settings_list_editor(
        &self,
        title: String,
        description: String,
        input: &Entity<TextareaState>,
        id: &'static str,
        placeholder: &'static str,
        use_app_ids: bool,
        cx: &Context<Self>,
    ) -> Div {
        let raw = input.read(cx).value();
        let items = if use_app_ids {
            excluded_app_ids(raw.as_ref())
        } else {
            lines(raw.as_ref())
        };
        let input_index = match id {
            "file-search-roots" => 0,
            "file-search-exclusions" => 1,
            _ => 2,
        };
        let quick_input = self.settings_editor.controls().quick_add_inputs[input_index].clone();
        let list_input = input.clone();
        let expanded = self.settings_editor.bulk_editor == Some(id);
        let mut controls = div().stack_vertical(metrics::SPACE_SM);
        if !items.is_empty() {
            let input_entity = input.clone();
            let chips = div()
                .flex()
                .flex_wrap()
                .gap(px(metrics::SPACE_XS))
                .children(items.iter().enumerate().map(|(index, entry)| {
                    let target = entry.clone();
                    let input_entity = input_entity.clone();
                    let label = if use_app_ids {
                        entry.clone()
                    } else {
                        format_path_middle_truncated(entry)
                    };
                    self.settings_list_chip(
                        label,
                        entry.clone(),
                        Button::new(SharedString::from(format!("{id}-remove-{index}")))
                            .ghost()
                            .icon(IconName::X)
                            .accessibility_label(l10n::remove(self.locale))
                            .on_click(cx.listener(move |_, _, window, cx| {
                                let current = input_entity.read(cx).value();
                                let mut next = if use_app_ids {
                                    excluded_app_ids(current.as_ref())
                                } else {
                                    lines(current.as_ref())
                                };
                                next.retain(|item| item != &target);
                                set_textarea_value(&input_entity, next.join("\n"), window, cx);
                                cx.notify();
                            })),
                    )
                }));
            controls = controls.child(chips);
        }
        controls = controls
            .child(
                div()
                    .row_centered(metrics::SPACE_SM)
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&quick_input)
                                .id(SharedString::from(format!("{id}-quick-add")))
                                .aria_label(l10n::quick_add(self.locale))
                                .cleanable(true)
                                .w_full(),
                        ),
                    )
                    .child(
                        settings_icon_button(
                            SharedString::from(format!("{id}-add")),
                            IconName::Plus,
                            l10n::quick_add(self.locale),
                        )
                        .on_click(cx.listener(move |_, _, window, cx| {
                            let addition = quick_input.read(cx).value();
                            if addition.trim().is_empty() {
                                return;
                            }
                            let current = list_input.read(cx).value();
                            let combined = format!("{current}\n{addition}");
                            let entries = if use_app_ids {
                                excluded_app_ids(&combined)
                            } else {
                                lines(&combined)
                            };
                            set_textarea_value(&list_input, entries.join("\n"), window, cx);
                            set_input_value(&quick_input, "", window, cx);
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div().flex().items_center().child(
                    Button::new(SharedString::from(format!("{id}-toggle-bulk")))
                        .ghost()
                        .rounded(px(metrics::PILL_RADIUS))
                        .icon(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .label(l10n::bulk_text_editing(self.locale))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.settings_editor.bulk_editor = (!expanded).then_some(id);
                            if this.settings_editor.bulk_editor.is_some() {
                                let input = match input_index {
                                    0 => &this.settings_editor.controls().file_roots_input,
                                    1 => &this.settings_editor.controls().file_exclusions_input,
                                    _ => &this.settings_editor.controls().excluded_apps_input,
                                };
                                input.update(cx, |input, cx| input.focus(window, cx));
                            }
                            cx.notify();
                        })),
                ),
            )
            .when(expanded, |controls| {
                controls.child(
                    div().id(id).w_full().test_support().child(
                        Textarea::new(input)
                            .appearance(true)
                            .text_size(px(metrics::BODY_SIZE))
                            .aria_label(placeholder)
                            .h(px(metrics::CONTROL_HEIGHT * 3.)),
                    ),
                )
            });
        self.settings_rows([self.settings_stack_row(title, description, controls)])
    }
}
