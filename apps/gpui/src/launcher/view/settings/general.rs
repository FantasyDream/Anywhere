use super::*;

impl LauncherView {
    pub(in crate::launcher::view) fn general_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let login_error = self.settings_editor.model.login_item_error.clone();
        let login_controls = div()
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_SM))
            .when(login_error.is_some(), |controls| {
                controls.child(
                    Button::new("retry-login-item")
                        .secondary()
                        .label(l10n::retry(self.locale))
                        .disabled(self.settings_editor.model.saving || self.settings_dirty(cx))
                        .on_click(cx.listener(|this, _, _, cx| this.retry_login_item(cx))),
                )
            })
            .child(
                Switch::new("open-at-login")
                    .disabled(self.settings_editor.model.saving)
                    .checked(self.settings_editor.draft.launch_at_login)
                    .accessibility_label(l10n::open_at_login(self.locale))
                    .on_change(cx.listener(|this, checked, _, cx| {
                        this.save_instant_preferences(
                            |preferences| preferences.launch_at_login = *checked,
                            cx,
                        );
                    })),
            );
        let theme = self.theme_settings(cx);
        let language = self.language_settings(cx);
        let text_scale = self.text_scale_settings(cx);
        self.settings_rows_card([
            theme,
            language,
            text_scale,
            self.settings_row_bare(
                l10n::open_at_login(self.locale),
                login_error.unwrap_or_else(|| l10n::open_at_login_description(self.locale)),
                login_controls,
            ),
        ])
    }

    fn text_scale_settings(&self, cx: &Context<Self>) -> Div {
        let locale = self.locale;
        let selected = self.settings_editor.draft.ui_text_scale;
        let owner = cx.weak_entity();
        self.settings_row_bare(
            l10n::reading_size(locale),
            l10n::reading_size_description(locale),
            Button::new("settings-reading-size")
                .secondary()
                .disabled(self.settings_editor.model.saving)
                .label(selected.label(locale))
                .dropdown_caret(true)
                .dropdown_menu(move |mut menu, _, _| {
                    for value in UiTextScale::ALL {
                        let owner = owner.clone();
                        menu = menu.item(
                            PopupMenuItem::new(value.label(locale))
                                .checked(value == selected)
                                .on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |this, cx| {
                                        if this.preferences.ui_text_scale != value {
                                            this.save_instant_preferences(
                                                |preferences| preferences.ui_text_scale = value,
                                                cx,
                                            );
                                        }
                                    });
                                }),
                        );
                    }
                    menu
                }),
        )
    }

    fn theme_settings(&self, cx: &Context<Self>) -> Div {
        let locale = self.locale;
        let selected = self.settings_editor.draft.ui_theme;
        let owner = cx.weak_entity();
        self.settings_row_bare(
            l10n::theme(locale),
            l10n::theme_description(locale),
            Button::new("settings-theme")
                .secondary()
                .disabled(self.settings_editor.model.saving)
                .label(selected.label(locale))
                .dropdown_caret(true)
                .dropdown_menu(move |mut menu, _, _| {
                    for value in UiTheme::ALL {
                        let owner = owner.clone();
                        menu = menu.item(
                            PopupMenuItem::new(value.label(locale))
                                .checked(value == selected)
                                .on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |this, cx| {
                                        if this.preferences.ui_theme != value {
                                            this.save_instant_preferences(
                                                |preferences| preferences.ui_theme = value,
                                                cx,
                                            );
                                        }
                                    });
                                }),
                        );
                    }
                    menu
                }),
        )
    }

    pub(in crate::launcher::view) fn language_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let label = match self.settings_editor.draft.ui_language {
            UiLanguage::System => l10n::language_system(self.locale),
            UiLanguage::En => l10n::language_english(self.locale),
            UiLanguage::Zh => l10n::language_chinese(self.locale),
        };
        let view = cx.weak_entity();
        let locale = self.locale;
        let selected = self.settings_editor.draft.ui_language;
        self.settings_row_bare(
            l10n::language(locale),
            l10n::language_description(locale),
            Button::new("settings-language")
                .disabled(self.settings_editor.model.saving)
                .secondary()
                .label(label)
                .dropdown_caret(true)
                .dropdown_menu(move |mut menu, _, _| {
                    for (language, label) in [
                        (UiLanguage::System, l10n::language_system(locale)),
                        (UiLanguage::En, l10n::language_english(locale)),
                        (UiLanguage::Zh, l10n::language_chinese(locale)),
                    ] {
                        let view = view.clone();
                        menu = menu.item(
                            PopupMenuItem::new(label)
                                .checked(language == selected)
                                .on_click(move |_, _, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        this.save_instant_preferences(
                                            |preferences| preferences.ui_language = language,
                                            cx,
                                        );
                                    });
                                }),
                        );
                    }
                    menu
                }),
        )
    }
}
