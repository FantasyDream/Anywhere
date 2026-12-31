use super::*;

impl LauncherView {
    pub fn clipboard_shelf(
        window: &mut Window,
        cx: &mut Context<Self>,
        live: Arc<LiveLauncher>,
        locale: Locale,
    ) -> Self {
        let view = Self::build_standalone(
            window,
            cx,
            live,
            locale,
            ViewKind::ClipboardShelf,
            Screen::ClipboardShelf,
        );
        view.clipboard.focus_input(window, cx);
        view
    }

    pub fn initialize_clipboard_shelf(&mut self, cx: &mut Context<Self>) {
        tracing::debug!("clipboard_shelf_initial_snapshot_requested");
        self.request_clipboard_search(cx);
        cx.notify();
    }

    pub(in crate::launcher::view) fn render_clipboard_shelf(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.clipboard.controls.sync_thumbnail_atlas(window);
        let title = l10n::clipboard_shelf(self.locale);
        let status = self.clipboard.model.status.as_ref().and_then(|status| {
            if !status.available {
                Some(l10n::unavailable(self.locale))
            } else if !status.recording_enabled {
                Some(l10n::disabled(self.locale))
            } else if status.paused_until_ms.is_some() {
                Some(l10n::paused(self.locale))
            } else {
                None
            }
        });
        let title = match status {
            Some(status) => format!("{title} · {status}"),
            None => title,
        };
        let actions_open = self.clipboard.model.actions_open;

        let body = self.render_shelf_body(cx);
        let delete = self
            .clipboard
            .model
            .delete_pending
            .map(|item_id| self.render_clipboard_delete_confirmation(item_id, window, cx));

        let notice = self
            .notice
            .clone()
            .or_else(|| self.clipboard.model.notice_text(self.locale));
        div()
            .id("clipboard-shelf-surface")
            .key_context("ClipboardShelf")
            .track_focus(&self.surface_focus_handle)
            .on_action(cx.listener(Self::on_action_toggle_preview))
            .on_action(cx.listener(Self::on_action_close_preview_to_editor))
            .on_action(cx.listener(Self::on_action_toggle_object_actions))
            .on_action(cx.listener(Self::on_action_refresh_page))
            .on_action(cx.listener(Self::on_action_focus_search))
            .on_action(cx.listener(Self::on_action_delete_shelf_item))
            .on_action(cx.listener(Self::on_action_copy_and_return))
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_window_titlebar(cx))
            .child(
                div()
                    .h(px(metrics::ROW_HEIGHT))
                    .flex_shrink_0()
                    .px(px(metrics::SPACE_XL))
                    .row_centered(metrics::SPACE_MD)
                    .when(actions_open, |header| {
                        header.child(
                            Button::new("shelf-back-to-items")
                                .ghost()
                                .icon(IconName::ArrowLeft)
                                .accessibility_label(l10n::back_esc(self.locale))
                                .tooltip(l10n::back_esc(self.locale))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_clipboard_actions(cx);
                                    this.focus_active_editor(window, cx);
                                })),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .justify_center()
                            .gap(px(metrics::ROW_INSET_Y_COMPACT))
                            .child(
                                div()
                                    .id("shelf-drag-region")
                                    .test_support()
                                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                                        window.start_window_move()
                                    })
                                    .truncate()
                                    .text_size(px(metrics::PAGE_MODE_SIZE))
                                    .line_height(px(
                                        metrics::PAGE_MODE_SIZE * metrics::CAPTION_LINE_HEIGHT
                                    ))
                                    .text_color(theme::muted())
                                    .child(title),
                            )
                            .when_some(self.clipboard.editor(), |parent, input| {
                                parent.child(
                                    div().h(px(30.)).min_w_0().child(
                                        Input::new(input)
                                            .id("clipboard-shelf-search")
                                            .aria_label(l10n::search_clipboard(self.locale))
                                            .appearance(false)
                                            .bordered(false)
                                            .focus_bordered(false)
                                            .cleanable(true)
                                            .text_size(px(metrics::HEADING_SIZE))
                                            .p_0()
                                            .w_full(),
                                    ),
                                )
                            }),
                    )
                    .when(
                        !actions_open && self.clipboard.model.visible_len() == 0,
                        |element| {
                            element.child(
                                components::flat_pill_button("shelf-refresh")
                                    .icon(IconName::RefreshCw)
                                    .accessibility_label(l10n::refresh(self.locale))
                                    .tooltip(l10n::shortcut_hint(
                                        self.locale,
                                        &l10n::refresh(self.locale),
                                        &crate::platform::primary_shortcut_label("R"),
                                    ))
                                    .disabled(self.clipboard.model.loading)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.request_clipboard_search(cx)
                                    })),
                            )
                        },
                    ),
            )
            .child(Self::page_header_divider())
            .when_some(notice, |element, notice| {
                element.child(
                    div()
                        .px(px(metrics::SPACE_XXL))
                        .pt(px(metrics::SPACE_MD))
                        .child(components::notice(notice, self.notice_kind)),
                )
            })
            .child(body)
            .children(delete)
            .into_any_element()
    }

    fn render_shelf_body(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.clipboard.model.actions_open {
            return self.render_shelf_actions_body(cx);
        }
        let visible_len = self.clipboard.model.visible_len();
        if visible_len == 0 {
            return if self.clipboard.model.loading {
                components::loading_state(l10n::searching(self.locale)).into_any_element()
            } else {
                components::empty_state(
                    IconName::ClipboardList,
                    if self.clipboard.model.query.trim().is_empty() {
                        l10n::no_saved_entries(self.locale)
                    } else {
                        l10n::no_matching_entries(self.locale)
                    },
                    self.clipboard
                        .model
                        .query
                        .trim()
                        .is_empty()
                        .then(|| l10n::manage_recording_in_settings_clipboard(self.locale)),
                )
                .into_any_element()
            };
        }
        self.render_scrollable_uniform_list(
            "clipboard-shelf-list",
            visible_len,
            &self.clipboard.controls.shelf_scroll,
            cx,
            |this, index, cx| this.render_clipboard_row(Screen::ClipboardShelf, index, cx),
        )
        .into_any_element()
    }

    pub(in crate::launcher::view) fn render_clipboard_delete_confirmation(
        &mut self,
        delete_id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cancel_focus = self.clipboard.controls.delete_cancel_focus.clone();
        let confirm_focus = self.clipboard.controls.delete_confirm_focus.clone();
        let already_focused = cancel_focus
            .as_ref()
            .is_some_and(|handle| handle.is_focused(window))
            || confirm_focus
                .as_ref()
                .is_some_and(|handle| handle.is_focused(window));
        if self.clipboard.controls.delete_return_focus.is_none() {
            if let Some(focused) = window.focused(cx).filter(|focused| {
                cancel_focus.as_ref() != Some(focused) && confirm_focus.as_ref() != Some(focused)
            }) {
                self.clipboard.controls.delete_return_focus = Some(focused);
            }
        }
        if !already_focused {
            let target = if self.clipboard.model.delete_confirm_selected {
                confirm_focus.clone()
            } else {
                cancel_focus.clone()
            };
            if let Some(target) = target {
                cx.defer_in(window, move |this, window, cx| {
                    if this.clipboard.model.delete_pending == Some(delete_id) {
                        target.focus(window, cx);
                    }
                });
            }
        }
        let scale = self.reading_scale();
        if self.screen == Screen::ClipboardShelf
            && self
                .clipboard
                .model
                .selected_item()
                .is_some_and(|item| item.id == delete_id && item.kind == "image")
        {
            self.sync_clipboard_inspector(cx);
        }
        let detail = self
            .clipboard
            .model
            .items()
            .iter()
            .find(|item| item.id == delete_id)
            .map(|item| {
                if item.kind != "image" {
                    return div()
                        .truncate()
                        .caption_text_scaled(scale)
                        .text_color(theme::muted())
                        .child(rows::clipboard_display_summary(self.locale, item))
                        .into_any_element();
                }
                let thumbnail = self
                    .clipboard
                    .controls
                    .inspector
                    .as_ref()
                    .filter(|state| state.item_id == delete_id)
                    .and_then(|state| state.thumbnail.as_ref());
                div()
                    .row_centered(metrics::SPACE_SM)
                    .when_some(thumbnail, |row, thumb| {
                        row.child(
                            img(thumb.image.clone())
                                .size(px(52.))
                                .flex_none()
                                .object_fit(ObjectFit::Contain),
                        )
                    })
                    .child(Self::render_clipboard_inspector_metadata(
                        self.locale,
                        item,
                        thumbnail,
                    ))
                    .into_any_element()
            });
        let cancel = Button::new("shelf-delete-cancel")
            .secondary()
            .when_some(cancel_focus, |button, focus| button.track_focus(&focus))
            .selected(!self.clipboard.model.delete_confirm_selected)
            .accessibility_label(l10n::cancel(self.locale))
            .label(l10n::cancel(self.locale))
            .child(components::keycap_scaled("Esc", self.reading_scale()))
            .on_click(cx.listener(|this, _, window, cx| {
                this.dismiss_clipboard_delete(window, cx);
            }));
        let confirm = Button::new("shelf-delete-confirm")
            .danger()
            .when_some(confirm_focus, |button, focus| button.track_focus(&focus))
            .selected(self.clipboard.model.delete_confirm_selected)
            .label(l10n::delete_entry(self.locale))
            .on_click(cx.listener(|this, _, window, cx| {
                this.confirm_clipboard_delete(cx);
                this.dismiss_clipboard_delete(window, cx);
            }));
        components::modal_shell_scaled(
            "shelf-delete-dialog",
            IconName::Trash,
            theme::danger(),
            l10n::shelf_delete_title(self.locale),
            l10n::shelf_delete_description(self.locale),
            detail,
            div()
                .flex()
                .justify_end()
                .p(px(metrics::SPACE_LG))
                .gap(px(metrics::SPACE_SM))
                .items_center()
                .child(components::dialog_navigation_hint(
                    self.locale,
                    self.reading_scale(),
                ))
                .child(cancel)
                .child(confirm),
            scale,
        )
    }

    fn render_shelf_actions_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let target = self.clipboard.model.action_target.and_then(|id| {
            self.clipboard
                .model
                .items()
                .iter()
                .find(|item| item.id == id)
        });
        let title = target
            .map(|item| item.summary.clone())
            .unwrap_or_else(|| l10n::actions(self.locale));
        let actions = clipboard_actions_for(self.screen, target, true);
        components::action_candidates("shelf-action-candidates", title)
            .children(actions.into_iter().enumerate().map(|(index, kind)| {
                let (icon, label, shortcut) = match kind {
                    ClipboardActionKind::Copy => {
                        (IconName::Copy, l10n::copy(self.locale), String::new())
                    }
                    ClipboardActionKind::CopyAndReturn => (
                        IconName::CornerUpLeft,
                        l10n::shelf_copy_and_return(self.locale),
                        "↵".to_owned(),
                    ),
                    ClipboardActionKind::Preview => {
                        (IconName::Eye, l10n::preview(self.locale), "␣".to_owned())
                    }
                    ClipboardActionKind::OpenInJsonWorkspace => (
                        IconName::Braces,
                        l10n::open_in_json_workspace(self.locale),
                        String::new(),
                    ),
                    ClipboardActionKind::Delete => (
                        IconName::Trash,
                        l10n::delete_entry(self.locale),
                        crate::platform::primary_shortcut_label("Shift+Backspace"),
                    ),
                    ClipboardActionKind::Refresh => (
                        IconName::RefreshCw,
                        l10n::refresh(self.locale),
                        crate::platform::primary_shortcut_label("R"),
                    ),
                    ClipboardActionKind::Details => {
                        (IconName::Info, l10n::details(self.locale), String::new())
                    }
                };
                let mut row = components::ListRow::new(format!("shelf-action-{index}"))
                    .density(components::RowDensity::Compact)
                    .text_scale(self.reading_scale())
                    .selected(self.clipboard.model.action_selected == index)
                    .leading(Icon::new(icon).size(px(metrics::ICON_SIZE)).text_color(
                        if kind == ClipboardActionKind::Delete {
                            theme::danger()
                        } else {
                            theme::secondary()
                        },
                    ))
                    .title(label);
                if !shortcut.is_empty() {
                    row = row.trailing(
                        div()
                            .flex_none()
                            .pl(px(metrics::SPACE_XS))
                            .text_size(px(metrics::CAPTION_SIZE * self.reading_scale()))
                            .text_color(theme::muted())
                            .child(shortcut),
                    );
                }
                row.build().test_support().on_click(
                    cx.listener(move |view, _, _, cx| view.execute_clipboard_action_kind(kind, cx)),
                )
            }))
            .into_any_element()
    }
}
