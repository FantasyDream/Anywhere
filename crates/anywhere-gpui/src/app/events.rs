//! Route status item, global hotkey, and platform events to their owning window.
use super::ProductShell;
use crate::{
    host::HotKeyAction,
    launcher::{LauncherEvent, LauncherView},
    platform::{PlatformEvent, StatusItemAction, TasksNavigationKey},
    PRODUCT_NAME, TASKS_WINDOW_TITLE,
};
use gpui_kit::{AnyWindowHandle, App as GpuiApp, Context, Entity, Window};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};

pub(super) fn install_status_and_shell_events(
    launcher_window: AnyWindowHandle,
    shell: &gpui_kit::Entity<ProductShell>,
    status_actions: tokio::sync::mpsc::Sender<StatusItemAction>,
    cx: &mut GpuiApp,
) {
    let locale = shell.read(cx).launcher.read(cx).locale();
    let preferences =
        crate::host::registered_preferences(&crate::host::HostPreferences::default(), None);
    tracing::debug!(
        locale = ?locale,
        current_shortcut = %preferences.current_app_shortcut,
        universal_shortcut = %preferences.universal_shortcut,
        "status_menu_labels_loading"
    );
    let status_item = crate::platform::install_status_item(
        status_actions,
        &crate::platform::StatusMenuLabels::new(locale, &preferences),
    );
    if status_item.is_none() {
        tracing::warn!("status_item_unavailable");
    }
    crate::platform::ensure_launcher_can_be_reopened();
    shell.update(cx, |shell, cx| {
        shell.status_item = status_item;
        let weak = cx.weak_entity();
        shell.window_closed = Some(cx.on_window_closed(move |cx, id| {
            let _ = weak.update(cx, |shell, _| {
                shell.forget_closed_window(id);
            });
        }));
        shell.launcher_events = Some(cx.subscribe(
            &shell.launcher,
            move |shell: &mut ProductShell, _, event: &LauncherEvent, cx| {
                match event {
                    LauncherEvent::RestoreLauncher => shell
                        .launcher
                        .update(cx, |view, cx| view.restore_from_tool(cx)),
                    LauncherEvent::OpenClipboardShelf => {
                        cx.spawn(async move |shell, cx| {
                            cx.background_executor()
                                .timer(Duration::from_millis(0))
                                .await;
                            let _ = shell.update(cx, |shell, cx| {
                                shell.open_clipboard_shelf(cx);
                            });
                        })
                        .detach();
                    }
                    LauncherEvent::OpenTasks(task_id) => {
                        let task_id = task_id.clone();
                        cx.spawn(async move |shell, cx| {
                            cx.background_executor()
                                .timer(Duration::from_millis(0))
                                .await;
                            let opened = match shell
                                .update(cx, |shell, cx| shell.open_tasks_window(Some(task_id), cx))
                            {
                                Ok(opened) => opened.await,
                                Err(_) => false,
                            };
                            if opened {
                                crate::platform::activate_window_after_update(TASKS_WINDOW_TITLE);
                            }
                        })
                        .detach();
                    }
                    LauncherEvent::WebViewEscapeRequested => {
                        let _ = launcher_window.update(cx, |_, window, cx| {
                            let _ = shell.launcher.update(cx, |launcher, cx| {
                                launcher.handle_web_view_escape_from_platform(window, cx)
                            });
                        });
                    }
                    LauncherEvent::QuitRequested => cx.quit(),
                    LauncherEvent::PreferencesApplied {
                        locale,
                        preferences,
                    } => {
                        if crate::platform::set_application_appearance(
                            preferences.ui_theme.appearance(),
                        ) {
                            shell.refresh_appearance(cx);
                        }
                        for auxiliary in [&shell.shelf, &shell.tasks].into_iter().flatten() {
                            let _ = auxiliary.window.update(cx, |_, window, cx| {
                                auxiliary.launcher.update(cx, |launcher, cx| {
                                    launcher.update_tool_presentation(
                                        *locale,
                                        preferences.ui_text_scale,
                                        window,
                                        cx,
                                    );
                                });
                                window.refresh();
                            });
                        }
                        for (handle, tool) in shell
                            .launcher
                            .read(cx)
                            .tool_window_handles()
                            .collect::<Vec<_>>()
                        {
                            let locale = *locale;
                            let _ = handle.update(cx, |_, window, cx| {
                                let _ = tool.update(cx, |tool, cx| {
                                    tool.update_tool_presentation(
                                        locale,
                                        preferences.ui_text_scale,
                                        window,
                                        cx,
                                    );
                                    tool.platform_appearance_changed(cx);
                                });
                                window.refresh();
                            });
                        }
                        if let Some(status_item) = shell.status_item.as_ref() {
                            status_item.update_labels(&crate::platform::StatusMenuLabels::new(
                                *locale,
                                preferences,
                            ));
                        }
                    }
                }
            },
        ));
    });
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MainWindowPresentation {
    Launcher,
    Settings,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PostShowFocus {
    None,
    ActiveEditor,
    SettingsNavigation,
}

pub(super) fn should_apply_main_presentation(
    window: AnyWindowHandle,
    launcher: &Entity<LauncherView>,
    epoch: &AtomicU64,
    target_epoch: u64,
    cx: &mut gpui_kit::AsyncApp,
) -> bool {
    if epoch.load(Ordering::Acquire) != target_epoch {
        return false;
    }
    window
        .update(cx, |_, _, cx| {
            let view = launcher.read(cx);
            view.window_handle() == window && view.is_presented()
        })
        .unwrap_or(false)
}

pub(super) async fn present_main_window(
    window: AnyWindowHandle,
    launcher: &Entity<LauncherView>,
    epoch: &Arc<AtomicU64>,
    initial_delay: Duration,
    mode: MainWindowPresentation,
    focus: PostShowFocus,
    cx: &mut gpui_kit::AsyncApp,
) {
    let target_epoch = epoch.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    if !initial_delay.is_zero() {
        cx.background_executor().timer(initial_delay).await;
    }
    if !should_apply_main_presentation(window, launcher, epoch, target_epoch, cx) {
        return;
    }
    let (configured, label) = match mode {
        MainWindowPresentation::Launcher => (
            crate::platform::configure_main_window(PRODUCT_NAME),
            "launcher_window_configuration_failed",
        ),
        MainWindowPresentation::Settings => (
            crate::platform::configure_settings_window(PRODUCT_NAME),
            "settings_window_configuration_failed",
        ),
    };
    if !configured {
        tracing::warn!("{label}");
    }
    crate::platform::show_main_window();
    if focus == PostShowFocus::None {
        return;
    }
    cx.background_executor()
        .timer(Duration::from_millis(40))
        .await;
    if !should_apply_main_presentation(window, launcher, epoch, target_epoch, cx) {
        return;
    }
    let _ = update_launcher(window, launcher, cx, |launcher, window, cx| match focus {
        PostShowFocus::None => {}
        PostShowFocus::ActiveEditor => launcher.refocus_active_editor(window, cx),
        PostShowFocus::SettingsNavigation => launcher.focus_settings_navigation(window, cx),
    });
}

pub(super) fn spawn_status_action_loop(
    mut status_receiver: tokio::sync::mpsc::Receiver<StatusItemAction>,
    status_window: AnyWindowHandle,
    status_shell: gpui_kit::Entity<ProductShell>,
    activation_epoch: Arc<AtomicU64>,
    cx: &mut GpuiApp,
) {
    let launcher = status_shell.read(cx).launcher.clone();
    cx.spawn(async move |cx| {
        while let Some(action) = status_receiver.recv().await {
            match action {
                StatusItemAction::ShowCurrentApp | StatusItemAction::ShowUniversal => {
                    let mode = match action {
                        StatusItemAction::ShowCurrentApp => {
                            anywhere_protocol::InputMode::Environment
                        }
                        StatusItemAction::ShowUniversal => anywhere_protocol::InputMode::Search,
                        _ => unreachable!(),
                    };
                    let should_show =
                        update_launcher(status_window, &launcher, cx, |launcher, window, cx| {
                            launcher.activate_from_menu(mode, window, cx)
                        })
                        .unwrap_or(false);
                    if !should_show {
                        continue;
                    }
                    // The status callback still runs while AppKit owns the menu
                    // tracking loop. Let that menu close before activating an
                    // Accessory app, or macOS rejects the activation request.
                    present_main_window(
                        status_window,
                        &launcher,
                        &activation_epoch,
                        Duration::from_millis(80),
                        MainWindowPresentation::Launcher,
                        PostShowFocus::ActiveEditor,
                        cx,
                    )
                    .await;
                }
                StatusItemAction::OpenTasks => {
                    let opened = status_shell
                        .update(cx, |shell, cx| shell.open_tasks_window(None, cx))
                        .await;
                    if !opened {
                        continue;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(80))
                        .await;
                    if !crate::platform::activate_window(TASKS_WINDOW_TITLE) {
                        tracing::warn!("tasks_window_activation_failed");
                    }
                }
                StatusItemAction::OpenSettings => {
                    let opened =
                        update_launcher(status_window, &launcher, cx, |launcher, window, cx| {
                            launcher.open_settings_from_menu(window, cx)
                        })
                        .unwrap_or(false);
                    if !opened {
                        continue;
                    }
                    present_main_window(
                        status_window,
                        &launcher,
                        &activation_epoch,
                        Duration::from_millis(80),
                        MainWindowPresentation::Settings,
                        PostShowFocus::SettingsNavigation,
                        cx,
                    )
                    .await;
                }
                StatusItemAction::Quit => {
                    let _ =
                        update_launcher(status_window, &launcher, cx, |launcher, window, cx| {
                            launcher.request_application_quit(window, cx)
                        });
                }
            }
        }
    })
    .detach();
}

pub(super) fn spawn_platform_event_loop(
    focus_window: AnyWindowHandle,
    focus_shell: gpui_kit::Entity<ProductShell>,
    preview: bool,
    cx: &mut GpuiApp,
) {
    let mut platform_events = crate::platform::install_platform_observers();
    let focus_epoch = Arc::new(AtomicU64::new(0));
    let launcher = focus_shell.read(cx).launcher.clone();
    cx.spawn(async move |cx| {
        while let Some(event) = platform_events.recv().await {
            match event {
                PlatformEvent::LauncherLostKey | PlatformEvent::ApplicationLostActive => {
                    tracing::debug!(event = ?event, "launcher_focus_loss_grace_started");
                    let grace = focus_epoch.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
                    let window = focus_window;
                    let shell = focus_shell.clone();
                    let epoch = focus_epoch.clone();
                    cx.spawn(async move |cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(220))
                            .await;
                        if epoch.load(Ordering::Acquire) != grace {
                            return;
                        }
                        let dismissible = window
                            .update(cx, |_, _, cx| {
                                shell.read(cx).launcher.read(cx).dismiss_on_focus_loss()
                            })
                            .unwrap_or(false);
                        tracing::debug!(
                            dismissible,
                            should_dismiss =
                                crate::platform::launcher_should_dismiss_for_focus_loss(),
                            "launcher_focus_loss_grace_elapsed"
                        );
                        if !preview
                            && dismissible
                            && crate::platform::launcher_should_dismiss_for_focus_loss()
                        {
                            let _ = window.update(cx, |_, _, cx| {
                                shell.update(cx, |shell, cx| shell.hide_launcher(cx));
                            });
                        }
                    })
                    .detach();
                }
                PlatformEvent::LauncherBecameKey | PlatformEvent::ApplicationBecameActive => {
                    tracing::debug!(event = ?event, "launcher_focus_gained");
                    focus_epoch.fetch_add(1, Ordering::AcqRel);
                }
                PlatformEvent::SettingsEscape => {
                    let handled =
                        update_launcher(focus_window, &launcher, cx, |launcher, window, cx| {
                            launcher.handle_settings_escape_from_platform(window, cx)
                        })
                        .unwrap_or(false);
                    tracing::debug!(handled, "settings_escape_dispatched");
                }
                PlatformEvent::TasksKey { key, repeated } => {
                    let key_name = match key {
                        TasksNavigationKey::Escape => "escape",
                        TasksNavigationKey::Up => "up",
                        TasksNavigationKey::Down => "down",
                        TasksNavigationKey::Enter => "enter",
                    };
                    let handled = focus_shell
                        .read_with(cx, |shell, _| {
                            shell
                                .tasks
                                .as_ref()
                                .map(|tasks| (tasks.window, tasks.launcher.clone()))
                        })
                        .is_some_and(|(window, launcher)| {
                            update_launcher(window, &launcher, cx, |launcher, window, cx| {
                                launcher
                                    .handle_tasks_navigation_key(key_name, repeated, window, cx);
                            })
                            .is_ok()
                        });
                    tracing::debug!(?key, handled, "tasks_navigation_key_dispatched");
                }
                PlatformEvent::AccessibilityDisplayChanged => {
                    focus_shell.update(cx, |shell, cx| shell.refresh_appearance(cx));
                }
            }
        }
    })
    .detach();
}

