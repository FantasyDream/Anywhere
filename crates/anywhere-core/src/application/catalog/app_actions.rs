//! Discovery lifecycle: one request per activation, generation-guarded cache and publication.
use crate::application::launcher_service::Application;
use crate::features::app_actions::convert;
use anywhere_platform::ApplicationInfo;
use anywhere_protocol::SessionId;
use std::{sync::Arc, time::Instant};

impl Application {
    pub(in crate::application) async fn prepare_app_actions(
        &self,
        session_id: SessionId,
        app: Option<&ApplicationInfo>,
        prompt: bool,
    ) {
        let Some(app) = app.cloned() else {
            return;
        };
        let platform = self.platform.clone();
        let bundle = app.bundle_id.clone();
        let (trusted, version) = tokio::task::spawn_blocking(move || {
            let trusted = platform.accessibility_trusted(prompt);
            (
                trusted,
                if trusted {
                    platform.application_version(&bundle)
                } else {
                    None
                },
            )
        })
        .await
        .unwrap_or((false, None));
        if !self.resolver.is_session_active(session_id) {
            return;
        }
        let cached = trusted
            .then(|| self.app_actions.get(&app, version.as_deref()))
            .flatten();
        let cache_hit = cached.is_some();
        let catalog_version = self.resolver.catalog.version();
        let base = self.resolver.base_registry();
        let actions = cached.and_then(|items| convert::registry(&base, &app, items).ok());
        {
            let Ok(mut session) = self.session() else {
                return;
            };
            if session.state.session_id != session_id
                || self.resolver.catalog.version() != catalog_version
            {
                return;
            }
            session.menu.trusted = trusted;
            if let Some(actions) = actions {
                session.actions = Arc::new(actions);
            }
        }
        tracing::info!(trusted, prompt, "accessibility_probe");
        if trusted {
            self.spawn_menu_discovery(session_id, version, cache_hit, false, None);
        }
    }

    pub fn prompt_accessibility(&self) -> anyhow::Result<bool> {
        let trusted = self.platform.accessibility_trusted(true);
        tracing::info!(trusted, prompt = true, "accessibility_prompt");
        let (session_id, changed) = {
            let mut session = self.session()?;
            let changed = session.menu.trusted != trusted;
            session.menu.trusted = trusted;
            (session.state.session_id, changed)
        };
        // Showing the window calls this too. An already granted permission must not
        // start a second scan, race the first scan, or block the UI on version IO.
        if changed {
            if trusted {
                self.refresh_app_actions(session_id, None);
            } else {
                self.clear_untrusted_menus(session_id);
            }
        } else if !trusted {
            self.note_menu_diagnostic(
                session_id,
                "Accessibility is not granted; Current App menus are hidden.",
            );
        }
        Ok(trusted)
    }

    fn clear_untrusted_menus(&self, session_id: SessionId) {
        // Advance the session generation while holding its lock. An older discovery may
        // already be waiting in catalog.finish() for this lock; it must not republish
        // menus after permission has been revoked.
        let ticket = {
            let Ok(mut session) = self.session() else {
                return;
            };
            if session.state.session_id != session_id {
                return;
            }
            let ticket = session
                .identity
                .frontmost
                .clone()
                .map(|app| self.app_actions.ticket(app));
            if let Some(ticket) = &ticket {
                session.menu.generation = ticket.generation;
            }
            session.actions = self.resolver.base_registry();
            ticket
        };
        if let Some(ticket) = ticket {
            self.app_actions.begin(&ticket, true);
        }
        self.note_menu_diagnostic(
            session_id,
            "Accessibility is not granted; Current App menus are hidden.",
        );
    }

    pub(in crate::application) fn refresh_app_actions(
        &self,
        session_id: SessionId,
        expected_generation: Option<u64>,
    ) {
        self.spawn_menu_discovery(session_id, None, false, true, expected_generation);
    }

