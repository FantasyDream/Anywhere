pub mod app;
pub mod host;
pub mod l10n;
pub mod launcher;
pub mod platform;
pub mod plugin_open;
pub mod settings;
pub mod ui;
#[cfg(feature = "legacy-webview")]
pub mod web_tool;

pub const PRODUCT_NAME: &str = "Anywhere";
pub const CLIPBOARD_SHELF_TITLE: &str = "Clipboard Shelf";
pub const TASKS_WINDOW_TITLE: &str = "Running Tasks";
pub const BUNDLE_ID: &str = "dev.anywhere.launcher";
pub const MINIMUM_MACOS_MAJOR: u32 = 15;

#[cfg(test)]
pub(crate) mod test_support {
    use gpui_kit::{
        AnyWindowHandle, App, Entity, Render, Task, TestAppContext, Window, WindowOptions,
    };
    use std::future::Future as _;

    pub(crate) fn open_window<V: Render + 'static>(
        cx: &mut TestAppContext,
        options: WindowOptions,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    ) -> (AnyWindowHandle, Entity<V>) {
        let opening = cx.update(|cx| gpui_kit::open_window(options, cx, build));
        cx.run_until_parked();
        ready(opening).expect("window should open")
    }

    pub(crate) fn ready<T: 'static>(task: Task<T>) -> T {
        let mut task = std::pin::pin!(task);
        match task
            .as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
        {
            std::task::Poll::Ready(output) => output,
            std::task::Poll::Pending => {
                panic!("window-open task has not finished after run_until_parked")
            }
        }
    }
}
