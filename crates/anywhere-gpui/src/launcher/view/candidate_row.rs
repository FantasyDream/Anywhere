use super::*;

#[derive(Clone)]
struct RenderedCandidate {
    index: usize,
    id: SharedString,
    screen: Screen,
    session_id: Option<anywhere_protocol::SessionId>,
    generation: u64,
    revision: u32,
    object_actions_active: bool,
}

impl RenderedCandidate {
    fn is_current(&self, view: &LauncherView) -> bool {
        view.screen == self.screen
            && view.live_state.session_id == self.session_id
            && view.live_state.generation == self.generation
            && view.model.revision == self.revision
            && view.model.object_actions_active == self.object_actions_active
            && view.model.rows.id(self.index) == Some(self.id.as_ref())
            && view.model.rows.enabled(self.index)
    }

    fn is_selected(&self, view: &LauncherView) -> bool {
        self.is_current(view) && view.model.selected == self.index
    }
}

pub(super) struct CandidateRowDisplay {
    pub icon: AnyElement,
    pub display_subtitle: Option<SharedString>,
    pub raw_subtitle_tooltip: Option<SharedString>,
    pub source_label: Option<SharedString>,
}

pub(super) fn candidate_row_display(
    cache: &mut ApplicationIconCache,
    row: &LauncherRow,
    screen: Screen,
    object_actions_active: bool,
    selected: bool,
) -> CandidateRowDisplay {
    let icon = row_icon(cache, row, selected);
    let is_file = row.kind == CandidateKind::File;
    let has_path_subtitle = is_file || row.subtitle_is_path;
    let source_label = row.source_label.clone().filter(|label| {
        !label.trim().is_empty()
            && !(is_file && (screen == Screen::FileSearch || object_actions_active))
    });
    let row_subtitle = row
        .subtitle
        .clone()
        .filter(|subtitle| !subtitle.trim().is_empty() && subtitle.as_ref() != row.title.as_ref());
    let readable_extended_subtitle = row_subtitle
        .as_deref()
        .and_then(crate::launcher::presentation::readable_extended_path);
    let raw_subtitle_tooltip = if has_path_subtitle {
        row_subtitle
            .as_deref()
            .map(|path| SharedString::from(crate::launcher::presentation::readable_file_path(path)))
    } else if let Some(path) = readable_extended_subtitle.as_deref() {
        Some(SharedString::from(path))
    } else {
        row_subtitle.clone()
    };
    let display_subtitle = if has_path_subtitle {
        row_subtitle
            .as_deref()
            .map(|path| SharedString::from(format_path_middle_truncated(path)))
    } else if let Some(path) = readable_extended_subtitle.as_deref() {
        Some(SharedString::from(format_path_middle_truncated(path)))
    } else {
        row_subtitle
    };
    let source_label = source_label.filter(|source| Some(source) != display_subtitle.as_ref());
    CandidateRowDisplay {
        icon,
        display_subtitle,
        raw_subtitle_tooltip,
        source_label,
    }
}

pub(super) fn build_candidate_display_row(
    id: impl Into<SharedString>,
    row: &LauncherRow,
    display: CandidateRowDisplay,
    query: &str,
    selected: bool,
    scale: f32,
) -> components::ListRow {
    let mut item = components::ListRow::new(id)
        .density(components::RowDensity::Regular)
        .text_scale(scale)
        .selected(selected)
        .enabled(row.enabled)
        .aria_label(row.title.clone())
        .leading(display.icon)
        .title(row.title.clone())
        .title_highlight_query(query.to_owned())
        .title_tooltip(row.title.clone());
    if let Some(source) = display.source_label {
        item = item.source_label(source);
    }
    if let Some(subtitle) = display.display_subtitle {
        let tooltip = display
            .raw_subtitle_tooltip
            .unwrap_or_else(|| subtitle.clone());
        item = item.subtitle(subtitle).subtitle_tooltip(tooltip);
    }
    item
}

