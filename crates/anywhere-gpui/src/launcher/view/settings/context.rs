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
            .stack_vertical(metrics::SPACE_LG)
            .child(components::section_heading(
                l10n::context_sources(self.locale),
                IconName::Layers,
            ))
            .child(self.settings_caption(
                crate::platform::capabilities::context_sources_description(self.locale),
                theme::muted(),
            ))
            .when(
                crate::platform::capabilities::DESKTOP_CONTEXT_CAPTURE,
                |page| {
                    let rows = CAPTURE_SPECS
                        .iter()
                        .map(|spec| {
                            let title = (spec.title)(self.locale);
                            let subtitle = (spec.subtitle)(self.locale);
                            let enabled = (spec.get)(&self.settings_editor.draft);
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
                    page.child(self.settings_rows_card(rows))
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
        let capture = self
            .model
            .context_captures()
            .iter()
            .rev()
            .find(|capture| capture.source == source);
        let (status, detail, attention) = if let Some(capture) = capture {
            (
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
            )
        } else {
            (
                l10n::capture_not_read(self.locale),
                l10n::context_sources_not_captured(self.locale),
                false,
            )
        };
        let privacy_pane = crate::platform::capabilities::FILE_SEARCH_PRIVACY_SETTINGS
            .then(|| capture.and_then(|capture| privacy_pane_for_capture(source, capture.status)))
            .flatten();
        div()
            .min_h(px(70.))
            .px(px(metrics::SPACE_MD))
            .py(px(metrics::SPACE_SM))
            .row_centered(metrics::SPACE_LG)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .stack_vertical(3.)
                    .child(
                        div()
                            .truncate()
                            .body_text()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::primary())
                            .child(title),
                    )
                    .child(
                        div()
                            .caption_text()
                            .text_color(theme::secondary())
                            .child(subtitle),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("context-status-{source:?}")))
                            .tooltip(components::text_tooltip(detail.clone()))
                            .aria_description(detail)
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .text_size(px(10.5))
                            .line_height(px(10.5 * metrics::CAPTION_LINE_HEIGHT))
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
                                .size(px(11.)),
                            )
                            .child(div().flex_1().min_w(px(0.)).truncate().child(status))
                            .when_some(privacy_pane, |element, pane| {
                                element.child(
                                    Button::new(SharedString::from(format!(
                                        "context-open-settings-{source:?}"
                                    )))
                                    .ghost()
                                    .label(l10n::open_settings(self.locale))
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
                            }),
                    ),
            )
            .child(control)
    }
}
