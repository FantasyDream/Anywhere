use super::*;
use gpui_kit::component::ActiveTheme as _;

const CAPTION_BUTTON_WIDTH: f32 = 40.0;
const CAPTION_ICON_SIZE: f32 = 12.0;

fn titlebar_caption_button(
    id: &'static str,
    icon: IconName,
    tooltip: String,
) -> gpui_kit::Stateful<Div> {
    div()
        .id(id)
        .w(px(CAPTION_BUTTON_WIDTH))
        .h_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .text_color(theme::secondary())
        .tooltip(components::text_tooltip(tooltip))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(Icon::new(icon).size(px(CAPTION_ICON_SIZE)))
}

#[derive(IntoElement)]
struct WindowTitlebar {
    view: Entity<LauncherView>,
    locale: Locale,
    is_settings: bool,
}

impl RenderOnce for WindowTitlebar {
    fn render(self, window: &mut Window, cx: &mut gpui_kit::App) -> impl IntoElement {
        let resizable = !self.is_settings;
        let drag_band = div()
            .flex_1()
            .h_full()
            .window_control_area(gpui_kit::WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, move |event, window, _| {
                if resizable && event.click_count >= 2 {
                    crate::platform::toggle_window_size(window);
                } else {
                    window.start_window_move();
                }
            });
        let mut bar = div()
            .id("tool-window-titlebar")
            .test_support()
            .h(px(metrics::TITLE_BAR_INSET))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .child(drag_band);

        if crate::platform::WINDOW_CONTROLS
            != crate::platform::WindowControlsStyle::TrailingCaptionButtons
        {
            return bar;
        }

        let minimize_label = l10n::minimize_window(self.locale);
        let resize_label = l10n::toggle_window_size(self.locale);
        let close_label = l10n::close(self.locale);
        let resize_icon = if crate::platform::is_window_maximized(window) {
            IconName::WindowRestore
        } else {
            IconName::WindowMaximize
        };
        let close_hover_bg = cx.theme().danger;
        let close_active_bg = cx.theme().danger_active;
        let close_hover_fg = cx.theme().danger_foreground;
        let close_view = self.view.clone();
        let is_settings = self.is_settings;

        let minimize_button = titlebar_caption_button(
            "product-window-minimize",
            IconName::WindowMinimize,
            minimize_label,
        )
        .hover(|style| style.bg(theme::hover()).text_color(theme::primary()))
        .active(|style| style.bg(theme::selected()).text_color(theme::primary()))
        .on_click(|_, window, cx| {
            cx.stop_propagation();
            window.minimize_window();
        })
        .test_support();

        let close_button =
            titlebar_caption_button("product-window-close", IconName::WindowClose, close_label)
                .hover(move |style| style.bg(close_hover_bg).text_color(close_hover_fg))
                .active(move |style| style.bg(close_active_bg).text_color(close_hover_fg))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    close_view.update(cx, |this, cx| {
                        if is_settings {
                            this.request_dismiss_settings(window, cx);
                        } else if this.screen == Screen::TextPad {
                            this.request_leave_text_pad(window, cx);
                        } else {
                            this.go_back(window, cx);
                        }
                    });
                })
                .test_support();

        let mut controls = div()
            .flex_shrink_0()
            .h_full()
            .flex()
            .items_center()
            .child(minimize_button);
        if resizable {
            let resize_button =
                titlebar_caption_button("product-window-resize", resize_icon, resize_label)
                    .hover(|style| style.bg(theme::hover()).text_color(theme::primary()))
                    .active(|style| style.bg(theme::selected()).text_color(theme::primary()))
                    .on_click(|_, window, cx| {
                        cx.stop_propagation();
                        crate::platform::toggle_window_size(window);
                    })
                    .test_support();
            controls = controls.child(resize_button);
        }
        bar = bar.child(controls.child(close_button));
        bar
    }
}

impl LauncherView {
    pub(super) fn empty_page_state(
        &self,
        title: impl Into<SharedString>,
        detail: Option<String>,
    ) -> AnyElement {
        self.empty_state_with_icon(IconName::Search, title, detail)
    }

