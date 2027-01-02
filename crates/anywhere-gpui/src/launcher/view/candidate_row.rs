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
    // Core sends a directory separately from the display name. Join only for
    // presentation, never to reconstruct an execution target.
    let file_result =
        is_file && row.enabled && screen == Screen::FileSearch && !object_actions_active;
    let row_subtitle = if file_result {
        row_subtitle.map(|parent| {
            let path = std::path::Path::new(parent.as_ref()).join(row.title.as_ref());
            SharedString::from(path.to_string_lossy().into_owned())
        })
    } else {
        row_subtitle
    };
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
    let display_subtitle = if file_result {
        raw_subtitle_tooltip
            .as_deref()
            .map(|path| SharedString::from(crate::launcher::presentation::file_result_path(path)))
    } else if has_path_subtitle {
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
    let is_calculator = row.command_id.as_deref() == Some("core.calculator.copy");
    let mut item = components::ListRow::new(id)
        .density(components::RowDensity::Regular)
        .text_scale(scale)
        .visual_state(components::RowVisualState::new(row.enabled, selected))
        .aria_label(row.title.clone())
        .leading(display.icon)
        .title(row.title.clone())
        .title_tooltip(row.title.clone());
    if !is_calculator {
        item = item.title_highlight_query(query.to_owned());
    }
    if let Some(source) = display.source_label {
        item = item.source_label(source);
    }
    if let Some(subtitle) = display.display_subtitle {
        let tooltip = display
            .raw_subtitle_tooltip
            .unwrap_or_else(|| subtitle.clone());
        item = item.subtitle(subtitle).full_subtitle(tooltip);
    }
    item
}

