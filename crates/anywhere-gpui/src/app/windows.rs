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

const SHELF_WIDTH: f32 = 480.0;
const SHELF_HEIGHT: f32 = 520.0;
const SHELF_MINIMUM_EDGE: f32 = 360.0;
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
        let Some(live) = self.launcher.read(cx).live_launcher() else {
            return;
        };
        let locale = self.launcher.read(cx).locale();
        let opened = gpui_kit::open_window(shelf_window_options(cx), cx, |window, cx| {
            crate::platform::bind_window_identity(window, CLIPBOARD_SHELF_TITLE);
            let launcher =
                cx.new(|cx| LauncherView::clipboard_shelf(window, cx, live.clone(), locale));
            cx.new(|cx| ClipboardShelfView::new(launcher, window, cx))
        });
        match opened {
            Ok((window, shell)) => {
                crate::platform::configure_clipboard_shelf_window_after_update(
                    CLIPBOARD_SHELF_TITLE,
                );
                crate::platform::activate_window_after_update(CLIPBOARD_SHELF_TITLE);
                let launcher = shell.read(cx).launcher.clone();
                let shelf = AuxiliaryWindow { window, launcher };
                shelf.on_next_frame(cx, |launcher, cx| launcher.initialize_clipboard_shelf(cx));
                self.shelf = Some(shelf);
            }
            Err(error) => tracing::error!(%error, "clipboard_shelf_open_failed"),
        }
    }

    pub(super) fn open_tasks_window(
        &mut self,
        selected_task_id: Option<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(tasks) = &self.tasks {
            if crate::platform::window_exists(TASKS_WINDOW_TITLE) {
                if let Some(task_id) = selected_task_id {
                    tasks
                        .launcher
                        .update(cx, |launcher, cx| launcher.select_execution(task_id, cx));
                }
                return true;
            }
            self.tasks = None;
        }
        let Some(live) = self.launcher.read(cx).live_launcher() else {
            return false;
        };
        let locale = self.launcher.read(cx).locale();
        let main_launcher = self.launcher.downgrade();
        let opened = gpui_kit::open_window(tasks_window_options(cx), cx, |window, cx| {
            crate::platform::bind_window_identity(window, TASKS_WINDOW_TITLE);
            let launcher =
                cx.new(|cx| LauncherView::tasks_window(window, cx, live.clone(), locale));
            cx.new(|cx| ToolWindowView::new(launcher, main_launcher, window, cx))
        });
        match opened {
            Ok((window, shell)) => {
                crate::platform::configure_tasks_window_after_update(TASKS_WINDOW_TITLE);
                let tasks = AuxiliaryWindow {
                    window,
                    launcher: shell.read(cx).launcher.clone(),
                };
                tasks.on_next_frame(cx, |launcher, cx| {
                    launcher.initialize_tasks_window(selected_task_id, cx);
                });
                self.tasks = Some(tasks);
                true
            }
            Err(error) => {
                tracing::error!(%error, "tasks_window_open_failed");
                false
            }
        }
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
        return WindowBounds::centered(window_size, cx);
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
        size(px(SHELF_MINIMUM_EDGE), px(SHELF_MINIMUM_EDGE)),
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
        tasks_window_size(),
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
