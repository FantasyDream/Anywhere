use super::*;
use anywhere_protocol::native_bridge::{NativeSelection, NativeTokenKind};
use gpui_kit::component::input::TextDecoration;
use gpui_kit::HighlightStyle;

pub(crate) struct PluginWorkspaceControls {
    pub(crate) source: Entity<TextareaState>,
    pub(crate) output: Entity<TextareaState>,
    pub(crate) formula: Entity<InputState>,
    _source_subscription: Subscription,
    _formula_subscription: Subscription,
    _source_observation: Subscription,
    _formula_observation: Subscription,
    composition_seen: std::rc::Rc<std::cell::Cell<bool>>,
    pub(super) last_decorations: std::cell::RefCell<Vec<adapter::Decoration>>,
    last_output_decorations: std::cell::RefCell<Vec<adapter::Decoration>>,
    last_snapshot_selection: std::cell::RefCell<Option<NativeSelection>>,
}

impl LauncherView {
    pub(crate) fn ensure_plugin_workspace_controls(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.plugin_workspace.controls.is_some() {
            return;
        }
        let locale = self.locale;
        let sync_guard = self.plugin_workspace.sync_guard.clone();
        let source = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder(l10n::workspace_input_placeholder(locale))
        });
        let output = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder(l10n::workspace_output_placeholder(locale))
        });
        let formula = cx.new(|cx| {
            InputState::new(window, cx).placeholder(l10n::workspace_formula_placeholder(locale))
        });
        let composition_seen = std::rc::Rc::new(std::cell::Cell::new(false));

        let source_guard = sync_guard.clone();
        let source_subscription = cx.subscribe(
            &source,
            move |this: &mut Self, source, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change)
                    || source_guard.get()
                    || this.screen != Screen::PluginWorkspace
                {
                    return;
                }
                let text = source.read(cx).value().to_string();
                let range = source.read(cx).selected_range();
                let reversed = source.read(cx).is_selection_reversed();
                this.plugin_workspace_source_changed(text, range, reversed, cx);
            },
        );
        let source_observation_guard = sync_guard.clone();
        let source_observation_seen = composition_seen.clone();
        let source_observation = cx.observe(&source, move |this, source, cx| {
            if source_observation_guard.get()
                || this.screen != Screen::PluginWorkspace
                || !this.presence.presented
            {
                return;
            }
            if source.read(cx).is_composing() {
                source_observation_seen.set(true);
                if !this.plugin_workspace.model.composing {
                    this.schedule_plugin_workspace_composition_sync(cx);
                }
            } else if source_observation_seen.get() {
                this.schedule_plugin_workspace_composition_sync(cx);
            }
        });
        let formula_observation_guard = sync_guard.clone();
        let formula_observation_seen = composition_seen.clone();
        let formula_observation = cx.observe(&formula, move |this, formula, cx| {
            if formula_observation_guard.get()
                || this.screen != Screen::PluginWorkspace
                || !this.presence.presented
            {
                return;
            }
            if formula.read(cx).is_composing() {
                formula_observation_seen.set(true);
                if !this.plugin_workspace.model.composing {
                    this.schedule_plugin_workspace_composition_sync(cx);
                }
            } else if formula_observation_seen.get() {
                this.schedule_plugin_workspace_composition_sync(cx);
            }
        });
        let formula_guard = sync_guard.clone();
        let formula_subscription = cx.subscribe(
            &formula,
            move |this: &mut Self, formula, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change)
                    || formula_guard.get()
                    || this.screen != Screen::PluginWorkspace
                {
                    return;
                }
                let value = formula.read(cx).value().to_string();
                this.plugin_workspace_formula_changed(value, cx);
            },
        );

        self.plugin_workspace.controls = Some(PluginWorkspaceControls {
            source,
            output,
            formula,
            _source_subscription: source_subscription,
            _formula_subscription: formula_subscription,
            _source_observation: source_observation,
            _formula_observation: formula_observation,
            composition_seen,
            last_decorations: std::cell::RefCell::new(Vec::new()),
            last_output_decorations: std::cell::RefCell::new(Vec::new()),
            last_snapshot_selection: std::cell::RefCell::new(None),
        });
    }

    pub(crate) fn plugin_workspace_controls(&self) -> Option<&PluginWorkspaceControls> {
        self.plugin_workspace.controls.as_ref()
    }

    pub(crate) fn plugin_workspace_focused_pane(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> PluginWorkspacePane {
        let Some(controls) = self.plugin_workspace_controls() else {
            return PluginWorkspacePane::Input;
        };
        if controls
            .formula
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            PluginWorkspacePane::Formula
        } else if controls.output.read(cx).focus_handle(cx).is_focused(window) {
            PluginWorkspacePane::Output
        } else {
            PluginWorkspacePane::Input
        }
    }

    pub(crate) fn plugin_workspace_is_composing(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(controls) = self.plugin_workspace_controls() else {
            return false;
        };
        let source = controls.source.clone();
        let formula = controls.formula.clone();
        let source_composing = source.update(cx, |state, cx| {
            gpui_kit::EntityInputHandler::marked_text_range(state, window, cx).is_some()
        });
        let formula_composing = formula.update(cx, |state, cx| {
            gpui_kit::EntityInputHandler::marked_text_range(state, window, cx).is_some()
        });
        source_composing || formula_composing
    }

    pub(crate) fn schedule_plugin_workspace_composition_sync(&mut self, cx: &mut Context<Self>) {
        self.defer_on_window(cx, |this, window, cx| {
            this.sync_plugin_workspace_composition(window, cx);
        });
    }

    pub(crate) fn sync_plugin_workspace_composition(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.screen != Screen::PluginWorkspace || !self.presence.presented {
            return;
        }
        let composing = self.plugin_workspace_is_composing(window, cx);
        self.set_plugin_workspace_composing(composing, cx);
    }

    pub(crate) fn set_plugin_workspace_composing(
        &mut self,
        composing: bool,
        cx: &mut Context<Self>,
    ) {
        let was_composing = self.plugin_workspace.model.composing;
        let previous = self.plugin_workspace.model.composing_reported;
        let composition_seen = self
            .plugin_workspace
            .controls
            .as_ref()
            .is_some_and(|controls| controls.composition_seen.get());

        if composing && !was_composing {
            let model = &self.plugin_workspace.model;
            let resume = model.has_unfinished_compute()
                || model.auto_compute_due
                || model.manual_compute_pending
                || model.compute_in_flight.is_some();
            self.plugin_workspace.model.resume_compute_after_composition = resume;
        }
        let resume_compute = if composing {
            false
        } else {
            std::mem::take(&mut self.plugin_workspace.model.resume_compute_after_composition)
        };
        if !composing {
            if let Some(controls) = self.plugin_workspace.controls.as_mut() {
                controls.composition_seen.set(false);
            }
        }

        self.plugin_workspace.model.composing = composing;
        let reported = previous != Some(composing);
        if reported {
            self.plugin_workspace.model.composing_reported = Some(composing);
        }

        let mut receiver = None;
        if reported && !(previous.is_none() && !composing) {
            if composing {
                self.plugin_workspace.pending.cancel();
                self.plugin_workspace.model.auto_compute_due = false;
            }
            if let (Some(live), Some(invocation_id)) = (
                self.live.clone(),
                self.plugin_workspace
                    .model
                    .invocation_id()
                    .map(str::to_owned),
            ) {
                let expected_invocation = invocation_id.clone();
                let generation = self
                    .plugin_workspace
                    .model
                    .workspace()
                    .map(|ws| ws.generation);
                receiver = Some((
                    live.native_workspace_set_composing(invocation_id, composing),
                    expected_invocation,
                    generation,
                ));
            }
        }

        let reconciled = if !composing && (was_composing || composition_seen) {
            self.reconcile_plugin_workspace_after_composition(cx)
        } else {
            false
        };

        if let Some((receiver, expected_invocation, generation)) = receiver {
            let should_resume = !composing && resume_compute && !reconciled;
            self.poll_plugin_workspace_request(
                receiver,
                move |this, result, cx| {
                    if let Err(error) = result {
                        this.plugin_workspace.model.show_error(error);
                    } else if !composing
                        && this.screen == Screen::PluginWorkspace
                        && this.presence.presented
                        && this.plugin_workspace.model.workspace().is_some_and(|ws| {
                            ws.invocation_id == expected_invocation
                                && Some(ws.generation) == generation
                        })
                    {
                        if should_resume {
                            this.schedule_plugin_workspace_automatic_compute(cx);
                        }
                        this.maybe_run_plugin_workspace_compute(cx);
                    }
                    cx.notify();
                },
                cx,
            );
        } else if !composing && resume_compute && !reconciled {
            self.schedule_plugin_workspace_automatic_compute(cx);
        }
        cx.notify();
    }

    fn reconcile_plugin_workspace_after_composition(&mut self, cx: &mut Context<Self>) -> bool {
        let source_change = {
            let Some(workspace) = self.plugin_workspace.model.workspace() else {
                return false;
            };
            let Some(controls) = self.plugin_workspace.controls.as_ref() else {
                return false;
            };
            let source = controls.source.read(cx);
            let value = source.value();
            if value.as_ref() == workspace.input.as_str() {
                None
            } else {
                Some((
                    value.to_string(),
                    source.selected_range(),
                    source.is_selection_reversed(),
                ))
            }
        };
        let mut changed = false;
        if let Some((text, range, reversed)) = source_change {
            self.plugin_workspace_source_changed(text, range, reversed, cx);
            changed = true;
        }

        let formula_change = {
            let Some(workspace) = self.plugin_workspace.model.workspace() else {
                return changed;
            };
            let Some(controls) = self.plugin_workspace.controls.as_ref() else {
                return changed;
            };
            let value = controls.formula.read(cx).value();
            if value.as_ref() == workspace.formula.as_str() {
                None
            } else {
                Some(value.to_string())
            }
        };
        if let Some(formula) = formula_change {
            self.plugin_workspace_formula_changed(formula, cx);
            changed = true;
        }
        changed
    }

    pub(crate) fn focus_plugin_workspace_source(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(source) = self
            .plugin_workspace_controls()
            .map(|controls| controls.source.clone())
        {
            source.update(cx, |source, cx| source.focus(window, cx));
        }
    }

    pub(crate) fn focus_plugin_workspace_formula(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(formula) = self
            .plugin_workspace_controls()
            .map(|controls| controls.formula.clone())
        {
            formula.update(cx, |formula, cx| formula.focus(window, cx));
        }
    }

    pub(crate) fn focus_plugin_workspace_default_pane(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.plugin_workspace.model.pane {
            PluginWorkspacePane::Formula => self.focus_plugin_workspace_formula(window, cx),
            PluginWorkspacePane::Input | PluginWorkspacePane::Output => {
                self.focus_plugin_workspace_source(window, cx)
            }
        }
    }

    pub(crate) fn clear_cached_editor_decorations(&self) {
        if let Some(controls) = self.plugin_workspace_controls() {
            controls.last_decorations.borrow_mut().clear();
            controls.last_output_decorations.borrow_mut().clear();
        }
    }

    pub(crate) fn apply_plugin_workspace_snapshot_to_editors(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let started = std::time::Instant::now();
        self.ensure_plugin_workspace_controls(window, cx);
        let decorations = self.plugin_workspace.model.decorations();
        let output_decorations = self.plugin_workspace.model.output_decorations();
        let Some(workspace) = self.plugin_workspace.model.workspace() else {
            return;
        };
        let controls = self
            .plugin_workspace
            .controls
            .as_ref()
            .expect("controls created above");
        let source = controls.source.clone();
        let output = controls.output.clone();
        let formula = controls.formula.clone();
        let decorations_changed = *controls.last_decorations.borrow() != decorations;
        let output_decorations_changed =
            *controls.last_output_decorations.borrow() != output_decorations;
        let desired = workspace.selection;
        let snapshot_selection_changed =
            controls.last_snapshot_selection.borrow().as_ref() != Some(&desired);
        if decorations_changed {
            *controls.last_decorations.borrow_mut() = decorations.clone();
        }
        if output_decorations_changed {
            *controls.last_output_decorations.borrow_mut() = output_decorations.clone();
        }
        *controls.last_snapshot_selection.borrow_mut() = Some(desired);

        let input_bytes = workspace.input.len();
        let output_str = workspace.output.as_deref().unwrap_or("");
        let output_bytes = output_str.len();
        let span_count = workspace.spans.len();
        let output_span_count = workspace.output_spans.len();
        let (input_changed, next_input, selection_to_apply) = {
            let state = source.read(cx);
            let input_changed = state.value().as_ref() != workspace.input.as_str();
            let next_input = input_changed.then(|| workspace.input.clone());
            let selection_to_apply = if input_changed || snapshot_selection_changed {
                let current = model::selection_from_text(
                    &workspace.input,
                    state.selected_range(),
                    state.is_selection_reversed(),
                );
                if current != desired {
                    model::selected_range_for_snapshot(&workspace.input, &desired)
                } else {
                    None
                }
            } else {
                None
            };
            (input_changed, next_input, selection_to_apply)
        };
        let next_output =
            (output.read(cx).value().as_ref() != output_str).then(|| output_str.to_owned());
        let output_changed = next_output.is_some();
        let next_formula = (formula.read(cx).value().as_ref() != workspace.formula.as_str())
            .then(|| workspace.formula.clone());

        let sync_guard = self.plugin_workspace.sync_guard.clone();
        sync_guard.set(true);
        if next_input.is_some() || decorations_changed || selection_to_apply.is_some() {
            source.update(cx, |state, cx| {
                if let Some(next_input) = next_input {
                    let scroll = state.scroll_offset();
                    state.replace_all(next_input, window, cx);
                    state.set_scroll_offset(scroll, cx);
                }
                if input_changed || decorations_changed {
                    state.set_decorations(text_decorations(decorations), cx);
                }
                if let Some((range, reversed)) = selection_to_apply {
                    state.set_selected_range_with_direction(range, reversed, cx);
                }
            });
        }
        if next_output.is_some() || output_decorations_changed {
            output.update(cx, |state, cx| {
                if let Some(next_output) = next_output {
                    let scroll = state.scroll_offset();
                    state.replace_all(next_output, window, cx);
                    state.set_scroll_offset(scroll, cx);
                }
                if output_changed || output_decorations_changed {
                    state.set_decorations(text_decorations(output_decorations), cx);
                }
            });
        }
        if let Some(next_formula) = next_formula {
            formula.update(cx, |state, cx| {
                state.set_value(next_formula, window, cx);
            });
        }
        let guard = sync_guard.clone();
        cx.defer(move |_| guard.set(false));
        tracing::debug!(
            input_bytes,
            output_bytes,
            span_count,
            output_span_count,
            input_changed,
            output_changed,
            decorations_changed,
            output_decorations_changed,
            install_us = started.elapsed().as_micros() as u64,
            "plugin workspace editor snapshot install"
        );
    }

    pub(crate) fn refresh_plugin_workspace_placeholders(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.locale;
        if let Some(controls) = self.plugin_workspace_controls() {
            let source = controls.source.clone();
            let output = controls.output.clone();
            let formula = controls.formula.clone();
            source.update(cx, |state, cx| {
                state.set_placeholder(l10n::workspace_input_placeholder(locale), window, cx)
            });
            output.update(cx, |state, cx| {
                state.set_placeholder(l10n::workspace_output_placeholder(locale), window, cx)
            });
            formula.update(cx, |state, cx| {
                state.set_placeholder(l10n::workspace_formula_placeholder(locale), window, cx)
            });
        }
    }
}

fn text_decorations(decorations: Vec<adapter::Decoration>) -> Vec<TextDecoration> {
    decorations
        .into_iter()
        .map(|decoration| {
            TextDecoration::new(
                decoration.range,
                HighlightStyle {
                    color: Some(token_color(decoration.kind)),
                    font_weight: matches!(decoration.kind, NativeTokenKind::Key)
                        .then_some(gpui_kit::FontWeight::SEMIBOLD),
                    ..Default::default()
                },
            )
        })
        .collect()
}

fn token_color(kind: NativeTokenKind) -> gpui_kit::Hsla {
    match kind {
        NativeTokenKind::Key | NativeTokenKind::Number => theme::primary(),
        NativeTokenKind::String => theme::secondary(),
        NativeTokenKind::Boolean | NativeTokenKind::Null => theme::muted(),
    }
}