    pub(super) fn empty_state_with_icon(
        &self,
        icon: IconName,
        title: impl Into<SharedString>,
        detail: Option<String>,
    ) -> AnyElement {
        components::empty_state(icon, title, detail).into_any_element()
    }

    pub(super) fn render_page_shell(
        &self,
        title: SharedString,
        subtitle: SharedString,
        search: Option<(&Entity<InputState>, &'static str, String)>,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> Div {
        self.render_page_shell_with_trailing(title, subtitle, search, content, None, cx)
    }

    pub(super) fn render_page_shell_with_trailing(
        &self,
        title: SharedString,
        subtitle: SharedString,
        search: Option<(&Entity<InputState>, &'static str, String)>,
        content: AnyElement,
        trailing: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Div {
        let title_area = if let Some((input, id, placeholder)) =
            search.filter(|_| !(self.screen == Screen::FileSearch && self.page_actions_visible()))
        {
            self.page_search_title(title, input, id, placeholder)
        } else {
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(metrics::PAGE_TITLE_GAP))
                .child(
                    div()
                        .truncate()
                        .text_size(px(metrics::PAGE_HEADING_SIZE * self.reading_scale()))
                        .line_height(px(metrics::PAGE_HEADING_LINE_HEIGHT * self.reading_scale()))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::primary())
                        .child(title),
                )
                .when(!subtitle.is_empty(), |element| {
                    element.child(
                        div()
                            .truncate()
                            .caption_text()
                            .text_color(theme::muted())
                            .child(subtitle),
                    )
                })
        };
        let notice = self.notice.clone();
        let notice_kind = self.notice_kind;
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(
                self.kind == ViewKind::Tasks
                    || self.kind == ViewKind::ToolWindow
                    || self.is_settings_surface(),
                |element| element.child(self.render_window_titlebar(cx)),
            )
            .child(self.render_page_header(title_area, trailing, cx))
            .child(if self.kind == ViewKind::ToolWindow {
                Self::full_width_divider()
            } else {
                Self::page_header_divider()
            })
            .when_some(notice, |element, notice| {
                element.child(
                    div()
                        .px(px(metrics::SPACE_XXL))
                        .pt(px(metrics::SPACE_MD))
                        .child(components::notice(notice, notice_kind)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h(px(0.))
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(content),
            )
    }

    pub(super) fn render_action_overlay(&self, panel: AnyElement, cx: &Context<Self>) -> Div {
        let titlebar = if self.kind == ViewKind::Tasks || self.kind == ViewKind::ToolWindow {
            metrics::TITLE_BAR_INSET
        } else {
            0.
        };
        self.render_action_overlay_at(
            panel,
            px(titlebar + metrics::PAGE_HEADER_HEIGHT + metrics::SPACE_XS),
            cx,
        )
    }

    pub(super) fn render_action_overlay_at(
        &self,
        panel: AnyElement,
        top: gpui_kit::Pixels,
        cx: &Context<Self>,
    ) -> Div {
        self.render_action_overlay_box(
            div()
                .absolute()
                .top(top)
                .right(px(metrics::SPACE_XL))
                .max_w_full()
                .child(panel),
            cx,
        )
    }

    pub(super) fn render_action_overlay_box(&self, positioned: Div, cx: &Context<Self>) -> Div {
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("page-action-dismiss")
                    .test_support()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.handle_key("escape", KeyModifiers::default(), window, cx);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            this.handle_key("escape", KeyModifiers::default(), window, cx);
                        }),
                    ),
            )
            .child(positioned)
    }

    pub(super) fn render_window_titlebar(&self, cx: &Context<Self>) -> impl IntoElement {
        WindowTitlebar {
            view: cx.entity(),
            locale: self.locale,
            is_settings: self.is_settings_surface(),
        }
    }

