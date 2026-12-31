use super::*;
use anywhere_protocol::LauncherState;

fn page_down_needs_more(key: &str, target: usize, count: usize) -> bool {
    key == "pagedown" && target + 1 >= count
}

impl LauncherView {
    pub(in crate::launcher::view) fn request_more_files(
        &mut self,
        keyboard: bool,
        cx: &mut Context<Self>,
    ) {
        if self.screen != Screen::FileSearch
            || self.model.object_actions_active
            || !self
                .model
                .file_search_progress()
                .is_some_and(|progress| progress.next_cursor.is_some())
        {
            return;
        }
        if self.file_search.page_in_flight {
            if keyboard {
                self.remember_file_page_advance();
            }
            return;
        }
        let Some(live) = self.live.clone() else {
            return;
        };
        let receiver = live.load_more_files(self.model.revision);
        self.poll_file_page(receiver, keyboard, cx);
    }

    pub(in crate::launcher::view) fn poll_file_page(
        &mut self,
        receiver: crate::host::HostRequest<Option<Arc<LauncherState>>>,
        keyboard: bool,
        cx: &mut Context<Self>,
    ) {
        let previous_issues = self
            .model
            .file_search_progress()
            .map_or(0, |progress| progress.issue_count);
        self.file_search.page_generation = self.file_search.page_generation.wrapping_add(1);
        let generation = self.file_search.page_generation;
        self.file_search.page_in_flight = true;
        self.file_search.advance_from = None;
        if keyboard {
            self.remember_file_page_advance();
        }
        let revision = self.model.revision;
        let stream_generation = self.live_state.generation;
        let session_id = self.live_state.session_id;

        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.file_search.page_generation {
                    return;
                }
                this.file_search.page_in_flight = false;
                let advance_from = this.file_search.advance_from.take();
                if stream_generation != this.live_state.generation
                    || this.screen != Screen::FileSearch
                    || this.live_state.session_id != session_id
                    || this.model.revision != revision
                {
                    return;
                }

                match result {
                    Ok(Ok(Some(state)))
                        if Some(state.session_id) == session_id
                            && state.revision == revision
                            && state.input == this.model.query =>
                    {
                        if this
                            .live_state
                            .snapshot_gate
                            .as_mut()
                            .is_some_and(|gate| gate.accept(&state))
                        {
                            this.apply_shared_state(state.clone(), cx);
                            this.resize_current_window(cx);
                        }
                        if let Some(progress) = state.file_search.as_deref() {
                            if progress.issue_count > previous_issues
                                && progress.next_cursor.is_none()
                            {
                                let message = progress
                                    .issue_examples
                                    .last()
                                    .cloned()
                                    .unwrap_or_else(|| l10n::partial_results(this.locale));
                                this.set_notice(message, components::NoticeKind::Warning);
                            }
                        }
                        // The follow stream can publish the appended rows before
                        // this reply. Use the current rows in either delivery order.
                        if this.file_search.browsing
                            && !this.model.object_actions_active
                            && advance_from
                                .as_deref()
                                .is_some_and(|id| this.model.selection_id() == Some(id))
                            && this.model.selected + 1 < this.model.rows.len()
                        {
                            this.model.select_next();
                            this.reveal_result_row(this.model.selected);
                            if this.preview.open {
                                this.schedule_selected_preview(cx);
                            }
                        }
                    }
                    Ok(Err(error)) => {
                        this.set_notice(error, components::NoticeKind::Error);
                    }
                    Ok(Ok(_)) => {}
                    Err(_) => this.set_notice(
                        l10n::file_page_load_failed(this.locale),
                        components::NoticeKind::Error,
                    ),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::launcher::view) fn select_file_filter(
        &mut self,
        filter: FileSearchFilter,
        cx: &mut Context<Self>,
    ) {
        if self.file_search.filter != filter {
            self.file_search.filter = filter;
            self.apply_file_filter_change(cx);
        }
    }

    fn apply_file_filter_change(&mut self, cx: &mut Context<Self>) {
        self.model.hide_object_actions();
        self.reset_file_search_browsing(cx);
        self.request_live_update(cx);
        self.notice = None;
        cx.notify();
    }

    fn remember_file_page_advance(&mut self) {
        self.file_search.advance_from = self.model.selection_id().map(str::to_owned);
    }

    pub(in crate::launcher::view) fn handle_file_search_key(
        &mut self,
        input: &crate::launcher::view::input::KeyInput<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modified = input.modifiers.modified;
        if self.model.object_actions_active && self.object_panel.is_some() {
            match input.key {
                "up" if !modified => self.move_object_panel_selection(-1),
                "down" if !modified => self.move_object_panel_selection(1),
                "escape" => self.close_object_panel(window, cx),
                "enter" | "return" => {
                    if !self.activate_object_panel_selection(window, cx) {
                        self.activate_selection(cx);
                    }
                }
                _ => return,
            }
            cx.notify();
            return;
        }
        match input.key {
            "down" if !modified => self.select_file_search(1, cx),
            "up" if !modified => self.select_file_search(-1, cx),
            "enter" | "return" => self.activate_selection(cx),
            "escape" => {
                if self.model.object_actions_active {
                    self.model.hide_object_actions();
                    self.reveal_result_row(self.model.selected);
                    cx.notify();
                } else if !self.model.query.is_empty() {
                    self.reset_file_search_browsing(cx);
                    set_input_value(self.search_input(), "", window, cx);
                    self.model.set_query(String::new());
                    self.request_live_update(cx);
                    cx.notify();
                } else {
                    self.go_back(window, cx);
                }
            }
            "pageup" | "pagedown" => {
                let count = self.model.rows.len();
                if count > 0 {
                    let height = self.scrolls.file_search_base().bounds().size.height;
                    let step = (f32::from(height)
                        / components::RowDensity::Regular.height_at(self.reading_scale()))
                    .floor()
                    .clamp(1., 100.) as usize;
                    let selected = if self.file_search.browsing {
                        self.model.selected
                    } else {
                        0
                    };
                    let target = if input.key == "pageup" {
                        selected.saturating_sub(step)
                    } else {
                        selected.saturating_add(step).min(count - 1)
                    };
                    self.file_search.browsing = true;
                    self.model.selected = target;
                    self.notice = None;
                    let load_more = page_down_needs_more(input.key, target, count);
                    if self.preview.open {
                        self.request_preview(cx);
                    }
                    self.reveal_result_row(target);
                    if load_more {
                        self.request_more_files(true, cx);
                    }
                    cx.notify();
                }
            }
            _ => {}
        }
    }
}

impl LauncherView {
    pub(in crate::launcher::view) fn reset_file_search_browsing(&mut self, cx: &mut Context<Self>) {
        self.file_search.advance_from = None;
        if self.screen != Screen::FileSearch {
            return;
        }
        self.file_search.browsing = false;
        self.model.selected = 0;
        self.close_preview(cx);
    }