impl LauncherView {
    pub(super) fn render_row(
        &mut self,
        index: usize,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let row = self.model.rows.get(index).expect("rendered row index");
        let binding = RenderedCandidate {
            index,
            id: row.id.clone(),
            screen: self.screen,
            session_id: self.live_state.session_id,
            generation: self.live_state.generation,
            revision: self.model.revision,
            object_actions_active: self.model.object_actions_active,
        };
        let display = candidate_row_display(
            &mut self.icons.cache,
            &row,
            self.screen,
            self.model.object_actions_active,
            selected,
        );
        let enabled = row.enabled;
        let is_menu = row.is_menu;
        let is_file = row.kind == CandidateKind::File;
        let shortcut = row.shortcut.clone();
        let can_preview = is_file && self.can_preview_selected_file();
        let can_show_actions = enabled
            && !is_menu
            && !self.model.object_actions_active
            && self.live.is_some()
            && self
                .model
                .can_show_object_actions(&row, self.screen == Screen::FileSearch);
        let show_actions = selected && can_show_actions;
        let show_preview = selected && enabled && can_preview && !show_actions;
        let primary_label = || primary_row_label(&row, self.locale);
        let has_subtitle = display.display_subtitle.is_some();
        let mut row = build_candidate_display_row(
            format!("candidate-{index}"),
            &row,
            display,
            &self.model.query,
            selected,
            self.reading_scale(),
        )
        .title_id(format!("candidate-{index}-title"));
        if has_subtitle {
            row = row.subtitle_id(format!("candidate-{index}-subtitle"));
        }
        if let Some(shortcut) = shortcut {
            row = row.trailing(
                div()
                    .id(SharedString::from(format!("candidate-{index}-shortcut")))
                    .pl(px(metrics::SPACE_SM))
                    .flex_none()
                    .tooltip(components::text_tooltip(l10n::anywhere_action_shortcut(
                        self.locale,
                    )))
                    .child(self.keycap(shortcut)),
            );
        }
        if selected && enabled {
            let target = binding.clone();
            let primary_label = primary_label();
            let primary_tooltip = l10n::shortcut_hint(self.locale, primary_label.as_str(), "↵");
            let scale = self.reading_scale();
            row = row.trailing(
                components::primary_row_action_at(
                    format!("candidate-{index}-primary"),
                    primary_label,
                    scale,
                )
                .test_support()
                .tooltip(components::text_tooltip(primary_tooltip))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if target.is_selected(this) {
                        this.activate_selection(cx);
                    }
                })),
            );
        }
        if show_preview || show_actions {
            row = row.trailing(self.candidate_row_actions(
                binding.clone(),
                show_preview,
                show_actions,
                cx,
            ));
        }
        let surface = row.build();
        if !enabled {
            return surface.test_support();
        }
        let pointer_target = binding.clone();
        let menu_target = binding.clone();
        let click_target = binding.clone();
        surface
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    if pointer_target.is_current(this) {
                        this.select_candidate_with_pointer(index);
                        cx.notify();
                    }
                }),
            )
            .when(is_menu || can_show_actions, |surface| {
                surface.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _, window, cx| {
                        if !menu_target.is_current(this) {
                            return;
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                        this.select_candidate_with_pointer(index);
                        this.reveal_result_row(index);
                        if is_menu {
                            this.browse_selected_menu(cx);
                        } else {
                            this.show_object_actions(window, cx);
                        }
                        cx.notify();
                    }),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if !click_target.is_current(this) {
                    return;
                }
                if is_menu && this.model.selected == index {
                    this.model.open_selected_menu();
                    this.resize_current_window(cx);
                }
                this.notice = None;
                cx.notify();
            }))
            .on_double_click(cx.listener(move |this, _, _, cx| {
                if binding.is_current(this) {
                    this.select_candidate_with_pointer(index);
                    this.activate_selection(cx);
                }
            }))
            .test_support()
    }

    fn select_candidate_with_pointer(&mut self, index: usize) {
        self.mark_scope_user_controlled();
        if self.screen == Screen::FileSearch {
            self.file_search.browsing = true;
            self.file_search.advance_from = None;
        }
        self.model.select_row(index);
        self.notice = None;
    }

    fn candidate_row_actions(
        &self,
        binding: RenderedCandidate,
        show_preview: bool,
        show_actions: bool,
        cx: &Context<Self>,
    ) -> Div {
        let index = binding.index;
        let preview_space = self.file_search.browsing || self.model.query.trim().is_empty();
        let mut row_actions = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(metrics::SPACE_XS));
        let scale = self.reading_scale();
        if show_preview {
            let target = binding.clone();
            row_actions = row_actions.child(
                components::row_action_button_scaled(
                    format!("candidate-{index}-preview"),
                    l10n::preview(self.locale),
                    scale,
                )
                .test_support()
                .tooltip(components::text_tooltip(if preview_space {
                    l10n::shortcut_hint(self.locale, &l10n::preview(self.locale), "␣")
                } else {
                    l10n::preview(self.locale)
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if target.is_selected(this) {
                        this.request_preview(cx);
                    }
                }))
                .child(
                    Icon::new(IconName::Eye)
                        .size(px(metrics::ICON_SIZE * scale))
                        .text_color(theme::result_ink(true)),
                ),
            );
        }
        if show_actions {
            let shortcut = crate::platform::primary_shortcut_label("K");
            row_actions = row_actions.child(
                components::row_action_button_scaled(
                    format!("candidate-{index}-actions"),
                    l10n::actions(self.locale),
                    scale,
                )
                .test_support()
                .tooltip(components::text_tooltip(l10n::shortcut_hint(
                    self.locale,
                    &l10n::actions(self.locale),
                    &shortcut,
                )))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    if binding.is_selected(this) {
                        this.show_object_actions(window, cx);
                    }
                }))
                .child(
                    Icon::new(IconName::Ellipsis)
                        .size(px(metrics::ICON_SIZE * scale))
                        .text_color(theme::result_ink(true)),
                ),
            );
        }
        row_actions.pl(px(metrics::SPACE_XS))
    }
}