    pub(super) fn page_search_title(
        &self,
        title: SharedString,
        input: &Entity<InputState>,
        id: &'static str,
        placeholder: String,
    ) -> Div {
        let file_search = self.screen == Screen::FileSearch;
        let label = div()
            .truncate()
            .text_size(px(metrics::PAGE_MODE_SIZE))
            .line_height(px(metrics::PAGE_MODE_SIZE * metrics::CAPTION_LINE_HEIGHT))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::secondary())
            .child(title);
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(metrics::PAGE_TITLE_GAP))
            .child(if file_search {
                label
                    .id("launcher-mode-label")
                    .test_support()
                    .into_any_element()
            } else {
                label.into_any_element()
            })
            .child(
                Input::new(input)
                    .id(id)
                    .aria_label(placeholder)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .cleanable(true)
                    .text_size(px(metrics::PAGE_HEADING_SIZE * self.reading_scale()))
                    .line_height(px(metrics::PAGE_HEADING_LINE_HEIGHT * self.reading_scale()))
                    .p(px(0.))
                    .w_full(),
            )
    }

    pub(super) fn render_page_header(
        &self,
        title_area: Div,
        trailing: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let standalone = self.kind != ViewKind::Main;
        let frameless_tool = self.kind == ViewKind::ToolWindow;
        let file_search = self.screen == Screen::FileSearch;
        let back_label = if standalone {
            l10n::close(self.locale)
        } else {
            l10n::back(self.locale)
        };
        let leading = (!frameless_tool).then(|| {
            Button::new(if file_search {
                "file-search-back"
            } else {
                "page-back"
            })
            .ghost()
            .icon(if standalone {
                IconName::X
            } else {
                IconName::ArrowLeft
            })
            .accessibility_label(back_label.clone())
            .tooltip(back_label)
            .on_click(cx.listener(|this, _, window, cx| {
                if this.page_actions_visible() {
                    this.handle_key("escape", KeyModifiers::default(), window, cx);
                    this.focus_active_editor(window, cx);
                } else if this.screen == Screen::TextPad {
                    this.request_leave_text_pad(window, cx);
                } else {
                    this.go_back(window, cx);
                }
            }))
        });
        let header_title: AnyElement = if frameless_tool {
            div()
                .id("tool-window-drag-header")
                .flex_1()
                .min_w(px(0.))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                .child(title_area)
                .into_any_element()
        } else {
            title_area.into_any_element()
        };
        div()
            .id(if file_search {
                "file-search-header"
            } else {
                "page-header"
            })
            .test_support()
            .h(px(metrics::PAGE_HEADER_HEIGHT
                + (self.reading_scale() - 1.)
                    * metrics::PAGE_HEADING_LINE_HEIGHT))
            .flex_shrink_0()
            .px(px(metrics::SPACE_XL))
            .row_centered(metrics::SPACE_MD)
            .children(leading)
            .child(header_title)
            .children(trailing)
    }

    fn full_width_divider() -> Div {
        div()
            .h(px(metrics::DIVIDER_WIDTH))
            .flex_shrink_0()
            .bg(theme::divider())
    }

    pub(super) fn page_header_divider() -> Div {
        Self::full_width_divider().mx(px(metrics::SPACE_XL))
    }

    pub(super) fn render_tool_surface(
        &self,
        id: &'static str,
        key_context: &'static str,
        page: AnyElement,
        panel: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        div()
            .id(id)
            .key_context(key_context)
            .track_focus(&self.surface_focus_handle)
            .on_action(cx.listener(Self::on_action_toggle_object_actions))
            .on_action(cx.listener(Self::on_action_refresh_page))
            .on_action(cx.listener(Self::on_action_focus_search))
            .size_full()
            .relative()
            .child(page)
            .when_some(panel, |page, panel| {
                page.child(self.render_action_overlay(panel, cx))
            })
    }

    pub(super) fn render_scrollable_uniform_list(
        &self,
        id: &'static str,
        count: usize,
        scroll: &gpui_kit::UniformListScrollHandle,
        cx: &mut Context<Self>,
        render_row: impl Fn(&mut Self, usize, &mut Context<Self>) -> AnyElement + 'static,
    ) -> Div {
        self.render_scrollable_uniform_list_inner(id, count, scroll, None, cx, render_row)
    }

    pub(super) fn render_scrollable_uniform_list_with_on_scroll(
        &self,
        id: &'static str,
        count: usize,
        scroll: &gpui_kit::UniformListScrollHandle,
        on_scroll: impl Fn(&mut Self, &gpui_kit::ScrollEvent, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
        render_row: impl Fn(&mut Self, usize, &mut Context<Self>) -> AnyElement + 'static,
    ) -> Div {
        self.render_scrollable_uniform_list_inner(
            id,
            count,
            scroll,
            Some(Box::new(on_scroll)),
            cx,
            render_row,
        )
    }

    #[allow(clippy::type_complexity)]
    fn render_scrollable_uniform_list_inner(
        &self,
        id: &'static str,
        count: usize,
        scroll: &gpui_kit::UniformListScrollHandle,
        on_scroll: Option<
            Box<dyn Fn(&mut Self, &gpui_kit::ScrollEvent, &mut Window, &mut Context<Self>)>,
        >,
        cx: &mut Context<Self>,
        render_row: impl Fn(&mut Self, usize, &mut Context<Self>) -> AnyElement + 'static,
    ) -> Div {
        let mut list = gpui_kit::uniform_list(
            id,
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|index| render_row(this, index, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .size_full()
        .px(px(metrics::LIST_PADDING_X))
        .py(px(metrics::LIST_PADDING_Y))
        .track_scroll(scroll);
        if let Some(on_scroll) = on_scroll {
            list = list.on_scroll(cx.listener(move |this, event, window, cx| {
                on_scroll(this, event, window, cx);
            }));
        }
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .relative()
            .child(list)
            .vertical_scrollbar(&ScrollHandles::base(scroll))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_scrollable_action_popover(
        &self,
        panel_id: &'static str,
        list_id: &'static str,
        title: impl Into<SharedString>,
        row_count: usize,
        scroll: &ScrollHandle,
        status: Option<AnyElement>,
        rows: Vec<AnyElement>,
    ) -> AnyElement {
        let scale = self.reading_scale();
        let available = (metrics::POPOVER_MAX_HEIGHT - metrics::MENU_HEADER_HEIGHT) * scale
            - 2. * metrics::CONTROL_BORDER_WIDTH;
        let list_height = (row_count as f32 * metrics::MENU_ROW_HEIGHT * scale).min(available);
        let list = div()
            .id(list_id)
            .test_support()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(scroll)
            .children(rows);
        components::action_popover_scaled(panel_id, title, self.reading_scale())
            .debug_selector(move || panel_id.into())
            .test_support()
            .when_some(status, |panel, status| panel.child(status))
            .child(
                div()
                    .relative()
                    .h(px(list_height))
                    .min_h_0()
                    .flex_shrink(1.)
                    .child(list)
                    .vertical_scrollbar(scroll),
            )
            .into_any_element()
    }

    pub(super) fn render_row_shortcut_action(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        shortcut: Option<SharedString>,
        on_click: impl Fn(&mut Self, &gpui_kit::ClickEvent, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> AnyElement {
        let label = label.into();
        let tooltip = match &shortcut {
            Some(shortcut) => l10n::shortcut_hint(self.locale, label.as_ref(), shortcut.as_ref()),
            None => label.to_string(),
        };
        components::row_shortcut_action_at(id, label, shortcut, self.reading_scale())
            .test_support()
            .tooltip(components::text_tooltip(tooltip))
            .on_click(cx.listener(move |this, event, window, cx| {
                cx.stop_propagation();
                on_click(this, event, window, cx);
            }))
            .into_any_element()
    }

    pub(super) fn render_row_actions_shortcut(
        &self,
        id: impl Into<SharedString>,
        on_click: impl Fn(&mut Self, &gpui_kit::ClickEvent, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Div {
        div().pl(px(metrics::SPACE_XS)).flex().items_center().child(
            self.render_row_shortcut_action(
                id,
                l10n::actions(self.locale),
                Some(SharedString::from(crate::platform::primary_shortcut_label(
                    "K",
                ))),
                on_click,
                cx,
            ),
        )
    }
}
