//! Window sizing, placement, and feedback.
use super::*;

impl LauncherView {
    pub(super) fn surface_kind(&self) -> crate::ui::layout::SurfaceKind {
        use crate::ui::layout::SurfaceKind;
        match self.screen {
            Screen::Launcher if self.input_mode == InputMode::Environment => {
                SurfaceKind::CurrentApp
            }
            Screen::Launcher => SurfaceKind::Home,
            Screen::FileSearch => SurfaceKind::FileSearch,
            Screen::ApplicationHistory => SurfaceKind::ApplicationHistory,
            Screen::BrowserWorkbench => SurfaceKind::BrowserWorkbench,
            Screen::Clipboard => SurfaceKind::Clipboard,
            Screen::ClipboardShelf => SurfaceKind::ClipboardShelf,
            Screen::PluginWorkspace => SurfaceKind::JsonWorkspace,
            Screen::WebList => SurfaceKind::Snippets,
            Screen::Tasks => SurfaceKind::Tasks,
            Screen::TextPad => SurfaceKind::TextPad,
            Screen::WebPackages => SurfaceKind::Packages,
            Screen::Settings => SurfaceKind::Settings,
            Screen::UnsupportedTool => SurfaceKind::UnsupportedTool,
        }
    }

    pub(super) fn desired_window_size(&self) -> gpui_kit::Size<gpui_kit::Pixels> {
        if self.screen != Screen::Launcher {
            let loading = match self.screen {
                Screen::FileSearch => self.model.loading,
                Screen::Clipboard | Screen::ClipboardShelf => self.clipboard.model.loading,
                Screen::ApplicationHistory => self.app_history.model.loading,
                Screen::BrowserWorkbench => self.browser.model.loading,
                Screen::WebPackages => self.web_surface.review_loading,
                _ => false,
            };
            let result_count = match self.screen {
                Screen::FileSearch => self.model.rows.len(),
                Screen::Clipboard | Screen::ClipboardShelf => self.clipboard.model.visible_len(),
                Screen::ApplicationHistory => self.app_history.model.items.len(),
                Screen::BrowserWorkbench => self.browser.model.items.len(),
                Screen::WebList => self.web_list.model.items.len(),
                Screen::WebPackages => match self.web_surface.package_tab {
                    crate::launcher::view::web::PackageTab::All => self.package_entry_count(),
                    crate::launcher::view::web::PackageTab::Web => self.web.packages.len(),
                    crate::launcher::view::web::PackageTab::Native => {
                        self.web_surface.native.model.packages.len()
                    }
                },
                Screen::Tasks => self.tasks.model.visible_indices().len(),
                _ => 0,
            };
            let overlay_open = self.page_actions_visible()
                || self.preview.open
                || (self.screen == Screen::Clipboard
                    && self.clipboard.controls.detail_overlay_open)
                || (self.screen == Screen::WebPackages
                    && (self.web_surface.package_review_pending()
                        || self.web_surface.native.uninstall_target.is_some()
                        || self.web_surface.uninstall_target.is_some()));
            let row_height = match self.screen {
                Screen::FileSearch => components::RowDensity::Regular,
                Screen::ClipboardShelf => components::RowDensity::Compact,
                _ => components::RowDensity::Comfortable,
            }
            .height_at(self.reading_scale());
            let spec = crate::ui::layout::layout_for(
                self.surface_kind(),
                crate::ui::layout::LayoutState {
                    loading,
                    result_count,
                    overlay_open,
                    row_height,
                    notice_height: if self.notice.is_some() {
                        metrics::NOTICE_MAX_HEIGHT
                    } else {
                        0.
                    },
                },
                self.reading_scale(),
                None,
            );
            return gpui_kit::size(px(spec.width), px(spec.height));
        }
        if self.root_navigation_open {
            return gpui_kit::size(
                px(LAUNCHER_WIDTH),
                px(self.launcher_input_height()
                    + metrics::DIVIDER_WIDTH
                    + self.root_navigation_height()),
            );
        }
        let (_, max_height) = crate::ui::layout::surface_dimensions(self.surface_kind());
        let height = if !matches!(
            self.home_state.overlay,
            crate::launcher::home_tools::HomeOverlay::None
        ) || self.model.object_actions_active
            || self.preview.open
            || self.web_surface.interaction.is_some()
        {
            max_height
        } else {
            self.launcher_content_height().min(max_height)
        };
        gpui_kit::size(px(LAUNCHER_WIDTH), px(height))
    }

    // Match render_launcher's exact regions and row heights so the window hugs
    // the candidate list without slack or clipped rows.
    fn launcher_content_height(&self) -> f32 {
        const MAX_VISIBLE_LAUNCHER_ROWS: usize = 7;
        let mut height = self.launcher_input_height();
        if self.compact_home() {
            return height;
        }
        let scale = self.reading_scale();
        if self.current_app_target_context().is_some() {
            height += metrics::PAGE_TOOLBAR_HEIGHT;
        }
        if self.has_scope_bar() {
            height += metrics::PAGE_TOOLBAR_HEIGHT;
        }
        if self.result_heading().is_some() {
            height += metrics::SECTION_HEADER_HEIGHT;
        }
        if self.launcher_has_panel() {
            height += if self.model.loading || self.model.rows.is_empty() {
                metrics::PAGE_HEADER_HEIGHT * scale
                    + if self.launcher_empty_action().is_some() {
                        metrics::CONTROL_HEIGHT + metrics::SPACE_XS
                    } else {
                        0.
                    }
            } else {
                self.model.rows.len().min(MAX_VISIBLE_LAUNCHER_ROWS) as f32
                    * self.candidate_row_kind().height_at(scale)
                    + 2. * metrics::LIST_PADDING_Y
            };
        }
        height + self.launcher_notice_height().ceil()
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
        // Remove the launcher footer insets, status indicator, dismiss control, and gaps.
        let width = (window.viewport_size().width
            - px(2. * metrics::SPACE_XL + metrics::NOTICE_TEXT_RESERVE))
        .max(px(1.));
        let font_size = px(metrics::CAPTION_SIZE * self.reading_scale());
        let lines = window.text_system().shape_text(
            SharedString::from(notice),
            font_size,
            &[gpui_kit::TextRun {
                len: notice.len(),
                font: gpui_kit::font(crate::platform::ui_font_family()),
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
        self.measured_notice_height =
            (measured.as_f32() + 2. * metrics::SPACE_SM + metrics::DIVIDER_WIDTH)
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
