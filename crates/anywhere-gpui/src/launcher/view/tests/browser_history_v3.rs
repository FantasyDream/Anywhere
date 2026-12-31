use super::*;
use crate::host::{BrowserKind, BrowserWorkbenchAvailability, BrowserWorkbenchMode};
use crate::launcher::view::tests::fixtures_v3::WINDOWS_SIMULATED_PROFILE;

#[gpui_kit::test]
fn v3_browser_and_history_dimensions_live_tabs_gating_and_cleanup(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    // 1. ApplicationHistory sizes to the empty state and footer.
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_screen(Screen::ApplicationHistory, window, cx);
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        assert_eq!(window.viewport_size(), gpui_kit::size(px(820.), px(252.5)));
        assert!(window.try_find("app-history-footer").is_none());
        window.press("escape", cx);
        assert_eq!(view.read(cx).screen, Screen::Launcher);
    });

    // 2. BrowserWorkbench on Windows profile hides Tabs cleanly and defaults to Bookmarks.
    let windows = WINDOWS_SIMULATED_PROFILE;
    assert!(!windows.supports_live_tabs);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.browser.model.supports_live_tabs = windows.supports_live_tabs;
        view.browser
            .model
            .begin_open(BrowserKind::Edge, BrowserWorkbenchMode::Tabs);
        view.browser.model.loading = false;
        view.browser.model.availability = BrowserWorkbenchAvailability::Ready;
        view.screen = Screen::BrowserWorkbench;
        let _ = window;
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        assert_eq!(window.viewport_size(), gpui_kit::size(px(870.), px(295.5)));
        assert_eq!(
            view.read(cx).browser.model.mode,
            BrowserWorkbenchMode::Bookmarks
        );
        assert!(window.try_find("browser-modes").is_some());
        assert!(window.try_find("browser-mode-tabs").is_none());
        assert!(window.try_find("browser-mode-bookmarks").is_some());
        assert!(window.try_find("browser-mode-history").is_some());
        assert!(window.try_find("browser-footer").is_none());
        assert!(window.try_find("browser-footer-primary").is_none());
        assert!(window.try_find("browser-footer-actions").is_none());
        window.press("escape", cx);
        assert!(view.read(cx).browser.model.items.is_empty());
    });
}