impl LauncherView {
    pub(super) fn candidate_row_kind(&self) -> components::RowKind {
        if self.screen == Screen::Launcher
            && !self.model.object_actions_active
            && self.model.menu_path().is_none()
        {
            if self.input_mode == InputMode::Environment {
                components::RowKind::CurrentApp
            } else if !self.model.query.trim().is_empty() {
                components::RowKind::Search
            } else {
                components::RowKind::Standard
            }
        } else {
            components::RowKind::Standard
        }
    }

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
        let active_selected = selected;
        let is_file = row.kind == CandidateKind::File;
        let row_kind = self.candidate_row_kind();
        let display = candidate_row_display(
            &mut self.icons.cache,
            &row,
            self.screen,
            self.model.object_actions_active,
            active_selected,
        );
        let enabled = row.enabled;
        let is_menu = row.is_menu;
        let candidate_kind = row.kind;
        let shortcut = row.shortcut.clone();
        let can_preview = is_file && self.can_preview_selected_file();
        let can_show_actions = enabled
            && !is_menu
            && !self.model.object_actions_active
            && self.live.is_some()
            && self
                .model
                .can_show_object_actions(&row, self.screen == Screen::FileSearch);
        let show_actions = active_selected && can_show_actions;
        let show_preview = active_selected && enabled && can_preview;
        let show_primary = active_selected
            && enabled
            && self.screen == Screen::Launcher
            && !self.model.object_actions_active
            && !show_preview
            && !self.show_quick_indices;
        let primary_label = show_primary.then(|| primary_row_label(&row, self.locale));
        let is_recent_row = row_kind == components::RowKind::Recent;
        let has_subtitle = !is_recent_row && display.display_subtitle.is_some();
        let mut display_for_row = display;
        if is_recent_row {
            display_for_row.display_subtitle = None;
            display_for_row.source_label = None;
        }
        let mut row = build_candidate_display_row(
            format!("candidate-{index}"),
            &row,
            display_for_row,
            &self.model.query,
            selected,
            self.reading_scale(),
        )
        .row_kind(row_kind)
        .visual_state(components::RowVisualState {
            enabled,
            selected,
            active_region: true,
            hovered: false,
            keyboard_focus: false,
        })
        .title_id(format!("candidate-{index}-title"));
        if has_subtitle {
            row = row.subtitle_id(format!("candidate-{index}-subtitle"));
        }
        if self.screen == Screen::Launcher
            && !self.model.object_actions_active
            && self.model.menu_path().is_none()
        {
            row = self.append_home_badges(row, candidate_kind, enabled, index, active_selected);
        }
        if let Some(shortcut) = shortcut.filter(|_| !active_selected) {
            row = row.trailing(
                div()
                    .id(SharedString::from(format!("candidate-{index}-shortcut")))
                    .test_support()
                    .pl(px(metrics::SPACE_SM))
                    .flex_none()
                    .tooltip(components::text_tooltip(l10n::anywhere_action_shortcut(
                        self.locale,
                    )))
                    .child(self.keycap(shortcut)),
            );
        }
        if primary_label.is_some() || show_preview || show_actions {
            row = row.trailing(self.candidate_row_actions(
                binding.clone(),
                primary_label,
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

    fn append_home_badges(
        &self,
        mut row: components::ListRow,
        candidate_kind: CandidateKind,
        enabled: bool,
        index: usize,
        active_selected: bool,
    ) -> components::ListRow {
        if candidate_kind != CandidateKind::Action {
            let badge_label = candidate_kind_badge(candidate_kind, self.locale);

            let badge_color = theme::result_detail_ink(active_selected);
            row = row.trailing(
                div()
                    .flex_none()
                    .px(px(7.0))
                    .text_size(px(11.0 * self.reading_scale()))
                    .text_color(badge_color)
                    .child(badge_label),
            );
        }
        if self.show_quick_indices
            && !self.preview.open
            && !self.model.object_actions_active
            && enabled
            && index < self.quick_index_limit()
        {
            let index_label = crate::platform::primary_shortcut_label(&(index + 1).to_string());
            row = row.trailing(
                div()
                    .flex_none()
                    .pl(px(metrics::SPACE_XS))
                    .text_size(px(metrics::CAPTION_SIZE * self.reading_scale()))
                    .text_color(theme::result_detail_ink(active_selected))
                    .child(index_label),
            );
        }
        row
    }

    fn select_candidate_with_pointer(&mut self, index: usize) {
        self.mark_scope_user_controlled();
        if self.screen == Screen::Launcher {
            self.home_state.region = crate::launcher::home_tools::HomeRegion::Results;
        }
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
        primary_label: Option<String>,
        show_preview: bool,
        show_actions: bool,
        cx: &Context<Self>,
    ) -> Div {
        let index = binding.index;
        let mut row_actions = div().flex_none().row_centered(metrics::SPACE_XS);
        if let Some(label) = primary_label {
            let target = binding.clone();
            row_actions = row_actions.child(self.render_row_shortcut_action(
                format!("candidate-{index}-primary"),
                label,
                Some(SharedString::from("↵")),
                move |this, _, _, cx| {
                    if target.is_selected(this) {
                        this.activate_selection(cx);
                    }
                },
                cx,
            ));
        }
        if show_preview {
            let target = binding.clone();
            row_actions = row_actions.child(self.render_row_shortcut_action(
                format!("candidate-{index}-preview"),
                l10n::preview(self.locale),
                Some(SharedString::from(crate::platform::primary_shortcut_label(
                    "Y",
                ))),
                move |this, _, _, cx| {
                    if target.is_selected(this) {
                        this.request_preview(cx);
                    }
                },
                cx,
            ));
        }
        if show_actions {
            row_actions = row_actions.child(self.render_row_shortcut_action(
                format!("candidate-{index}-actions"),
                l10n::actions(self.locale),
                Some(SharedString::from(crate::platform::primary_shortcut_label(
                    "K",
                ))),
                move |this, _, window, cx| {
                    if binding.is_selected(this) {
                        this.show_object_actions(window, cx);
                    }
                },
                cx,
            ));
        }
        row_actions.pl(px(metrics::SPACE_XS))
    }
}

fn candidate_kind_badge(kind: CandidateKind, locale: Locale) -> String {
    match kind {
        CandidateKind::File => l10n::kind_file_badge(locale),
        CandidateKind::Application => l10n::kind_app_badge(locale),
        CandidateKind::Action => l10n::kind_action_badge(locale),
    }
}

fn primary_row_label(row: &LauncherRow, locale: Locale) -> String {
    if row.command_id.as_deref() == Some("core.files.search") {
        l10n::search(locale)
    } else if matches!(
        row.command_id.as_deref(),
        Some("core.calculator.copy" | "core.snippets.copy" | "core.system.copy_local_ip")
    ) {
        l10n::copy(locale)
    } else if row.is_menu || matches!(row.kind, CandidateKind::File | CandidateKind::Application) {
        l10n::open(locale)
    } else {
        l10n::run(locale)
    }
}

fn extract_hex_color_rgba(row: &LauncherRow) -> Option<u32> {
    let candidates = [Some(row.title.as_ref()), row.subtitle.as_deref()];
    for text in candidates.into_iter().flatten() {
        for token in text.split(|c: char| c.is_whitespace() || c == '·') {
            let Some(hex) = token.strip_prefix('#') else {
                continue;
            };
            if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                if let Ok(rgb) = u32::from_str_radix(hex, 16) {
                    return Some((rgb << 8) | 0xff);
                }
            }
        }
    }
    None
}

fn calculator_leading_tile(row: &LauncherRow, selected: bool) -> AnyElement {
    if let Some(rgba) = extract_hex_color_rgba(row) {
        return div()
            .id("calculator-color-swatch")
            .test_support()
            .flex_none()
            .size(px(metrics::ROW_ICON_SLOT))
            .rounded(px(metrics::ICON_PLATE_RADIUS))
            .bg(gpui_kit::rgba(rgba))
            .border(px(metrics::DIVIDER_WIDTH))
            .border_color(theme::control_border())
            .into_any_element();
    }
    let subtitle = row.subtitle.as_deref().unwrap_or_default();
    let symbol = if subtitle.contains('→') {
        "⇄"
    } else if subtitle.starts_with("UUID") {
        "#"
    } else {
        "="
    };
    let ink = if selected {
        theme::result_detail_ink(selected)
    } else {
        theme::icon_amber()
    };
    components::row_leading_tile(
        selected,
        div()
            .body_text()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(ink)
            .child(symbol),
    )
    .into_any_element()
}

fn row_icon(cache: &mut ApplicationIconCache, row: &LauncherRow, selected: bool) -> AnyElement {
    if row.command_id.as_deref() == Some("core.calculator.copy") {
        return calculator_leading_tile(row, selected);
    }
    if row.kind == CandidateKind::Application {
        let cache_key = row.icon_identity.as_deref().unwrap_or(&row.id);
        if let Some(image) = cache.get(cache_key) {
            return img(image)
                .size(px(metrics::ROW_ICON_SLOT))
                .rounded(px(metrics::ICON_PLATE_RADIUS))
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
    } else if row.icon.eq_ignore_ascii_case("menu") {
        semantic_menu_icon(row)
    } else {
        appearance.glyph
    };
    if appearance.stamp == Some("PDF") {
        components::row_leading_tile(
            selected,
            div()
                .caption_text()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tint)
                .child("PDF"),
        )
        .into_any_element()
    } else {
        components::row_leading_icon_tinted(glyph, tint, selected).into_any_element()
    }
}

fn semantic_menu_icon(row: &LauncherRow) -> IconName {
    let title = row.title.to_lowercase();
    let subtitle = row.subtitle.as_deref().unwrap_or_default().to_lowercase();
    if title.contains("粘贴") || title.contains("paste") {
        IconName::Clipboard
    } else if title.contains("拷贝") || title.contains("复制") || title.contains("copy") {
        IconName::Copy
    } else if title.contains("查找")
        || title.contains("搜索")
        || title.contains("find")
        || title.contains("search")
    {
        IconName::Search
    } else if title.contains("帮助")
        || title.contains("help")
        || subtitle.starts_with("帮助")
        || subtitle.starts_with("help")
    {
        IconName::BookOpen
    } else if title.contains("窗口")
        || title.contains("最小化")
        || title.contains("缩放")
        || title.contains("排在前面")
        || title.contains("四等分")
        || title.contains("window")
        || title.contains("minimize")
        || title.contains("zoom")
        || subtitle.starts_with("窗口")
        || subtitle.starts_with("window")
    {
        IconName::AppWindow
    } else if title.contains("设置")
        || title.contains("偏好")
        || title.contains("settings")
        || title.contains("preferences")
    {
        IconName::SlidersHorizontal
    } else if title.contains("显示")
        || title.contains("视图")
        || title.contains("view")
        || title.contains("show")
        || subtitle.starts_with("显示")
        || subtitle.starts_with("view")
    {
        IconName::Eye
    } else if title.contains("文件")
        || title.contains("打开")
        || title.contains("保存")
        || title.contains("新建")
        || subtitle.starts_with("文件")
        || subtitle.starts_with("file")
    {
        IconName::File
    } else if title.contains("关闭")
        || title.contains("退出")
        || title.contains("close")
        || title.contains("quit")
    {
        IconName::X
    } else {
        IconName::Command
    }
}