fn primary_row_label(row: &LauncherRow, locale: Locale) -> String {
    if row.is_menu {
        l10n::open(locale)
    } else if row.command_id.as_deref() == Some("core.files.search") {
        l10n::search(locale)
    } else if matches!(row.kind, CandidateKind::File | CandidateKind::Application) {
        l10n::open(locale)
    } else {
        l10n::run(locale)
    }
}

fn row_icon(cache: &mut ApplicationIconCache, row: &LauncherRow, selected: bool) -> AnyElement {
    if row.kind == CandidateKind::Application {
        let cache_key = row.icon_identity.as_deref().unwrap_or(&row.id);
        if let Some(image) = cache.get(cache_key) {
            return img(image)
                .size(px(metrics::ROW_ICON_SLOT))
                .rounded(px(metrics::TOOLTIP_RADIUS))
                .object_fit(ObjectFit::Contain)
                .into_any_element();
        }
    }
    let appearance = if row.kind == CandidateKind::File {
        file_icon_appearance(&row.title, row.file_kind)
    } else {
        action_icon_appearance(&row.icon, row.kind)
    };
    let tint = if row.enabled {
        if selected || row.kind != CandidateKind::File {
            theme::result_detail_ink(selected)
        } else {
            (appearance.tint)()
        }
    } else {
        theme::muted()
    };
    let glyph = if row.kind == CandidateKind::File {
        appearance.mark.unwrap_or(appearance.glyph)
    } else {
        appearance.glyph
    };
    if appearance.stamp == Some("PDF") {
        div()
            .caption_text()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tint)
            .child("PDF")
            .into_any_element()
    } else {
        Icon::new(glyph)
            .size(px(metrics::SPACE_LG))
            .text_color(tint)
            .into_any_element()
    }
}
