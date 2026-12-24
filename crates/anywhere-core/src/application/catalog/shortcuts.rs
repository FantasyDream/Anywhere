//! Binding configuration uses business IDs; invocation resolves current execution rows.
use crate::application::{
    session::model::{CaptureStatus, LauncherSession, SourceCaptureState},
    Application,
};
use crate::core::action::descriptor::ActionRegistry;
use anyhow::{bail, Result};
use anywhere_protocol::{
    CandidatePresentation, ContextSource, InputMode, LauncherState, Revision, SessionId, DIRECTORY,
    FILE, FILE_SELECTION, JSON_DOCUMENT, TEXT, URL,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Debug, Clone)]
pub struct ShortcutAction {
    pub action_id: String,
    pub title: String,
    pub localized_titles: BTreeMap<String, String>,
    pub context_types: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct BindingResolution {
    pub state: Arc<LauncherState>,
    pub candidates: Vec<CandidatePresentation>,
    pub requires_choice: bool,
}

#[derive(Debug, Clone)]
pub struct ShortcutRoute {
    pub action_id: String,
    pub app_bundle_id: Option<String>,
    pub context_type: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ShortcutApplication {
    pub bundle_id: String,
    pub title: String,
    pub localized_titles: BTreeMap<String, String>,
}

impl Application {
    /// Catalog eligibility is independent of the active project and availability.
    pub fn supported_shortcut_actions(&self, ids: &[String]) -> Result<Vec<String>> {
        if ids.len() > anywhere_protocol::policy::MAX_SHORTCUT_CATALOG_REQUEST_IDS as usize
            || ids.iter().any(|id| {
                id.is_empty() || id.len() > anywhere_protocol::policy::MAX_ACTION_ID_BYTES as usize
            })
        {
            bail!("Invalid shortcut catalog request.");
        }
        let registry = self.resolver.base_registry();
        Ok(ids
            .iter()
            .filter(|id| registry.supports_persistent_binding(id))
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect())
    }

    /// Includes static actions and scripts from the last captured context. No object
    /// values or execution capabilities cross this configuration boundary.
    pub fn shortcut_actions(&self) -> Result<Vec<ShortcutAction>> {
        let base = self.resolver.base_registry();
        let mut options = catalog_options(&base);
        let catalog = self
            .resolver
            .shortcut_catalog
            .lock()
            .map_err(|_| anyhow::anyhow!("shortcut catalog unavailable"))?;
        options.extend(
            catalog
                .iter()
                .filter(|a| base.supports_persistent_binding(&a.action_id))
                .cloned(),
        );
        options.sort_by(|a, b| a.title.cmp(&b.title).then(a.action_id.cmp(&b.action_id)));
        Ok(options)
    }

    /// Configuration labels only; never send captured paths or process identities.
    pub fn shortcut_applications(&self) -> Result<Vec<ShortcutApplication>> {
        let mut apps: BTreeMap<String, ShortcutApplication> = self
            .resolver
            .application_index
            .full_catalog()?
            .applications()
            .iter()
            .map(|a| {
                (
                    a.bundle_id.clone(),
                    ShortcutApplication {
                        bundle_id: a.bundle_id.clone(),
                        title: a.name.clone(),
                        localized_titles: a.localized_names.clone(),
                    },
                )
            })
            .collect();
        if let Some(app) = &self.session()?.identity.frontmost {
            apps.entry(app.bundle_id.clone())
                .or_insert_with(|| ShortcutApplication {
                    bundle_id: app.bundle_id.clone(),
                    title: app.name.clone(),
                    localized_titles: Default::default(),
                });
        }
        let mut apps: Vec<_> = apps.into_values().collect();
        apps.sort_by(|a, b| a.title.cmp(&b.title).then(a.bundle_id.cmp(&b.bundle_id)));
        Ok(apps)
    }

    /// Select the initial activation mode needed by a shortcut binding so
    /// context-dependent actions capture the environment while context-free
    /// actions start directly in Search mode.
    pub fn shortcut_input_mode(&self, action_id: &str, routes: &[ShortcutRoute]) -> InputMode {
        let base = self.resolver.base_registry();
        let needs_context = if routes.is_empty() {
            action_requires_context(&base, action_id)
        } else {
            routes.iter().any(|route| {
                route.app_bundle_id.is_some()
                    || route.context_type.is_some()
                    || action_requires_context(&base, &route.action_id)
            })
        };
        if needs_context {
            InputMode::CapturedEnvironment
        } else {
            InputMode::Search
        }
    }

