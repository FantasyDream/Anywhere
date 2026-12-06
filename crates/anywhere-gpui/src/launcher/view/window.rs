//! Window sizing, placement, and feedback.
use super::*;

impl LauncherView {
    pub(super) fn desired_window_size(&self) -> gpui_kit::Size<gpui_kit::Pixels> {
        match self.screen {
            Screen::Settings => {
                return gpui_kit::size(px(LAUNCHER_WIDTH), px(SETTINGS_HEIGHT));
            }
            Screen::Clipboard => return gpui_kit::size(px(LAUNCHER_WIDTH), px(600.)),
            Screen::ApplicationHistory => return gpui_kit::size(px(760.), px(520.)),
            Screen::BrowserWorkbench => {
                return gpui_kit::size(px(LAUNCHER_WIDTH), px(SETTINGS_HEIGHT));
            }
            Screen::WebList => {
                return gpui_kit::size(px(LAUNCHER_WIDTH), px(SETTINGS_HEIGHT));
            }
            Screen::WebTool => {
                return gpui_kit::size(
                    px(crate::ui::TASKS_WINDOW_WIDTH),
                    px(crate::ui::TASKS_WINDOW_HEIGHT),
                );
            }
            Screen::WebPackages | Screen::UnsupportedTool => {
                return gpui_kit::size(px(LAUNCHER_WIDTH), px(480.));
            }
            Screen::ClipboardShelf => {
                return gpui_kit::size(px(480.), px(520.));
            }
            Screen::Tasks => {
                return gpui_kit::size(
                    px(crate::ui::TASKS_WINDOW_WIDTH),
                    px(crate::ui::TASKS_WINDOW_HEIGHT),
                );
            }
            Screen::FileSearch => {
                return gpui_kit::size(px(LAUNCHER_WIDTH), px(600.));
            }
            Screen::Launcher => {}
        }
        if self.root_navigation_open {
            return gpui_kit::size(
                px(LAUNCHER_WIDTH),
                px(self.launcher_input_height()
                    + metrics::DIVIDER_WIDTH
                    + self.root_navigation_height()),
            );
        }
        let has_controls = self.has_scope_bar();
        let has_panel = self.launcher_has_panel();
        let rows_height = if !self.model.rows.is_empty() {
            self.model.rows.len() as f32
                * components::RowDensity::Regular.height_at(self.reading_scale())
                + 8.0
        } else {
            64.0
        };
        let scope_height = if has_controls {
            metrics::PAGE_TOOLBAR_HEIGHT
        } else {
            0.0
        };
        let notice_height = self.launcher_notice_height();
        let heading_height = if self.result_heading().is_some() {
            24.0
        } else {
            0.0
        };
        let panel_divider = if has_panel || has_controls {
            metrics::DIVIDER_WIDTH
        } else {
            0.0
        };
        let height = (self.launcher_input_height()
            + scope_height
            + panel_divider
            + heading_height
            + notice_height)
            + if has_panel { rows_height } else { 0.0 };
        let mut height = height.clamp(self.launcher_input_height(), 520.0);
        if self.web_surface.interaction.is_some() {
            height = height.max(300.0);
        }
        gpui_kit::size(px(LAUNCHER_WIDTH), px(height))
    }

    pub(super) fn effective_window_size(
        &self,
        window: &Window,
        cx: &gpui_kit::App,
    ) -> gpui_kit::Size<gpui_kit::Pixels> {
        if let Some(size) = self.object_panel_window_size(window) {
            return size;
        }
        let natural = self.desired_window_size();
        let available = window
            .display(cx)
            .map(|display| display.visible_bounds().size)
            .unwrap_or(natural);
        effective_window_size(natural, available)
    }

    pub(super) fn launcher_notice_height(&self) -> f32 {
        if self.notice.is_some() {
            self.measured_notice_height
        } else {
            0.
        }
    }

    pub(super) fn measure_launcher_notice(&mut self, window: &Window) {
        if self.screen != Screen::Launcher {
            return;
        }
        let Some(notice) = self.notice.as_deref() else {
            return;
        };
        // Remove the launcher inset, notice padding, status icon and its gap.
        let width = (window.viewport_size().width
            - px(2. * metrics::SPACE_XL + metrics::NOTICE_TEXT_RESERVE))
        .max(px(1.));
        let font_size = px(metrics::LABEL_SIZE * self.reading_scale());
        let lines = window.text_system().shape_text(
            SharedString::from(notice),
            font_size,
            &[gpui_kit::TextRun {
                len: notice.len(),
                font: gpui_kit::font(fonts::FONT_UI),
                color: theme::primary(),
                ..Default::default()
            }],
            Some(width),
            Some(6),
        );
        let line_height = font_size * metrics::NOTICE_LINE_HEIGHT;
        let measured = lines.map_or(line_height, |lines| {
            lines.iter().map(|line| line.size(line_height).height).sum()
        });
        self.measured_notice_height = (measured.as_f32() + 2. * metrics::SPACE_MD)
            .clamp(metrics::NOTICE_MIN_HEIGHT, metrics::NOTICE_MAX_HEIGHT);
    }

    pub(super) fn set_notice(&mut self, message: impl Into<String>, kind: components::NoticeKind) {
        self.notice = Some(message.into());
        self.notice_kind = kind;
    }

    pub(super) fn clear_notice(&mut self) {
        self.notice = None;
        self.notice_kind = components::NoticeKind::Warning;
    }

    pub(super) fn copy_text_with_feedback(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        self.show_hud_toast(
            l10n::copied(self.locale),
            IconName::Check,
            components::NoticeKind::Success,
            cx,
        );
    }

    pub(super) fn show_hud_toast(
        &mut self,
        message: impl Into<String>,
        icon: IconName,
        kind: components::NoticeKind,
        cx: &mut Context<Self>,
    ) {
        self.hud_toast.generation = self.hud_toast.generation.wrapping_add(1);
        let generation = self.hud_toast.generation;
        self.hud_toast.message = Some(message.into());
        self.hud_toast.icon = Some(icon);
        self.hud_toast.kind = kind;
        self.hud_toast.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1600))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.hud_toast.generation == generation {
                    this.hud_toast.message = None;
                    this.hud_toast.icon = None;
                    this.hud_toast.task = None;
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn sync_launcher_window_after_render(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.presence.resize_pending || !self.should_sync_launcher_size() {
            return;
        }
        if self.kind == ViewKind::ToolWindow {
            return;
        }
        let size = self.effective_window_size(window, cx);
        if window_size_changed(window.bounds().size, size) {
            self.resize_current_window(cx);
        }
    }
}