    fn spawn_menu_discovery(
        &self,
        session_id: SessionId,
        version: Option<String>,
        cache_hit: bool,
        invalidate: bool,
        expected_generation: Option<u64>,
    ) {
        let (ticket, trusted) = {
            let Ok(mut session) = self.session() else {
                return;
            };
            if session.state.session_id != session_id
                || !self.resolver.is_session_active(session_id)
            {
                return;
            }
            if expected_generation.is_some_and(|expected| expected != session.menu.generation) {
                return;
            }
            let Some(app) = session.identity.frontmost.clone() else {
                return;
            };
            let ticket = self.app_actions.ticket(app);
            session.menu.generation = ticket.generation;
            if invalidate {
                session.actions = self.resolver.base_registry();
            }
            (ticket, session.menu.trusted)
        };
        if !self.app_actions.begin(&ticket, invalidate) {
            return;
        }
        if invalidate {
            self.resolver.recompute_current(session_id);
        }
        struct SlotGuard(Arc<(std::sync::Mutex<usize>, std::sync::Condvar)>);
        impl Drop for SlotGuard {
            fn drop(&mut self) {
                let (lock, condvar) = &*self.0;
                let mut active = lock.lock().unwrap_or_else(|e| e.into_inner());
                *active = active.saturating_sub(1);
                condvar.notify_one();
            }
        }
        static MENU_WORKERS: std::sync::OnceLock<
            Arc<(std::sync::Mutex<usize>, std::sync::Condvar)>,
        > = std::sync::OnceLock::new();
        let slots = MENU_WORKERS
            .get_or_init(|| Arc::new((std::sync::Mutex::new(0), std::sync::Condvar::new())))
            .clone();
        let platform = self.platform.clone();
        let catalog = self.app_actions.clone();
        let resolver = self.resolver.clone();
        let result = std::thread::Builder::new()
            .name("app-action-discovery".into())
            .spawn(move || {
                let _permit = {
                    let (lock, condvar) = &*slots;
                    let mut active = lock.lock().unwrap_or_else(|e| e.into_inner());
                    while *active >= 2 {
                        active = condvar.wait(active).unwrap_or_else(|e| e.into_inner());
                    }
                    *active += 1;
                    SlotGuard(slots.clone())
                };
                let started = Instant::now();
                let version = version.or_else(|| {
                    if trusted {
                        platform.application_version(&ticket.app.bundle_id)
                    } else {
                        None
                    }
                });
                let result = if trusted {
                    platform.discover_menu_actions(&ticket.app)
                } else {
                    Ok(anywhere_platform::MenuDiscovery::Untrusted)
                };
                let (items, diagnostic) = match result {
                    // An empty menu is an expected context state, not a warning.
                    // Empty menus contribute no actions; other context sources remain usable.
                    Ok(anywhere_platform::MenuDiscovery::Ready(items)) => (Some(items), None),
                    Ok(anywhere_platform::MenuDiscovery::Untrusted) => (
                        None,
                        Some("Accessibility is not granted; Current App menus are hidden."),
                    ),
                    Ok(anywhere_platform::MenuDiscovery::TimedOut) => (
                        None,
                        Some("Menu discovery timed out; Current App menus were not updated."),
                    ),
                    Ok(anywhere_platform::MenuDiscovery::Unavailable) => {
                        (None, Some("This app's menu bar could not be read."))
                    }
                    Err(error) => {
                        tracing::warn!(error = %error, "app_action_discovery_failed");
                        (None, Some("This app's menu bar could not be read."))
                    }
                };
                let menu_item_count = items.as_ref().map_or(0, Vec::len);
                let visible_action_count = items
                    .as_ref()
                    .map_or(0, |items| items.iter().filter(|item| item.enabled).count());
                let catalog_version = resolver.catalog.version();
                let base = resolver.base_registry();
                let actions = match convert::registry(
                    &base,
                    &ticket.app,
                    items.as_deref().unwrap_or_default(),
                ) {
                    Ok(actions) => actions,
                    Err(error) => {
                        tracing::warn!(error = %error, "app_action_registration_failed");
                        return;
                    }
                };
                tracing::info!(
                    app_action_discovery_duration = started.elapsed().as_micros() as u64,
                    menu_item_count,
                    visible_action_count,
                    cache_hit,
                    bundle_id = %ticket.app.bundle_id,
                    diagnostic,
                    "app_action_discovery"
                );
                let mut published = false;
                catalog.finish(&ticket, version, items, || {
                    let Ok(mut session) = resolver.session.access() else {
                        return;
                    };
                    if session.state.session_id != session_id
                        || resolver.catalog.version() != catalog_version
                        || session.menu.generation != ticket.generation
                        || !session.menu.trusted
                        || !resolver.is_session_active(session_id)
                    {
                        return;
                    }
                    session.actions = Arc::new(actions);
                    if let Some(message) = diagnostic {
                        if !session.state.diagnostics.iter().any(|item| item == message) {
                            session.state_mut().diagnostics.push(message.to_owned());
                        }
                    }
                    published = true;
                });
                if published {
                    resolver.recompute_current(session_id);
                }
            });
        if let Err(error) = result {
            tracing::warn!(error = %error, "app_action_discovery_spawn_failed");
        }
    }

    fn note_menu_diagnostic(&self, session_id: SessionId, message: &str) {
        {
            let Ok(mut session) = self.session() else {
                return;
            };
            if session.state.session_id != session_id {
                return;
            }
            if !session.state.diagnostics.iter().any(|item| item == message) {
                session.state_mut().diagnostics.push(message.to_owned());
            }
        }
        let _ = self.resolver.recompute_current(session_id);
    }
}
