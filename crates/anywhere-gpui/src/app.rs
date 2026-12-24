//! Assemble the desktop shell and hand off native events and runtime startup.
mod events;
#[cfg(test)]
mod shell_tests;
mod startup;
mod windows;

pub(crate) use windows::tool_window_options;

use self::{
    events::{
        install_status_and_shell_events, spawn_platform_event_loop, spawn_status_action_loop,
    },
    startup::{spawn_runtime_startup, start_live_runtime},
    windows::{app_activation_policy, main_window_options, AuxiliaryWindow},
};
use crate::{launcher::LauncherView, ui::component_theme::install_component_theme, PRODUCT_NAME};
use gpui_kit::{App as GpuiApp, AppContext as _, Context, Entity, Render, Subscription, Window};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

struct ProductShell {
    launcher: Entity<LauncherView>,
    activation_epoch: Arc<AtomicU64>,
    shelf: Option<AuxiliaryWindow>,
    shelf_opening: bool,
    tasks: Option<AuxiliaryWindow>,
    tasks_opening: bool,
    pending_tasks_selection: Option<String>,
    tasks_open_waiters: Vec<tokio::sync::oneshot::Sender<bool>>,
    status_item: Option<crate::platform::StatusItemHost>,
    launcher_events: Option<Subscription>,
    window_closed: Option<Subscription>,
    _window_activation: Option<Subscription>,
}

impl ProductShell {
    fn new(launcher: Entity<LauncherView>, window_activation: Option<Subscription>) -> Self {
        Self {
            launcher,
            activation_epoch: Arc::new(AtomicU64::new(0)),
            shelf: None,
            shelf_opening: false,
            tasks: None,
            tasks_opening: false,
            pending_tasks_selection: None,
            tasks_open_waiters: Vec::new(),
            status_item: None,
            launcher_events: None,
            window_closed: None,
            _window_activation: window_activation,
        }
    }

    fn refresh_appearance(&self, cx: &mut Context<Self>) {
        crate::host::defer_native_window_update(
            cx.weak_entity(),
            self.launcher.read(cx).window_handle(),
            cx,
            crate::platform::refresh_all_window_materials,
            |this, _, cx, _| this.apply_appearance(cx),
        );
    }

    fn live_windows(
        &self,
        cx: &Context<Self>,
    ) -> Vec<(
        gpui_kit::AnyWindowHandle,
        gpui_kit::WeakEntity<LauncherView>,
    )> {
        let mut windows = vec![(
            self.launcher.read(cx).window_handle(),
            self.launcher.downgrade(),
        )];
        if let Some(shelf) = &self.shelf {
            windows.push((shelf.window, shelf.launcher.downgrade()));
        }
        if let Some(tasks) = &self.tasks {
            windows.push((tasks.window, tasks.launcher.downgrade()));
        }
        for (handle, tool) in self.launcher.read(cx).tool_window_handles() {
            windows.push((handle, tool));
        }
        windows
    }

    fn apply_appearance(&self, cx: &mut Context<Self>) {
        cx.set_reduce_motion(crate::platform::uses_reduce_motion());
        install_component_theme(cx);
        for (handle, view) in self.live_windows(cx) {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = view.update(cx, |view, cx| {
                    view.sync_window_background_appearance(window);
                    view.platform_appearance_changed(cx);
                });
            });
        }
        cx.refresh_windows();
    }

    fn hide_launcher(&mut self, cx: &mut Context<Self>) {
        self.activation_epoch.fetch_add(1, Ordering::AcqRel);
        self.launcher
            .update(cx, |launcher, cx| launcher.prepare_hide(cx));
        crate::platform::hide_main_window();
    }
}

impl Render for ProductShell {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        let launcher = self.launcher.downgrade();
        let activation_epoch = self.activation_epoch.clone();
        window.on_window_should_close(cx, move |window, cx| {
            let should_hide = launcher
                .update(cx, |launcher, cx| {
                    launcher.request_main_window_close(window, cx)
                })
                .unwrap_or(true);
            if should_hide {
                activation_epoch.fetch_add(1, Ordering::AcqRel);
                crate::platform::hide_main_window();
            }
            false
        });
        self.launcher.clone()
    }
}

pub fn run(cx: &mut GpuiApp, packages: tokio::sync::mpsc::Receiver<std::path::PathBuf>) {
    gpui_kit::init(cx);
    crate::ui::load_fonts(cx);
    crate::platform::initialize_desktop(cx);
    crate::launcher::bind_keys(cx);
    crate::platform::prepare_window_material();
    install_component_theme(cx);
    cx.set_reduce_motion(crate::platform::uses_reduce_motion());
    cx.set_activation_policy(app_activation_policy());
    let preview = std::env::var_os("ANYWHERE_PREVIEW").is_some();
    let startup_receiver = (!preview).then(start_live_runtime);
    let (status_actions, status_receiver) =
        tokio::sync::mpsc::channel::<crate::platform::StatusItemAction>(64);
    let options = main_window_options(cx);
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        if crate::platform::bind_window_identity(window, PRODUCT_NAME) {
            install_component_theme(cx);
        }
        let launcher = cx.new(|cx| {
            if preview {
                LauncherView::new(window, cx)
            } else {
                LauncherView::starting(window, cx, crate::l10n::Locale::En)
            }
        });
        cx.new(|cx| {
            ProductShell::new(
                launcher,
                crate::platform::observe_launcher_activation(window, cx),
            )
        })
    });
    cx.spawn(async move |cx| {
        let (window_handle, shell) = match opened.await {
            Ok(opened) => opened,
            Err(error) => {
                tracing::error!(%error, "launcher_window_open_failed");
                return;
            }
        };
        cx.update(|cx| {
            crate::host::defer_native_window_update(
                shell.downgrade(),
                window_handle,
                cx,
                || crate::platform::configure_main_window(PRODUCT_NAME),
                |_, _, _, configured| {
                    if !configured {
                        tracing::warn!("launcher_window_configuration_failed");
                    }
                },
            );
            if preview {
                tracing::warn!("ui_preview_uses_fixture_data_without_live_runtime");
                crate::platform::show_main_window_after_launch();
            }
            let launcher_window = window_handle;
            let activation_epoch = shell.read(cx).activation_epoch.clone();
            install_status_and_shell_events(launcher_window, &shell, status_actions, cx);
            if let Some(startup_receiver) = startup_receiver {
                spawn_runtime_startup(
                    startup_receiver,
                    window_handle,
                    shell.clone(),
                    activation_epoch.clone(),
                    packages,
                    cx,
                );
            }
            spawn_status_action_loop(
                status_receiver,
                window_handle,
                shell.clone(),
                activation_epoch,
                cx,
            );
            spawn_platform_event_loop(window_handle, shell, preview, cx);
        });
    })
    .detach();
}