    /// Never resolve from saved Context/Candidate IDs or ranking's first result.
    /// The caller must let the user choose when several current objects match.
    pub fn resolve_action_binding(
        &self,
        session_id: SessionId,
        revision: Revision,
        action_id: &str,
    ) -> Result<Vec<CandidatePresentation>> {
        let session = self.session()?;
        self.binding_candidates(&session, session_id, revision, action_id)
            .map(|(candidates, _)| candidates)
    }

    /// A global invocation waits for this new session's captures, never the previous
    /// one. Snapshot and execution rows are returned under the same session lock.
    /// Supplemental completion does not always publish a snapshot, hence the bounded
    /// readiness timer alongside cancellation checks instead of waiting only on UI updates.
    pub async fn wait_action_binding(
        &self,
        session_id: SessionId,
        revision: Revision,
        action_id: &str,
    ) -> Result<BindingResolution> {
        self.wait_binding(session_id, revision, |session| {
            self.binding_candidates(session, session_id, revision, action_id)
        })
        .await
    }

    pub fn resolve_shortcut_intent(
        &self,
        session_id: SessionId,
        revision: Revision,
        routes: &[ShortcutRoute],
    ) -> Result<BindingResolution> {
        validate_routes(routes)?;
        let session = self.session()?;
        let (candidates, requires_choice) =
            self.intent_candidates(&session, session_id, revision, routes)?;
        Ok(BindingResolution {
            state: session.state.clone(),
            candidates,
            requires_choice,
        })
    }

    pub async fn wait_shortcut_intent(
        &self,
        session_id: SessionId,
        revision: Revision,
        routes: &[ShortcutRoute],
    ) -> Result<BindingResolution> {
        validate_routes(routes)?;
        self.wait_binding(session_id, revision, |session| {
            self.intent_candidates(session, session_id, revision, routes)
        })
        .await
    }

