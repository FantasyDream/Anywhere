use super::*;

impl LauncherView {
    pub(in crate::launcher::view) fn context_settings(&mut self, cx: &mut Context<Self>) -> Div {
        struct ContextCaptureSpec {
            source: ContextSource,
            id: &'static str,
            title: fn(Locale) -> String,
            subtitle: fn(Locale) -> String,
            get: fn(&HostPreferences) -> bool,
            set: fn(&mut HostPreferences, bool),
        }

        const CAPTURE_SPECS: [ContextCaptureSpec; 3] = [
            ContextCaptureSpec {
                source: ContextSource::FinderSelection,
                id: "capture-finder",
                title: crate::platform::capabilities::file_selection_label,
                subtitle: l10n::selected_files_description,
                get: |p| p.capture_finder_selection,
                set: |p, checked| p.capture_finder_selection = checked,
            },
            ContextCaptureSpec {
                source: ContextSource::SelectedText,
                id: "capture-selected-text",
                title: l10n::selected_text,
                subtitle: l10n::selected_text_description,
                get: |p| p.capture_selected_text,
                set: |p, checked| p.capture_selected_text = checked,
            },
            ContextCaptureSpec {
                source: ContextSource::BrowserCurrentPage,
                id: "capture-browser",
                title: l10n::browser_current_page,
                subtitle: l10n::browser_page_description,
                get: |p| p.capture_browser_current_page,
                set: |p, checked| p.capture_browser_current_page = checked,
            },
        ];

        div()
            .stack_vertical(metrics::SPACE_SM)
            .child(self.settings_section_header(
                l10n::context_sources(self.locale),
                Some(crate::platform::capabilities::context_sources_description(
                    self.locale,
                )),
            ))
            .when(
                crate::platform::capabilities::DESKTOP_CONTEXT_CAPTURE,
                |page| {
                    let mut missing_capture = false;
                    let rows = CAPTURE_SPECS
                        .iter()
                        .map(|spec| {
                            let title = (spec.title)(self.locale);
                            let subtitle = (spec.subtitle)(self.locale);
                            let enabled = (spec.get)(&self.settings_editor.draft);
                            if enabled
                                && !self
                                    .model
                                    .context_captures()
                                    .iter()
                                    .any(|capture| capture.source == spec.source)
                            {
                                missing_capture = true;
                            }
                            let control = self.settings_preference_switch(
                                spec.id,
                                title.clone(),
                                enabled,
                                false,
                                spec.set,
                                cx,
                            );
                            self.context_capture_row(
                                spec.source,
                                title,
                                subtitle,
                                enabled,
                                control,
                                cx,
                            )
                        })
                        .collect::<Vec<_>>();
                    page.child(self.settings_rows(rows))
                        .when(missing_capture, |page| {
                            page.child(
                                div()
                                    .px(px(metrics::SPACE_XS))
                                    .row_centered(metrics::SPACE_XS)
                                    .text_color(theme::muted())
                                    .child(
                                        Icon::new(IconName::Info)
                                            .size(px(metrics::ROW_KEYCAP_ICON_SIZE)),
                                    )
                                    .child(self.settings_caption(
                                        l10n::context_sources_not_captured(self.locale),
                                        theme::muted(),
                                    )),
                            )
                        })
                },
            )
    }

    pub(in crate::launcher::view) fn context_capture_row(
        &self,
        source: ContextSource,
        title: String,
        subtitle: String,
        enabled: bool,
        control: Switch,
        cx: &mut Context<Self>,
    ) -> Div {
        if !enabled {
            return self.settings_row_bare(title, subtitle, control);
        }
        let Some(capture) = self
            .model
            .context_captures()
            .iter()
            .rev()
            .find(|capture| capture.source == source)
        else {
            return self.settings_row_bare(title, subtitle, control);
        };
        let (status, detail, attention) = (
            context_capture_status_label(capture.status, source, self.locale),
            context_capture_status_detail(capture.status, source, self.locale),
            matches!(
                capture.status,
                ContextCaptureStatus::PermissionDenied
                    | ContextCaptureStatus::ApplicationChanged
                    | ContextCaptureStatus::TimedOut
                    | ContextCaptureStatus::TooLarge
                    | ContextCaptureStatus::TooManyItems
                    | ContextCaptureStatus::Unavailable
                    | ContextCaptureStatus::Failed
            ),
        );
        let privacy_pane = crate::platform::capabilities::FILE_SEARCH_PRIVACY_SETTINGS
            .then(|| privacy_pane_for_capture(source, capture.status))
            .flatten();
        let status_row = div()
            .id(SharedString::from(format!("context-status-{source:?}")))
            .tooltip(components::text_tooltip(detail.clone()))
            .aria_description(detail)
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_XS))
            .text_size(px(metrics::KEYCAP_FONT_SIZE))
            .line_height(px(metrics::KEYCAP_FONT_SIZE * metrics::CAPTION_LINE_HEIGHT))
            .text_color(if attention {
                theme::warning()
            } else {
                theme::muted()
            })
            .child(
                Icon::new(if attention {
                    IconName::TriangleAlert
                } else {
                    IconName::CircleCheck
                })
                .size(px(metrics::ROW_KEYCAP_ICON_SIZE)),
            )
            .child(div().flex_1().min_w(px(0.)).truncate().child(status))
            .when_some(privacy_pane, |element, pane| {
                element.child(
                    settings_secondary_button(
                        SharedString::from(format!("context-open-settings-{source:?}")),
                        l10n::open_settings(self.locale),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !open_privacy_settings(pane) {
                            this.set_notice(
                                l10n::open_system_settings_failed(this.locale),
                                components::NoticeKind::Error,
                            );
                            cx.notify();
                        }
                    })),
                )
            });
        div()
            .min_h(px(metrics::SETTINGS_ROW_MIN_HEIGHT))
            .px(px(metrics::SPACE_LG))
            .py(px(metrics::SPACE_MD))
            .row_centered(metrics::SPACE_LG)
            .child(self.settings_row_copy(title, subtitle).child(status_row))
            .child(control)
    }
}
