use super::*;
use gpui_kit::component::menu::PopupMenuItem;

pub(super) struct PreferenceToggleSpec {
    pub(super) id: &'static str,
    pub(super) title: fn(Locale) -> String,
    pub(super) subtitle: fn(Locale) -> String,
    pub(super) get: fn(&HostPreferences) -> bool,
    pub(super) set: fn(&mut HostPreferences, bool),
    pub(super) enabled_when: fn(&HostPreferences) -> bool,
}

impl LauncherView {
    pub(super) fn settings_preference_switch(
        &self,
        id: &'static str,
        label: String,
        checked: bool,
        disabled: bool,
        set: fn(&mut HostPreferences, bool),
        cx: &Context<Self>,
    ) -> Switch {
        Switch::new(id)
            .disabled(self.settings_editor.model.saving || disabled)
            .checked(checked)
            .accessibility_label(label)
            .on_change(cx.listener(move |this, checked, _, cx| {
                this.save_instant_preferences(move |preferences| set(preferences, *checked), cx);
            }))
    }

    pub(super) fn settings_preference_toggle_row(
        &self,
        spec: &PreferenceToggleSpec,
        cx: &Context<Self>,
    ) -> Div {
        let title = (spec.title)(self.locale);
        let subtitle = (spec.subtitle)(self.locale);
        let checked = (spec.get)(&self.settings_editor.draft);
        let disabled = !(spec.enabled_when)(&self.settings_editor.draft);
        let control = self.settings_preference_switch(
            spec.id,
            title.clone(),
            checked,
            disabled,
            spec.set,
            cx,
        );
        self.settings_row_bare(title, subtitle, control)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn settings_dropdown_row<T: Copy + Eq + 'static>(
        &self,
        id: &'static str,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        selected_label: String,
        options: impl IntoIterator<Item = (T, String)>,
        selected: T,
        on_select: fn(&mut HostPreferences, T),
        cx: &Context<Self>,
    ) -> Div {
        let options = options.into_iter().collect::<Vec<_>>();
        let owner = cx.weak_entity();
        self.settings_row_bare(
            title,
            subtitle,
            components::flat_pill_button(id)
                .disabled(self.settings_editor.model.saving)
                .label(selected_label)
                .dropdown_caret(true)
                .dropdown_menu(move |mut menu, _, _| {
                    for (value, label) in &options {
                        let value = *value;
                        let owner = owner.clone();
                        menu = menu.item(
                            PopupMenuItem::new(label.clone())
                                .checked(value == selected)
                                .on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |this, cx| {
                                        this.save_instant_preferences(
                                            move |preferences| on_select(preferences, value),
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
    pub(super) fn settings_caption(
        &self,
        text: impl Into<SharedString>,
        color: gpui_kit::Hsla,
    ) -> Div {
        div()
            .caption_text_scaled(self.reading_scale())
            .text_color(color)
            .child(text.into())
    }

    pub(super) fn settings_section_header(
        &self,
        title: impl Into<SharedString>,
        subtitle: Option<String>,
    ) -> Div {
        let scale = self.reading_scale();
        div()
            .px(px(metrics::SPACE_XS))
            .stack_vertical(metrics::ROW_TEXT_GAP_COMPACT)
            .child(
                div()
                    .text_size(px(metrics::LABEL_SIZE * scale))
                    .line_height(px(metrics::LABEL_SIZE * metrics::BODY_LINE_HEIGHT * scale))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::primary())
                    .child(title.into()),
            )
            .when_some(
                subtitle.filter(|text| !text.trim().is_empty()),
                |header, text| {
                    header.child(
                        div()
                            .caption_text_scaled(scale)
                            .text_color(theme::muted())
                            .child(text),
                    )
                },
            )
    }

    pub(super) fn two_line_copy(
        title: impl Into<SharedString>,
        title_size: f32,
        subtitle: impl Into<SharedString>,
        subtitle_size: f32,
        subtitle_color: gpui_kit::Hsla,
    ) -> Div {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .truncate()
                    .text_size(px(title_size))
                    .text_color(theme::primary())
                    .child(title.into()),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(subtitle_size))
                    .text_color(subtitle_color)
                    .child(subtitle.into()),
            )
    }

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
            .px(px(metrics::SPACE_LG))
            .py(px(metrics::SPACE_MD))
            .stack_vertical(metrics::SPACE_SM)
            .child(self.settings_row_copy(title, subtitle))
            .child(control.into_any_element())
    }

    pub(super) fn settings_row(
        &self,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Div {
        self.settings_row_bare(title, subtitle, control)
    }

    pub(super) fn settings_rows(&self, rows: impl IntoIterator<Item = Div>) -> Div {
        let mut card = div()
            .w_full()
            .rounded(px(metrics::CARD_RADIUS))
            .bg(theme::settings_card_surface())
            .border(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::divider())
            .overflow_hidden()
            .flex()
            .flex_col();
        for (index, row) in rows.into_iter().enumerate() {
            if index > 0 {
                card = card.child(
                    div()
                        .h(px(metrics::DIVIDER_WIDTH))
                        .mx(px(metrics::SPACE_LG))
                        .bg(theme::divider()),
                );
            }
            card = card.child(row);
        }
        card
    }

    pub(super) fn settings_row_bare(
        &self,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Div {
        div()
            .min_h(px(metrics::SETTINGS_ROW_MIN_HEIGHT))
            .px(px(metrics::SPACE_LG))
            .py(px(metrics::SPACE_MD))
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
            .px(px(metrics::SPACE_LG))
            .py(px(metrics::SPACE_MD))
            .stack_vertical(metrics::SPACE_SM)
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
            .stack_vertical(metrics::ROW_TEXT_GAP_COMPACT)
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
