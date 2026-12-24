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

    fn theme_preview_swatch(mode: UiTheme) -> Div {
        const SWATCH_PADDING: f32 = 6.0;
        const SWATCH_CARD_PADDING: f32 = 5.0;
        const SWATCH_BAR_HEIGHT: f32 = 4.0;
        const SWATCH_PILL_WIDTH: f32 = 28.0;
        const SWATCH_SHORT_BAR_WIDTH: f32 = 32.0;
        const SWATCH_HEIGHT: f32 = 56.0;
        const SWATCH_SPLIT_WIDTH: f32 = 1.0;

        let light_bg = gpui_kit::hsla(0.0, 0.0, 0.97, 1.0);
        let light_card = gpui_kit::hsla(0.0, 0.0, 1.0, 1.0);
        let light_bar = gpui_kit::hsla(0.0, 0.0, 0.72, 1.0);
        let dark_bg = gpui_kit::hsla(0.61, 0.14, 0.13, 1.0);
        let dark_card = gpui_kit::hsla(0.61, 0.12, 0.18, 1.0);
        let dark_bar = gpui_kit::hsla(0.61, 0.10, 0.42, 1.0);
        let accent_bar = theme::accent();
        let half_preview = |bg, card, bar| {
            div()
                .flex_1()
                .h_full()
                .bg(bg)
                .p(px(SWATCH_PADDING))
                .flex()
                .flex_col()
                .gap(px(metrics::SPACE_XS))
                .child(
                    div()
                        .h(px(SWATCH_PADDING))
                        .w(px(SWATCH_PILL_WIDTH))
                        .rounded(px(metrics::SELECTION_INDICATOR_WIDTH))
                        .bg(accent_bar),
                )
                .child(
                    div()
                        .flex_1()
                        .rounded(px(metrics::SPACE_XS))
                        .bg(card)
                        .p(px(SWATCH_CARD_PADDING))
                        .flex()
                        .flex_col()
                        .gap(px(metrics::SELECTION_INDICATOR_WIDTH))
                        .child(
                            div()
                                .h(px(SWATCH_BAR_HEIGHT))
                                .w_full()
                                .rounded(px(metrics::SWITCH_INSET))
                                .bg(bar),
                        )
                        .child(
                            div()
                                .h(px(SWATCH_BAR_HEIGHT))
                                .w(px(SWATCH_SHORT_BAR_WIDTH))
                                .rounded(px(metrics::SWITCH_INSET))
                                .bg(bar),
                        ),
                )
        };
        let frame = div()
            .w_full()
            .h(px(SWATCH_HEIGHT))
            .rounded(px(metrics::CONTROL_RADIUS))
            .overflow_hidden()
            .border(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::divider())
            .flex();
        match mode {
            UiTheme::System => frame
                .child(half_preview(light_bg, light_card, light_bar))
                .child(
                    div()
                        .w(px(SWATCH_SPLIT_WIDTH))
                        .h_full()
                        .bg(theme::divider()),
                )
                .child(half_preview(dark_bg, dark_card, dark_bar)),
            UiTheme::Light => frame.child(half_preview(light_bg, light_card, light_bar)),
            UiTheme::Dark => frame.child(half_preview(dark_bg, dark_card, dark_bar)),
        }
    }

    fn theme_settings(&self, cx: &Context<Self>) -> Div {
        const THEME_CARD_MIN_WIDTH: f32 = 100.0;
        const SELECTED_BORDER_WIDTH: f32 = 2.0;
        let locale = self.locale;
        let selected = self.settings_editor.draft.ui_theme;
        let scale = self.reading_scale();
        let mut cards = div()
            .id("settings-theme")
            .test_support()
            .w_full()
            .role(gpui_kit::Role::List)
            .aria_label(l10n::theme(locale))
            .flex()
            .gap(px(metrics::SPACE_SM));
        for value in UiTheme::ALL {
            let active = value == selected;
            let card_id = match value {
                UiTheme::System => "settings-theme-system",
                UiTheme::Light => "settings-theme-light",
                UiTheme::Dark => "settings-theme-dark",
            };
            let label = value.label(locale);
            cards = cards.child(
                div()
                    .id(card_id)
                    .test_support()
                    .role(gpui_kit::Role::Button)
                    .aria_selected(active)
                    .aria_label(label.clone())
                    .flex_1()
                    .min_w(px(THEME_CARD_MIN_WIDTH))
                    .p(px(metrics::SPACE_XS))
                    .rounded(px(metrics::CARD_RADIUS))
                    .border(px(if active {
                        SELECTED_BORDER_WIDTH
                    } else {
                        metrics::DIVIDER_WIDTH
                    }))
                    .border_color(if active {
                        theme::accent()
                    } else {
                        theme::divider()
                    })
                    .bg(if active {
                        theme::elevated_surface()
                    } else {
                        theme::transparent()
                    })
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::hover()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.save_instant_preferences(
                            move |preferences| preferences.ui_theme = value,
                            cx,
                        );
                    }))
                    .stack_vertical(metrics::SPACE_XS)
                    .child(Self::theme_preview_swatch(value))
                    .child(
                        div()
                            .caption_text_scaled(scale)
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if active {
                                theme::accent()
                            } else {
                                theme::primary()
                            })
                            .child(label),
                    ),
            );
        }
        self.settings_stack_row(l10n::theme(locale), l10n::theme_description(locale), cards)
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
