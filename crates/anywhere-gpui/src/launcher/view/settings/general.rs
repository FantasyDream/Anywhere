use super::*;

impl LauncherView {
    pub(in crate::launcher::view) fn general_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let login_error = self.settings_editor.model.login_item_error.clone();
        let login_controls = div()
            .row_centered(metrics::SPACE_SM)
            .when(login_error.is_some(), |controls| {
                controls.child(
                    settings_secondary_button("retry-login-item", l10n::retry(self.locale))
                        .disabled(self.settings_editor.model.saving || self.settings_dirty(cx))
                        .on_click(cx.listener(|this, _, _, cx| this.retry_login_item(cx))),
                )
            })
            .child(self.settings_preference_switch(
                "open-at-login",
                l10n::open_at_login(self.locale),
                self.settings_editor.draft.launch_at_login,
                false,
                |preferences, enabled| preferences.launch_at_login = enabled,
                cx,
            ));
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
        self.settings_dropdown_row(
            "settings-reading-size",
            l10n::reading_size(locale),
            l10n::reading_size_description(locale),
            selected.label(locale),
            UiTextScale::ALL
                .into_iter()
                .map(|value| (value, value.label(locale))),
            selected,
            |preferences, value| preferences.ui_text_scale = value,
            cx,
        )
    }

    fn theme_settings(&self, cx: &Context<Self>) -> Div {
        let locale = self.locale;
        let selected = self.settings_editor.draft.ui_theme;
        self.settings_dropdown_row(
            "settings-theme",
            l10n::theme(locale),
            l10n::theme_description(locale),
            selected.label(locale),
            UiTheme::ALL
                .into_iter()
                .map(|value| (value, value.label(locale))),
            selected,
            |preferences, value| preferences.ui_theme = value,
            cx,
        )
    }

    pub(in crate::launcher::view) fn language_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let locale = self.locale;
        let selected = self.settings_editor.draft.ui_language;
        let label = match selected {
            UiLanguage::System => l10n::language_system(locale),
            UiLanguage::En => l10n::language_english(locale),
            UiLanguage::Zh => l10n::language_chinese(locale),
        };
        self.settings_dropdown_row(
            "settings-language",
            l10n::language(locale),
            l10n::language_description(locale),
            label,
            [
                (UiLanguage::System, l10n::language_system(locale)),
                (UiLanguage::En, l10n::language_english(locale)),
                (UiLanguage::Zh, l10n::language_chinese(locale)),
            ],
            selected,
            |preferences, language| preferences.ui_language = language,
            cx,
        )
    }
}