    async fn wait_binding(
        &self,
        session_id: SessionId,
        revision: Revision,
        resolve: impl Fn(&LauncherSession) -> Result<(Vec<CandidatePresentation>, bool)>,
    ) -> Result<BindingResolution> {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            {
                let session = self.session()?;
                if !self.resolver.execution(session_id, revision).is_current()
                    || session.state.session_id != session_id
                    || session.state.revision != revision
                {
                    bail!("Shortcut context expired. Reopen Anywhere and try again.");
                }
                let has_pending_source = session
                    .identity
                    .capture_states
                    .values()
                    .any(|state| matches!(state, SourceCaptureState::Pending))
                    || (matches!(
                        session.input_mode,
                        InputMode::CapturedEnvironment | InputMode::Environment
                    ) && matches!(self.resolver.directory_capture_state(), Some(None)));
                if session.state.context_complete
                    && !session.supplemental_pending
                    && session.pending_context_captures == 0
                    && !has_pending_source
                {
                    let (candidates, requires_choice) = resolve(&session)?;
                    return Ok(BindingResolution {
                        state: session.state.clone(),
                        candidates,
                        requires_choice,
                    });
                }
            }
            if tokio::time::Instant::now() >= deadline {
                bail!("Context capture timed out. No action was executed. Check context permissions and try again.");
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }

    fn intent_candidates(
        &self,
        session: &LauncherSession,
        session_id: SessionId,
        revision: Revision,
        routes: &[ShortcutRoute],
    ) -> Result<(Vec<CandidatePresentation>, bool)> {
        self.check_binding_session(session, session_id, revision)?;
        let app_matching: Vec<_> = routes
            .iter()
            .filter(|route| {
                route.app_bundle_id.as_ref().is_none_or(|id| {
                    session
                        .identity
                        .frontmost
                        .as_ref()
                        .is_some_and(|app| &app.bundle_id == id)
                })
            })
            .collect();
        // Match conditions before testing availability. A disabled specific rule must
        // never silently select the generic command instead.
        let matching: Vec<_> = app_matching
            .iter()
            .copied()
            .filter(|route| {
                route.context_type.as_ref().is_none_or(|ty| {
                    session
                        .resolution
                        .committed_contexts
                        .iter()
                        .any(|ctx| &ctx.type_id == ty)
                })
            })
            .collect();
        let (actions, _) = session
            .actions
            .for_contexts(&session.resolution.committed_contexts);
        let route_priority =
            |r: &&ShortcutRoute| r.app_bundle_id.is_some() as u8 + r.context_type.is_some() as u8;
        let frontmost_issue = matches!(
            session.input_mode,
            InputMode::CapturedEnvironment | InputMode::Environment
        )
        .then_some(session.identity.frontmost_capture_status)
        .flatten()
        .and_then(classify_capture_status);
        let priority = matching
            .iter()
            .map(route_priority)
            .max()
            .ok_or_else(|| {
                let fallback_types = route_accepted_types(&actions, app_matching.iter().copied());
                let issue = merge_source_issue(
                    self.relevant_source_issue(session, &fallback_types),
                    frontmost_issue.filter(|_| routes.iter().any(|r| r.app_bundle_id.is_some())),
                );
                match issue {
                    Some(SourceIssue::TimedOut) => anyhow::anyhow!(
                        "Context capture timed out. No action was executed. Check context permissions and try again."
                    ),
                    Some(SourceIssue::FailedOrIncomplete) => anyhow::anyhow!(
                        "Context capture failed or was incomplete. No action was executed. Check context permissions and try again."
                    ),
                    None => anyhow::anyhow!("No shortcut rule matches the current app and context."),
                }
            })?;
        let selected: Vec<_> = matching
            .into_iter()
            .filter(|r| route_priority(r) == priority)
            .collect();
        // Any app-matching rule at or above the winning priority could have changed the
        // selected rule set if a relevant context source had not timed out, failed, or truncated.
        let deciding_routes = app_matching
            .into_iter()
            .filter(|r| route_priority(r) >= priority);
        let accepted_types = route_accepted_types(&actions, deciding_routes);
        let frontmost_deciding = frontmost_issue.filter(|_| {
            routes
                .iter()
                .any(|r| r.app_bundle_id.is_some() && route_priority(&r) >= priority)
        });
        let source_issue = merge_source_issue(
            self.relevant_source_issue(session, &accepted_types),
            frontmost_deciding,
        );
        let mut candidates = BTreeMap::new();
        for route in &selected {
            // Invalid or removed actions fail closed, including in an ambiguous rule set.
            let mut offers = match binding_offers(session, &actions, &route.action_id) {
                Ok(offers) => offers,
                Err(error) => {
                    return Err(source_issue_error(source_issue, error));
                }
            };
            offers.retain(|offer| {
                route.context_type.as_ref().is_none_or(|ty| {
                    session
                        .execution_candidate(offer.id.as_str())
                        .and_then(|c| c.context())
                        .is_some_and(|ctx| &ctx.type_id == ty)
                })
            });
            if offers.is_empty() {
                return Err(source_issue_error(
                    source_issue,
                    anyhow::anyhow!(
                        "The matching shortcut action has no available target of the required context type."
                    ),
                ));
            }
            for offer in offers {
                candidates.insert(offer.id.clone(), offer);
            }
        }
        let mut candidates: Vec<_> = candidates.into_values().collect();
        candidates.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.id.cmp(&b.id)));
        Ok((candidates, selected.len() > 1 || source_issue.is_some()))
    }

    fn check_binding_session(
        &self,
        session: &LauncherSession,
        session_id: SessionId,
        revision: Revision,
    ) -> Result<()> {
        if !self.resolver.execution(session_id, revision).is_current()
            || session.state.session_id != session_id
            || session.execution.revision != Some(revision)
            || session.execution.action_catalog_version != Some(self.resolver.catalog.version())
        {
            bail!("Shortcut context expired. Reopen Anywhere and try again.");
        }
        let has_pending_source = session
            .identity
            .capture_states
            .values()
            .any(|state| matches!(state, SourceCaptureState::Pending))
            || (matches!(
                session.input_mode,
                InputMode::CapturedEnvironment | InputMode::Environment
            ) && matches!(self.resolver.directory_capture_state(), Some(None)));
        if !session.state.context_complete
            || session.supplemental_pending
            || session.pending_context_captures > 0
            || has_pending_source
        {
            bail!("Context is still loading. Try the shortcut again when it is ready.");
        }
        Ok(())
    }

    fn binding_candidates(
        &self,
        session: &LauncherSession,
        session_id: SessionId,
        revision: Revision,
        action_id: &str,
    ) -> Result<(Vec<CandidatePresentation>, bool)> {
        self.check_binding_session(session, session_id, revision)?;
        let (actions, _) = session
            .actions
            .for_contexts(&session.resolution.committed_contexts);
        let accepted_types = actions
            .persistent_binding(action_id)
            .map(|binding| binding.context_types)
            .unwrap_or_default();
        let source_issue = self.relevant_source_issue(session, &accepted_types);
        match binding_offers(session, &actions, action_id) {
            Ok(candidates) => Ok((candidates, source_issue.is_some())),
            Err(error) => Err(source_issue_error(source_issue, error)),
        }
    }

