//! Product window creation and ownership of detached native tool windows.
use super::ProductShell;
use crate::{
    launcher::{launcher_window_size, ClipboardShelfView, LauncherView, ToolWindowView},
    platform::product_window_background,
    ui::design_tokens::metrics,
    BUNDLE_ID, CLIPBOARD_SHELF_TITLE, PRODUCT_NAME, TASKS_WINDOW_TITLE,
};
use gpui_kit::{
    point, px, size, ActivationPolicy, AnyWindowHandle, App as GpuiApp, AppContext as _, Bounds,
    Context, Entity, Pixels, Size, WindowBounds, WindowKind, WindowOptions,
};

const SHELF_WIDTH: f32 = 458.0;
// Start with five history rows and leave subsequent sizing to the user.
const SHELF_HEIGHT: f32 = metrics::TITLE_BAR_INSET
    + metrics::ROW_HEIGHT
    + metrics::DIVIDER_WIDTH
    + 5. * metrics::ROW_HEIGHT
    + 2. * metrics::LIST_PADDING_Y;
const SHELF_MINIMUM_WIDTH: f32 = 360.0;
const SHELF_MINIMUM_HEIGHT: f32 = 360.0;
const TASKS_MINIMUM_HEIGHT: f32 = 420.0;

pub(super) struct AuxiliaryWindow {
    pub(super) window: AnyWindowHandle,
    pub(super) launcher: Entity<LauncherView>,
}

impl AuxiliaryWindow {
    fn on_next_frame(
        &self,
        cx: &mut GpuiApp,
        initialize: impl FnOnce(&mut LauncherView, &mut Context<LauncherView>) + 'static,
    ) {
        let launcher = self.launcher.clone();
        let _ = self.window.update(cx, |_, window, _| {
            window.on_next_frame(move |_, cx| launcher.update(cx, initialize));
        });
    }
}

impl ProductShell {
    pub(super) fn forget_closed_window(&mut self, id: gpui_kit::WindowId) {
        for auxiliary in [&mut self.shelf, &mut self.tasks] {
            if auxiliary
                .as_ref()
                .is_some_and(|tool| tool.window.window_id() == id)
            {
                *auxiliary = None;
            }
        }
    }

    pub(super) fn open_clipboard_shelf(&mut self, cx: &mut Context<Self>) {
        crate::platform::remember_clipboard_shelf_destination();
        if self.shelf.is_some() {
            if crate::platform::activate_window_after_update(CLIPBOARD_SHELF_TITLE) {
                return;
            }
            self.shelf = None;
        }
        if self.shelf_opening {
            return;
        }
        let Some(live) = self.launcher.read(cx).live_launcher() else {
            return;
        };
        let locale = self.launcher.read(cx).locale();
        let live = live.clone();
        let opened = gpui_kit::open_window(shelf_window_options(cx), cx, move |window, cx| {
            crate::platform::bind_window_identity(window, CLIPBOARD_SHELF_TITLE);
            let launcher =
                cx.new(|cx| LauncherView::clipboard_shelf(window, cx, live.clone(), locale));
            cx.new(|cx| ClipboardShelfView::new(launcher, window, cx))
        });
        self.shelf_opening = true;
        cx.spawn(async move |shell, cx| match opened.await {
            Ok((window, opened_shell)) => {
                let _ = shell.update(cx, |shell, cx| {
                    shell.shelf_opening = false;
                    crate::platform::configure_clipboard_shelf_window_after_update(
                        CLIPBOARD_SHELF_TITLE,
                    );
                    crate::platform::activate_window_after_update(CLIPBOARD_SHELF_TITLE);
                    let launcher = opened_shell.read(cx).launcher.clone();
                    let shelf = AuxiliaryWindow { window, launcher };
                    shelf.on_next_frame(cx, |launcher, cx| launcher.initialize_clipboard_shelf(cx));
                    shell.shelf = Some(shelf);
                });
            }
            Err(error) => {
                tracing::error!(%error, "clipboard_shelf_open_failed");
                let _ = shell.update(cx, |shell, _| shell.shelf_opening = false);
            }
        })
        .detach();
    }