    pub(in crate::launcher::view) fn file_search_selection_active(&self) -> bool {
        self.screen == Screen::FileSearch
            && self.file_search.browsing
            && !self.model.object_actions_active
            && self.model.selection_id().is_some()
    }
}

impl LauncherView {
    pub(in crate::launcher::view) fn select_file_search(
        &mut self,
        direction: i8,
        cx: &mut Context<Self>,
    ) {
        if self.model.rows.is_empty() {
            self.file_search.browsing = false;
            return;
        }
        let previous_selection = self.model.selected;
        if self.file_search.browsing {
            if direction < 0 {
                self.model.select_previous();
            } else {
                if self.model.selected + 1 >= self.model.rows.len()
                    && self
                        .model
                        .file_search_progress()
                        .is_some_and(|progress| progress.next_cursor.is_some())
                {
                    self.request_more_files(true, cx);
                    return;
                }
                self.model.select_next();
            }
        } else {
            self.file_search.browsing = true;
            self.model.select_first();
        }
        if self.model.selected != previous_selection {
            self.file_search.advance_from = None;
        }
        self.reveal_result_row(self.model.selected);
        self.notice = None;
        if self.preview.open {
            self.schedule_selected_preview(cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn page_down_load_more_only_triggers_at_the_last_loaded_row() {
        assert!(super::page_down_needs_more("pagedown", 9, 10));
        assert!(!super::page_down_needs_more("pagedown", 8, 10));
        assert!(!super::page_down_needs_more("pageup", 9, 10));
    }
}
