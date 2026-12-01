use super::*;

impl LauncherView {
    pub(in crate::launcher::view) fn feature_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let feature_rows = self
            .settings_editor
            .model
            .features
            .clone()
            .into_iter()
            .filter(|feature| feature.key != "clipboard")
            .map(|feature| {
                let key = feature.key.clone();
                let switch_key = format!("feature-{}", feature.key);
                let accessibility = feature.name.clone();
                self.settings_row_bare(
                    feature.name,
                    l10n::built_in_feature_description(self.locale),
                    Switch::new(switch_key)
                        .checked(feature.enabled)
                        .disabled(self.settings_editor.model.saving)
                        .accessibility_label(accessibility)
                        .on_change(cx.listener(move |this, checked, _, cx| {
                            this.change_feature_setting(&key, *checked, cx);
                        })),
                )
            })
            .chain([
                self.settings_row_bare(
                    l10n::browser_chrome_enabled(self.locale),
                    l10n::browser_override_description(self.locale),
                    Switch::new("browser-chrome-enabled")
                        .checked(
                            self.settings_editor
                                .draft
                                .browser_chrome_enabled
                                .unwrap_or(self.settings_editor.model.browser_chrome_installed),
                        )
                        .disabled(self.settings_editor.model.saving)
                        .accessibility_label(l10n::browser_chrome_enabled(self.locale))
                        .on_change(cx.listener(|this, checked, _, cx| {
                            this.save_instant_preferences(
                                |preferences| preferences.browser_chrome_enabled = Some(*checked),
                                cx,
                            );
                        })),
                ),
                self.settings_row_bare(
                    l10n::browser_edge_enabled(self.locale),
                    l10n::browser_override_description(self.locale),
                    Switch::new("browser-edge-enabled")
                        .checked(
                            self.settings_editor
                                .draft
                                .browser_edge_enabled
                                .unwrap_or(self.settings_editor.model.browser_edge_installed),
                        )
                        .disabled(self.settings_editor.model.saving)
                        .accessibility_label(l10n::browser_edge_enabled(self.locale))
                        .on_change(cx.listener(|this, checked, _, cx| {
                            this.save_instant_preferences(
                                |preferences| preferences.browser_edge_enabled = Some(*checked),
                                cx,
                            );
                        })),
                ),
            ])
            .collect::<Vec<_>>();
        div()
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_LG))
            .child(
                div()
                    .text_size(px(metrics::CAPTION_SIZE))
                    .text_color(theme::muted())
                    .child(l10n::choose_the_tools_available_in_anywhere(self.locale)),
            )
            .child(components::section_heading(
                l10n::built_in(self.locale),
                IconName::Puzzle,
            ))
            .child(self.settings_rows_card(feature_rows))
            .when(crate::platform::capabilities::WEB_TOOLS, |page| {
                page.child(
                    self.settings_row(
                        l10n::web_tools(self.locale),
                        l10n::web_tools_settings_description(self.locale),
                        Button::new("manage-web-packages")
                            .secondary()
                            .label(l10n::manage_web_tools(self.locale))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_screen(Screen::WebPackages, window, cx);
                            })),
                    ),
                )
            })
    }
}