pub(super) fn install_global_hotkeys(
    cx: &mut gpui_kit::AsyncApp,
    window_handle: AnyWindowHandle,
    shell: &Entity<ProductShell>,
    activation_epoch: Arc<AtomicU64>,
) {
    let (event_sender, mut event_receiver) = tokio::sync::mpsc::channel(64);
    global_hotkey::GlobalHotKeyEvent::set_event_handler(Some(move |event| {
        if event_sender.try_send(event).is_err() {
            tracing::warn!("global_hotkey_event_queue_full");
        }
    }));
    let launcher = shell.read_with(cx, |shell, _| shell.launcher.clone());
    cx.spawn(async move |cx| {
        while let Some(event) = event_receiver.recv().await {
            tracing::debug!(
                hotkey_event_id = event.id(),
                hotkey_event_state = ?event.state(),
                "global_hotkey_event_received"
            );
            // Read the current controller so a retry can recover even if the
            // native manager could not be created during startup.
            let action = window_handle
                .update(cx, |_, _, cx| launcher.read(cx).global_hotkey_action(event))
                .ok()
                .flatten();
            let Some(action) = action else {
                continue;
            };
            let hotkey_started = std::time::Instant::now();
            let (should_show, wait_frontmost) =
                update_launcher(window_handle, &launcher, cx, |launcher, window, cx| {
                    let before = launcher.live_session_id();
                    let should_show = match action {
                        HotKeyAction::CurrentApp => launcher.activate_from_hotkey(
                            anywhere_protocol::InputMode::Environment,
                            window,
                            cx,
                        ),
                        HotKeyAction::Universal => launcher.activate_from_hotkey(
                            anywhere_protocol::InputMode::Search,
                            window,
                            cx,
                        ),
                        HotKeyAction::ExecuteAction(binding) => {
                            launcher.activate_action_shortcut(binding, window, cx)
                        }
                    };
                    let after = launcher.live_session_id();
                    let wait_frontmost = if should_show && after != before {
                        after.and_then(|session_id| launcher.wait_for_frontmost(session_id))
                    } else {
                        None
                    };
                    (should_show, wait_frontmost)
                })
                .unwrap_or((false, None));
            if !should_show {
                continue;
            }
            if let Some(wait) = wait_frontmost {
                let _ = wait.await;
            }
            present_main_window(
                window_handle,
                &launcher,
                &activation_epoch,
                Duration::ZERO,
                MainWindowPresentation::Launcher,
                PostShowFocus::ActiveEditor,
                cx,
            )
            .await;
            tracing::debug!(
                hotkey_to_visible_ms = hotkey_started.elapsed().as_secs_f64() * 1000.0,
                "hotkey_to_visible_ms"
            );
        }
    })
    .detach();
}

fn update_launcher<R>(
    window: AnyWindowHandle,
    launcher: &Entity<LauncherView>,
    cx: &mut impl gpui_kit::AppContext,
    update: impl FnOnce(&mut LauncherView, &mut Window, &mut Context<LauncherView>) -> R,
) -> anyhow::Result<R> {
    window.update(cx, |_, window, cx| {
        launcher.update(cx, |launcher, cx| update(launcher, window, cx))
    })
}
