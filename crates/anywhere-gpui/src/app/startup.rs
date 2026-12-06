//! Load local services outside GPUI and attach them after the shell opens.
use super::{events::install_global_hotkeys, ProductShell};
use crate::{
    host::{HotKeyController, LiveLauncher},
    launcher::locale_for_language,
    PRODUCT_NAME,
};
use gpui_kit::{AnyWindowHandle, App as GpuiApp, Entity};
use std::sync::Arc;

use tokio::sync::oneshot;

type Startup = oneshot::Receiver<anyhow::Result<Arc<LiveLauncher>>>;

pub(super) fn spawn_runtime_startup(
    startup: std::io::Result<Startup>,
    window: AnyWindowHandle,
    shell: Entity<ProductShell>,
    packages: tokio::sync::mpsc::Receiver<std::path::PathBuf>,
    cx: &mut GpuiApp,
) {
    cx.spawn(async move |cx| {
        let live = match startup {
            Ok(receiver) => receiver.await.unwrap_or_else(|_| {
                Err(anyhow::anyhow!(
                    "runtime startup worker stopped unexpectedly"
                ))
            }),
            Err(error) => Err(anyhow::anyhow!(
                "could not create the runtime startup worker: {error}"
            )),
        };
        let (live, preferences) = match live.and_then(|live| {
            use anyhow::Context as _;
            let preferences = live.preferences().context("preferences are unavailable")?;
            Ok((live, preferences))
        }) {
            Ok(ready) => ready,
            Err(error) => {
                tracing::error!(%error, "shared_runtime_unavailable");
                let message = format!("Anywhere could not open its local runtime: {error:#}");
                let _ = window.update(cx, |_, _, cx| {
                    let launcher = shell.read(cx).launcher.clone();
                    launcher.update(cx, |launcher, cx| launcher.set_startup_error(message, cx));
                });
                return;
            }
        };
        let (hotkeys, hotkey_error) = match HotKeyController::new(&preferences) {
            Ok(controller) => {
                let error = controller.registration_error().map(str::to_owned);
                (Some(controller), error)
            }
            Err(error) => {
                tracing::error!(%error, "global_hotkey_manager_unavailable");
                (None, Some(format!("{error:#}")))
            }
        };
        let locale = locale_for_language(preferences.ui_language);
        let effective = crate::host::registered_preferences(&preferences, hotkeys.as_ref());
        let labels = crate::platform::StatusMenuLabels::new(locale, &effective);
        let attached = window.update(cx, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.launcher.update(cx, |launcher, cx| {
                    launcher.attach_runtime(live, hotkeys, hotkey_error, window, cx);
                    if crate::platform::activate_launcher_on_runtime_ready(window) {
                        launcher.activate_from_menu(
                            anywhere_protocol::InputMode::Search,
                            window,
                            cx,
                        );
                    }
                });
                if crate::platform::set_application_appearance(preferences.ui_theme.appearance()) {
                    shell.refresh_appearance(cx);
                }
                if let Some(status_item) = shell.status_item.as_ref() {
                    status_item.update_labels(&labels);
                }
            });
        });
        if attached.is_ok() {
            install_global_hotkeys(cx, window, &shell);
            spawn_package_open_loop(packages, window, shell.downgrade(), cx);
        }
    })
    .detach();
}

fn spawn_package_open_loop(
    mut packages: tokio::sync::mpsc::Receiver<std::path::PathBuf>,
    window: AnyWindowHandle,
    shell: gpui_kit::WeakEntity<ProductShell>,
    cx: &mut gpui_kit::AsyncApp,
) {
    cx.spawn(async move |cx| {
        while let Some(path) = packages.recv().await {
            let opened = window.update(cx, |_, window, cx| {
                shell
                    .update(cx, |shell, cx| {
                        shell.launcher.update(cx, |launcher, cx| {
                            launcher.open_package_review(path, window, cx)
                        })
                    })
                    .unwrap_or(false)
            });
            match opened {
                Ok(true) => {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(80))
                        .await;
                    if !crate::platform::configure_settings_window(PRODUCT_NAME) {
                        tracing::warn!("settings_window_configuration_failed");
                    }
                    crate::platform::show_main_window();
                }
                Ok(false) => {}
                Err(_) => break,
            }
        }
    })
    .detach();
}

pub(super) fn start_live_runtime() -> std::io::Result<Startup> {
    start_runtime_worker(|| LiveLauncher::open().map(Arc::new))
}

pub(super) fn start_runtime_worker(
    operation: impl FnOnce() -> anyhow::Result<Arc<LiveLauncher>> + Send + 'static,
) -> std::io::Result<Startup> {
    let (sender, receiver) = oneshot::channel();
    std::thread::Builder::new()
        .name("anywhere-startup".to_owned())
        .spawn(move || {
            let _ = sender.send(operation());
        })?;
    Ok(receiver)
}