    pub(super) fn open_tasks_window(
        &mut self,
        selected_task_id: Option<String>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Task<bool> {
        if let Some(tasks) = &self.tasks {
            if crate::platform::window_exists(TASKS_WINDOW_TITLE) {
                if let Some(task_id) = selected_task_id {
                    tasks
                        .launcher
                        .update(cx, |launcher, cx| launcher.select_execution(task_id, cx));
                }
                return gpui_kit::Task::ready(true);
            }
            self.tasks = None;
        }
        let (waiter_sender, waiter_receiver) = tokio::sync::oneshot::channel();
        if self.tasks_opening {
            if let Some(task_id) = selected_task_id {
                self.pending_tasks_selection = Some(task_id);
            }
            self.tasks_open_waiters.push(waiter_sender);
            return cx.spawn(async move |_, _| waiter_receiver.await.unwrap_or(false));
        }
        let Some(live) = self.launcher.read(cx).live_launcher() else {
            return gpui_kit::Task::ready(false);
        };
        let locale = self.launcher.read(cx).locale();
        let live = live.clone();
        let main_launcher = self.launcher.downgrade();
        let open_task = gpui_kit::open_window(tasks_window_options(cx), cx, move |window, cx| {
            crate::platform::bind_window_identity(window, TASKS_WINDOW_TITLE);
            let launcher =
                cx.new(|cx| LauncherView::tasks_window(window, cx, live.clone(), locale));
            cx.new(|cx| ToolWindowView::new(launcher, main_launcher, window, cx))
        });
        self.tasks_opening = true;
        self.pending_tasks_selection = selected_task_id;
        self.tasks_open_waiters.push(waiter_sender);
        cx.spawn(async move |shell, cx| match open_task.await {
            Ok((window, opened_shell)) => {
                let _ = shell.update(cx, |shell, cx| {
                    shell.tasks_opening = false;
                    let selected_task_id = shell.pending_tasks_selection.take();
                    crate::platform::configure_tasks_window_after_update(TASKS_WINDOW_TITLE);
                    let launcher = opened_shell.read(cx).launcher.clone();
                    let tasks = AuxiliaryWindow { window, launcher };
                    tasks.on_next_frame(cx, |launcher, cx| {
                        launcher.initialize_tasks_window(selected_task_id, cx);
                    });
                    shell.tasks = Some(tasks);
                    for waiter in shell.tasks_open_waiters.drain(..) {
                        let _ = waiter.send(true);
                    }
                });
            }
            Err(error) => {
                tracing::error!(%error, "tasks_window_open_failed");
                let _ = shell.update(cx, |shell, _| {
                    shell.tasks_opening = false;
                    shell.pending_tasks_selection = None;
                    for waiter in shell.tasks_open_waiters.drain(..) {
                        let _ = waiter.send(false);
                    }
                });
            }
        })
        .detach();
        cx.spawn(async move |_, _| waiter_receiver.await.unwrap_or(false))
    }
}

pub(super) fn main_window_options(cx: &mut GpuiApp) -> WindowOptions {
    let window_size = launcher_window_size();
    let mut options = WindowOptions {
        window_bounds: Some(launcher_window_bounds(window_size, cx)),
        titlebar: Some(gpui_kit::TitlebarOptions {
            title: Some(PRODUCT_NAME.into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        is_resizable: false,
        window_background: product_window_background(),
        app_id: Some(BUNDLE_ID.to_owned()),
        ..Default::default()
    };
    crate::platform::configure_launcher_window_options(&mut options);
    options
}

fn launcher_window_bounds(
    window_size: gpui_kit::Size<gpui_kit::Pixels>,
    cx: &GpuiApp,
) -> WindowBounds {
    let window_size = constrained_window_size(window_size, cx);
    let Some(display) = cx.primary_display() else {
        return WindowBounds::centered(None, window_size, cx);
    };
    let visible = display.visible_bounds();
    let max_x = visible.origin.x + (visible.size.width - window_size.width).max(Pixels::default());
    let top_gap = visible.size.height * crate::platform::LAUNCHER_TOP_INSET_RATIO as f32;
    let y =
        crate::platform::window_origin_from_top(visible.size.height, window_size.height, top_gap);
    let origin = point(
        (visible.origin.x + (visible.size.width - window_size.width) * 0.5)
            .clamp(visible.origin.x, max_x),
        visible.origin.y + y,
    );
    WindowBounds::Windowed(Bounds::new(origin, window_size))
}

fn constrained_window_size(
    requested: gpui_kit::Size<gpui_kit::Pixels>,
    cx: &GpuiApp,
) -> gpui_kit::Size<gpui_kit::Pixels> {
    let Some(display) = cx.primary_display() else {
        return requested;
    };
    let visible = display.visible_bounds();
    let (width, height) = crate::platform::constrained_window_extent(
        visible.size.width.as_f32(),
        visible.size.height.as_f32(),
        requested.width.as_f32(),
        requested.height.as_f32(),
        metrics::SPACE_LG,
    );
    size(px(width), px(height))
}

pub(super) fn app_activation_policy() -> ActivationPolicy {
    ActivationPolicy::Accessory
}

pub(super) fn shelf_window_options(cx: &mut GpuiApp) -> WindowOptions {
    auxiliary_window_options(
        CLIPBOARD_SHELF_TITLE.into(),
        size(px(SHELF_WIDTH), px(SHELF_HEIGHT)),
        size(px(SHELF_MINIMUM_WIDTH), px(SHELF_MINIMUM_HEIGHT)),
        cx,
    )
}

pub(crate) fn tool_window_options(title: String, cx: &mut GpuiApp) -> WindowOptions {
    auxiliary_window_options(
        title,
        tasks_window_size(),
        size(
            px(metrics::LAUNCHER_REFLOW_WIDTH),
            px(crate::ui::TOOL_WINDOW_MIN_HEIGHT),
        ),
        cx,
    )
}

pub(super) fn tasks_window_options(cx: &mut GpuiApp) -> WindowOptions {
    auxiliary_window_options(
        TASKS_WINDOW_TITLE.into(),
        size(px(crate::ui::TASKS_WINDOW_WIDTH), px(TASKS_MINIMUM_HEIGHT)),
        size(px(metrics::LAUNCHER_REFLOW_WIDTH), px(TASKS_MINIMUM_HEIGHT)),
        cx,
    )
}

fn tasks_window_size() -> Size<Pixels> {
    size(
        px(crate::ui::TASKS_WINDOW_WIDTH),
        px(crate::ui::TASKS_WINDOW_HEIGHT),
    )
}

fn auxiliary_window_options(
    title: String,
    requested: Size<Pixels>,
    minimum: Size<Pixels>,
    cx: &mut GpuiApp,
) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::centered(
            None,
            constrained_window_size(requested, cx),
            cx,
        )),
        titlebar: Some(gpui_kit::TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: true,
            traffic_light_position: crate::platform::auxiliary_window_traffic_light_position(),
        }),
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        is_resizable: true,
        is_minimizable: true,
        window_min_size: Some(constrained_window_size(minimum, cx)),
        window_background: product_window_background(),
        app_id: Some(BUNDLE_ID.to_owned()),
        ..Default::default()
    }
}
