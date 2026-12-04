use super::*;

impl LauncherView {
    pub(super) fn settings_input_row(
        &self,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        input: &Entity<InputState>,
        id: &'static str,
        placeholder: &'static str,
    ) -> impl IntoElement {
        self.settings_field_row(
            title,
            subtitle,
            id,
            div().w_full().child(
                Input::new(input)
                    .id(id)
                    .appearance(true)
                    .text_size(px(metrics::BODY_SIZE * self.reading_scale()))
                    .aria_label(placeholder),
            ),
        )
    }

    pub(super) fn settings_field_row(
        &self,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        id: &'static str,
        control: impl IntoElement,
    ) -> impl IntoElement {
        div()
            .id(SharedString::from(format!("settings-field-{id}")))
            .test_support()
            .px(px(metrics::SPACE_MD))
            .py(px(metrics::SPACE_SM))
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_SM))
            .rounded(px(metrics::CARD_RADIUS))
            .border(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::divider())
            .child(self.settings_row_copy(title, subtitle))
            .child(control.into_any_element())
    }

    pub(super) fn settings_row(
        &self,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Div {
        self.settings_card(self.settings_row_bare(title, subtitle, control))
    }

    pub(super) fn settings_card(&self, content: impl IntoElement) -> Div {
        div()
            .rounded(px(metrics::CARD_RADIUS))
            .border(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::divider())
            .child(content.into_any_element())
    }

    pub(super) fn settings_rows_card(&self, rows: impl IntoIterator<Item = Div>) -> Div {
        let mut content = div().flex().flex_col();
        for (index, row) in rows.into_iter().enumerate() {
            if index > 0 {
                content = content.child(
                    div()
                        .h(px(metrics::DIVIDER_WIDTH))
                        .mx(px(metrics::SPACE_MD))
                        .bg(theme::divider()),
                );
            }
            content = content.child(row);
        }
        self.settings_card(content)
    }

    pub(super) fn settings_row_bare(
        &self,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Div {
        div()
            .min_h(px(metrics::SETTINGS_ROW_MIN_HEIGHT))
            .px(px(metrics::SPACE_MD))
            .py(px(metrics::SPACE_SM))
            .flex()
            .flex_wrap()
            .justify_between()
            .items_center()
            .gap(px(metrics::SPACE_LG))
            .child(
                self.settings_row_copy(title, subtitle)
                    .min_w(px(metrics::SETTINGS_COPY_MIN_WIDTH * self.reading_scale()))
                    .max_w_full(),
            )
            .child(div().flex_shrink_0().child(control.into_any_element()))
    }

    pub(super) fn settings_stack_row(
        &self,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Div {
        div()
            .px(px(metrics::SPACE_MD))
            .py(px(metrics::SPACE_MD))
            .flex()
            .flex_col()
            .gap(px(metrics::SPACE_SM))
            .child(self.settings_row_copy(title, subtitle))
            .child(control.into_any_element())
    }

    pub(super) fn settings_row_copy(
        &self,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
    ) -> Div {
        let scale = self.reading_scale();
        let subtitle = subtitle.into();
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap(px(metrics::ROW_TEXT_GAP_COMPACT))
            .child(
                div()
                    .whitespace_normal()
                    .body_text_scaled(scale)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::primary())
                    .child(title.into()),
            )
            .when(!subtitle.is_empty(), |copy| {
                copy.child(
                    div()
                        .caption_text_scaled(scale)
                        .text_color(theme::secondary())
                        .child(subtitle),
                )
            })
    }
}
