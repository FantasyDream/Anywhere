use super::*;

impl LauncherView {
    pub(in crate::launcher::view) fn feature_settings(&mut self, cx: &mut Context<Self>) -> Div {
        let builtin_rows = self
            .settings_editor
            .model
            .features
            .clone()
            .into_iter()
            .filter(|feature| feature.key != "clipboard")
            .map(|feature| {
                let key = feature.key.clone();
                let switch_key = format!("feature-{}", feature.key);
                let title = match feature.key.as_str() {
                    "saved_directories" => l10n::saved_directories(self.locale),
                    "application_history" => l10n::app_history(self.locale),
                    "browser" => l10n::browser_workbench(self.locale),
                    "text_pad" => l10n::text_pad_title(self.locale),
                    "calculator" => l10n::calculator_title(self.locale),
                    "snippets" => l10n::snippets_title(self.locale),
                    "system_commands" => l10n::system_commands_title(self.locale),
                    _ => feature.name.clone(),
                };
                let accessibility = title.clone();
                self.settings_row_bare(
                    title,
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
            .collect::<Vec<_>>();
        let browser_rows = [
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
        })
        .collect::<Vec<_>>();
        let mut extension_rows = Vec::new();
        if crate::platform::capabilities::WEB_TOOLS {
            extension_rows.push(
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
            );
        }
        if crate::platform::capabilities::NATIVE_PLUGINS {
            extension_rows.push(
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
            );
        }
        div()
            .stack_vertical(metrics::SPACE_LG)
            .child(
                div()
                    .stack_vertical(metrics::SPACE_SM)
                    .child(self.settings_section_header(
                        l10n::built_in(self.locale),
                        Some(l10n::choose_the_tools_available_in_anywhere(self.locale)),
                    ))
                    .child(self.settings_rows(builtin_rows)),
            )
            .child(
                div()
                    .stack_vertical(metrics::SPACE_SM)
                    .child(self.settings_section_header(l10n::browser_workbench(self.locale), None))
                    .child(self.settings_rows(browser_rows)),
            )
            .when(!extension_rows.is_empty(), |page| {
                page.child(
                    div()
                        .stack_vertical(metrics::SPACE_SM)
                        .child(self.settings_section_header(l10n::tools(self.locale), None))
                        .child(self.settings_rows(extension_rows)),
                )
            })
    }
}