    fn relevant_source_issue(
        &self,
        session: &LauncherSession,
        accepted_types: &[String],
    ) -> Option<SourceIssue> {
        if accepted_types.is_empty()
            || !matches!(
                session.input_mode,
                InputMode::CapturedEnvironment | InputMode::Environment
            )
        {
            return None;
        }
        let mut issue = None;
        let mut note = |next: SourceIssue| {
            issue = merge_source_issue(issue, Some(next));
        };
        if let Some(kind) = session
            .identity
            .frontmost_capture_status
            .and_then(classify_capture_status)
        {
            let affects_context = accepted_types.iter().any(|ty| {
                ty != crate::features::tools::ENTRY_CONTEXT
                    && (source_can_affect_type(ContextSource::ApplicationContext, ty)
                        || source_can_affect_type(ContextSource::FinderSelection, ty)
                        || source_can_affect_type(ContextSource::BrowserCurrentPage, ty)
                        || source_can_affect_type(ContextSource::SelectedText, ty))
            });
            if affects_context {
                note(kind);
            }
        }
        if let Some(Some(status)) = self.resolver.directory_capture_state() {
            if let Some(kind) = classify_capture_status(status) {
                if accepted_types
                    .iter()
                    .any(|ty| source_can_affect_type(ContextSource::ApplicationContext, ty))
                {
                    note(kind);
                }
            }
        }
        for source in [
            ContextSource::FinderSelection,
            ContextSource::BrowserCurrentPage,
            ContextSource::SelectedText,
            ContextSource::Clipboard,
        ] {
            if session.input_mode == InputMode::Environment
                && matches!(
                    source,
                    ContextSource::SelectedText | ContextSource::Clipboard
                )
            {
                continue;
            }
            match session.identity.capture_state(source) {
                Some(SourceCaptureState::Failed(status)) => {
                    if let Some(kind) = classify_capture_status(status) {
                        if accepted_types
                            .iter()
                            .any(|ty| source_can_affect_type(source, ty))
                        {
                            note(kind);
                        }
                    }
                }
                Some(SourceCaptureState::Captured { truncated: true })
                    if source == ContextSource::FinderSelection
                        && accepted_types.iter().any(|ty| {
                            ty != FILE_SELECTION && source_can_affect_type(source, ty)
                        }) =>
                {
                    note(SourceIssue::FailedOrIncomplete);
                }
                _ => {}
            }
        }
        issue
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceIssue {
    TimedOut,
    FailedOrIncomplete,
}

fn merge_source_issue(
    current: Option<SourceIssue>,
    next: Option<SourceIssue>,
) -> Option<SourceIssue> {
    match (current, next) {
        (Some(SourceIssue::TimedOut), _) | (_, Some(SourceIssue::TimedOut)) => {
            Some(SourceIssue::TimedOut)
        }
        (Some(_), _) | (_, Some(_)) => Some(SourceIssue::FailedOrIncomplete),
        (None, None) => None,
    }
}

fn classify_capture_status(status: CaptureStatus) -> Option<SourceIssue> {
    match status {
        CaptureStatus::Captured | CaptureStatus::Empty | CaptureStatus::Unsupported => None,
        CaptureStatus::TimedOut => Some(SourceIssue::TimedOut),
        CaptureStatus::PermissionDenied
        | CaptureStatus::ApplicationChanged
        | CaptureStatus::TooLarge
        | CaptureStatus::TooManyItems
        | CaptureStatus::Unavailable
        | CaptureStatus::Failed => Some(SourceIssue::FailedOrIncomplete),
    }
}

fn source_issue_error(issue: Option<SourceIssue>, default: anyhow::Error) -> anyhow::Error {
    match issue {
        Some(SourceIssue::TimedOut) => anyhow::anyhow!(
            "Context capture timed out. No action was executed. Check context permissions and try again."
        ),
        Some(SourceIssue::FailedOrIncomplete) => anyhow::anyhow!(
            "Context capture failed or was incomplete. No action was executed. Check context permissions and try again."
        ),
        None => default,
    }
}

fn binding_offers(
    session: &LauncherSession,
    actions: &ActionRegistry,
    action_id: &str,
) -> Result<Vec<CandidatePresentation>> {
    actions.persistent_binding(action_id)?;
    let search_candidates = if session.input_mode == anywhere_protocol::InputMode::FileSearch {
        session.execution.file_candidates.as_slice()
    } else {
        session.resolution.search_candidates.as_slice()
    };
    let mut candidates: Vec<_> = session
        .execution
        .candidates
        .values()
        .map(|candidate| candidate as &crate::core::search::candidate::Candidate)
        .chain(search_candidates)
        .filter(|c| {
            c.presentation.command_id.as_deref() == Some(action_id)
                && c.presentation.availability.is_executable()
        })
        .map(|c| c.presentation.clone())
        .collect();
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.id.cmp(&b.id)));
    if candidates.is_empty() {
        let reason = session
            .execution
            .candidates
            .values()
            .chain(search_candidates)
            .find_map(|c| {
                (c.presentation.command_id.as_deref() == Some(action_id))
                    .then(|| c.presentation.availability.reason.clone())
                    .flatten()
            });
        bail!(
            "{}",
            reason
                .as_deref()
                .unwrap_or("This shortcut has no available action for the current context.")
        );
    }
    Ok(candidates)
}

fn validate_routes(routes: &[ShortcutRoute]) -> Result<()> {
    let maximum = anywhere_protocol::policy::MAX_SHORTCUT_ROUTES as usize;
    if routes.is_empty() || routes.len() > maximum {
        bail!("An intent needs between 1 and {maximum} rules.");
    }
    let mut conditions = BTreeSet::new();
    for route in routes {
        if route.action_id.is_empty()
            || route.action_id.len() > anywhere_protocol::policy::MAX_ACTION_ID_BYTES as usize
            || route
                .app_bundle_id
                .as_ref()
                .is_some_and(|id| !valid_condition(id, 256))
            || route
                .context_type
                .as_ref()
                .is_some_and(|id| !valid_condition(id, 128))
        {
            bail!("Invalid shortcut rule identity or condition.");
        }
        if !conditions.insert((&route.app_bundle_id, &route.context_type)) {
            bail!("Shortcut rules must use distinct app and context conditions.");
        }
    }
    Ok(())
}
fn valid_condition(id: &str, max: usize) -> bool {
    !id.is_empty()
        && id.len() <= max
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

/// Labels only: no captured values, paths, script body or execution capability.
pub(in crate::application) fn catalog_options(actions: &ActionRegistry) -> Vec<ShortcutAction> {
    let mut options: Vec<_> = actions
        .commands()
        .filter_map(|action| {
            let binding = actions.persistent_binding(&action.id).ok()?;
            Some(ShortcutAction {
                action_id: binding.action_id.as_str().into(),
                title: action.title.clone(),
                localized_titles: action.localized_titles.clone(),
                context_types: binding.context_types,
            })
        })
        .collect();
    options.sort_by(|a, b| a.title.cmp(&b.title).then(a.action_id.cmp(&b.action_id)));
    options
}

fn action_requires_context(actions: &ActionRegistry, action_id: &str) -> bool {
    match actions.persistent_binding(action_id) {
        Ok(binding) => binding
            .context_types
            .iter()
            .any(|ty| ty != crate::features::tools::ENTRY_CONTEXT),
        // Unknown or factory-provided actions (e.g., node/cargo project scripts) require
        // captured context so they can be discovered when the session resolves.
        Err(_) => true,
    }
}

fn route_accepted_types<'a>(
    actions: &ActionRegistry,
    routes: impl IntoIterator<Item = &'a ShortcutRoute>,
) -> Vec<String> {
    let mut types = BTreeSet::new();
    for route in routes {
        if let Some(ty) = &route.context_type {
            types.insert(ty.clone());
        }
        if let Ok(binding) = actions.persistent_binding(&route.action_id) {
            types.extend(binding.context_types);
        }
    }
    types.into_iter().collect()
}

fn source_can_affect_type(source: ContextSource, type_id: &str) -> bool {
    match source {
        ContextSource::ApplicationContext => {
            type_id == DIRECTORY
                || (!matches!(type_id, TEXT | URL | FILE | FILE_SELECTION)
                    && type_id != JSON_DOCUMENT)
        }
        ContextSource::FinderSelection => {
            matches!(type_id, DIRECTORY | FILE | FILE_SELECTION)
                || (!matches!(type_id, TEXT | URL) && type_id != JSON_DOCUMENT)
        }
        ContextSource::BrowserCurrentPage => type_id == URL,
        ContextSource::SelectedText | ContextSource::Clipboard => true,
        _ => false,
    }
}
