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
                    "",
                    Switch::new(switch_key)
                        .checked(feature.enabled)
                        .disabled(self.settings_editor.model.saving)
                        .accessibility_label(accessibility)
                        .on_change(cx.listener(move |this, checked, _, cx| {
                            this.change_feature_setting(&key, *checked, cx);
                        })),
                )
            })
            .chain(
                [
                    (
                        "browser-chrome-enabled",
                        l10n::browser_chrome_enabled(self.locale),
                        self.settings_editor
                            .draft
                            .browser_chrome_enabled
                            .unwrap_or(self.settings_editor.model.browser_chrome_installed),
                        (|preferences, enabled| preferences.browser_chrome_enabled = Some(enabled))
                            as fn(&mut HostPreferences, bool),
                    ),
                    (
                        "browser-edge-enabled",
                        l10n::browser_edge_enabled(self.locale),
                        self.settings_editor
                            .draft
                            .browser_edge_enabled
                            .unwrap_or(self.settings_editor.model.browser_edge_installed),
                        (|preferences, enabled| preferences.browser_edge_enabled = Some(enabled))
                            as fn(&mut HostPreferences, bool),
                    ),
                ]
                .into_iter()
                .map(|(id, label, checked, setter)| {
                    self.settings_row_bare(
                        label.clone(),
                        l10n::browser_override_description(self.locale),
                        self.settings_preference_switch(id, label, checked, false, setter, cx),
                    )
                }),
            )
            .collect::<Vec<_>>();
        div()
            .stack_vertical(metrics::SPACE_LG)
            .child(self.settings_caption(
                l10n::choose_the_tools_available_in_anywhere(self.locale),
                theme::muted(),
            ))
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
                        settings_secondary_button(
                            "manage-web-packages",
                            l10n::manage_web_tools(self.locale),
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_package_manager(
                                crate::launcher::view::web::PackageTab::Web,
                                window,
                                cx,
                            );
                        })),
                    ),
                )
            })
            .when(crate::platform::capabilities::NATIVE_PLUGINS, |page| {
                page.child(
                    self.settings_row(
                        l10n::native_plugins(self.locale),
                        l10n::native_plugins_settings_description(self.locale),
                        settings_secondary_button(
                            "manage-native-packages",
                            l10n::manage_web_tools(self.locale),
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_package_manager(
                                crate::launcher::view::web::PackageTab::Native,
                                window,
                                cx,
                            );
                        })),
                    ),
                )
            })
    }
}
