use super::*;
use crate::host::{
    NativePackage, NativePackageCommand, NativePackageCommandRuntime, NativePackagePermission,
    NativePackageReview,
};
use crate::launcher::view::web::PackageTab;
use anywhere_protocol::native_plugin::NativeInputPolicy;
use std::collections::BTreeMap;

fn native_package(id: &str, builtin: bool) -> NativePackage {
    NativePackage {
        source_id: format!("source-{id}"),
        id: id.into(),
        name: id.into(),
        version: "1.0.0".into(),
        digest: "abc123".into(),
        entry: "plugin.js".into(),
        enabled: true,
        available: true,
        rollback: false,
        builtin,
        permissions: vec![
            NativePackagePermission::ContextRead {
                types: vec!["core.text".into()],
            },
            NativePackagePermission::ClipboardWriteText {},
            NativePackagePermission::LocalStorage {
                keys: vec!["indent".into()],
            },
        ],
        storage_keys: vec!["indent".into()],
        open_action_id: (!builtin).then(|| format!("native:{id}:open")),
    }
}

fn web_package(id: &str) -> crate::host::WebPackage {
    crate::host::WebPackage {
        source_id: "source".into(),
        id: id.into(),
        name: id.into(),
        version: "1.0.0".into(),
        digest: "def456".into(),
        entry: "index.html".into(),
        enabled: true,
        available: true,
        rollback: false,
        builtin: false,
        permission_count: 1,
        open_action_id: None,
        diagnostics: Vec::new(),
    }
}

fn native_review() -> NativePackageReview {
    NativePackageReview {
        token: "native-token".into(),
        id: "dev.example.native".into(),
        name: "Native Example".into(),
        version: "1.2.0".into(),
        digest: "0123456789abcdef0123456789abcdef".into(),
        permissions: vec![
            NativePackagePermission::ContextRead {
                types: vec!["core.text".into()],
            },
            NativePackagePermission::ClipboardWriteText {},
            NativePackagePermission::LocalStorage {
                keys: vec!["indent".into()],
            },
        ],
        updating: false,
        same_version: None,
        commands: vec![
            NativePackageCommand {
                id: "open".into(),
                entrypoint: "open".into(),
                subtitle: None,
                icon: None,
                keywords: vec![],
                require_input_match: false,
                page: None,
                title: "Open workspace".into(),
                localized_titles: BTreeMap::from([("zh".into(), "打开工作台".into())]),
                runtime: NativePackageCommandRuntime::Workspace,
                accepts: vec!["core.text".into()],
                input_policy: NativeInputPolicy::Optional,
            },
            NativePackageCommand {
                id: "copy".into(),
                entrypoint: "copy".into(),
                subtitle: None,
                icon: None,
                keywords: vec![],
                require_input_match: false,
                page: None,
                title: "Copy result".into(),
                localized_titles: BTreeMap::new(),
                runtime: NativePackageCommandRuntime::Background,
                accepts: vec!["core.text".into()],
                input_policy: NativeInputPolicy::Required,
            },
        ],
        command_count: 2,
        resolver_count: 1,
        workspace_count: 1,
        background_action_count: 1,
        permissions_added: Vec::new(),
        permissions_removed: Vec::new(),
        permission_scopes: Vec::new(),
    }
}

#[gpui_kit::test]
fn native_package_manager_tab_switches_between_web_and_native_lists(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_screen(Screen::WebPackages, window, cx);
        view.web.apply(vec![web_package("web-pkg")]);
        view.web_surface
            .native
            .model
            .apply(vec![native_package("native-pkg", true)]);
        view.web_surface.package_tab = PackageTab::Native;
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("native-package-0").is_some());
        assert!(window.try_find("web-package-0").is_none());
        window.click("package-tab-web", cx);
    });
    render_and_update(cx, window, |window, cx| {
        assert_eq!(view.read(cx).web_surface.package_tab, PackageTab::Web);
        assert!(window.try_find("web-package-0").is_some());
        assert!(window.try_find("native-package-0").is_none());
        window.click("package-tab-native", cx);
    });
    render_and_update(cx, window, |window, cx| {
        assert_eq!(view.read(cx).web_surface.package_tab, PackageTab::Native);
        assert!(window.try_find("native-package-0").is_some());
    });
}

#[gpui_kit::test]
fn native_package_review_blocks_list_navigation_and_cancels_first(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_screen(Screen::WebPackages, window, cx);
        view.web_surface.package_tab = PackageTab::Native;
        view.web_surface.native.model.apply(vec![
            native_package("first", false),
            native_package("second", false),
        ]);
        view.web_surface.native.review = Some(native_review());
        cx.notify();
    });
    dispatch_shortcut(cx, window, "down");
    cx.update_window(window, |_, window, cx| window.press("enter", cx))
        .unwrap();
    read_view(cx, &view, |view, _| {
        assert_eq!(view.web_surface.native.model.selected, 0);
        assert!(view.web_surface.native.review.is_some());
    });
    dispatch_shortcut(cx, window, "escape");
    read_view(cx, &view, |view, _| {
        assert_eq!(view.screen, Screen::WebPackages);
        assert!(view.web_surface.native.review.is_none());
    });
    dispatch_shortcut(cx, window, "down");
    cx.update(|cx| assert_eq!(view.read(cx).web_surface.native.model.selected, 1));
    dispatch_shortcut(cx, window, "escape");
    cx.update(|cx| assert_eq!(view.read(cx).screen, Screen::Settings));
}

#[gpui_kit::test]
fn native_package_removal_confirmation_restores_focus(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_screen(Screen::WebPackages, window, cx);
        view.web_surface.package_tab = PackageTab::Native;
        view.web_surface
            .native
            .model
            .apply(vec![native_package("pkg", false)]);
        view.surface_focus_handle.focus(window, cx);
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    update_window(cx, window, |window, cx| {
        window.click("native-package-more", cx)
    });
    dispatch_shortcut(cx, window, "down");
    dispatch_shortcut(cx, window, "enter");
    render_and_update(cx, window, |window, cx| {
        let view = view.read(cx);
        assert_eq!(
            view.web_surface.native.uninstall_target.as_deref(),
            Some("pkg")
        );
        assert!(view
            .web_surface
            .package_focus()
            .unwrap()
            .confirm_cancel_focus
            .is_focused(window));
    });
    dispatch_shortcut(cx, window, "right");
    render_and_update(cx, window, |window, cx| {
        assert!(view
            .read(cx)
            .web_surface
            .package_focus()
            .unwrap()
            .confirm_accept_focus
            .is_focused(window));
    });
    dispatch_shortcut(cx, window, "left");
    dispatch_shortcut(cx, window, "space");
    render_and_update(cx, window, |window, cx| {
        let view = view.read(cx);
        assert!(view.web_surface.native.uninstall_target.is_none());
        assert_eq!(view.screen, Screen::WebPackages);
        assert!(view
            .web_surface
            .package_focus()
            .unwrap()
            .package_more_focus
            .is_focused(window));
    });
}

#[gpui_kit::test]
fn native_package_review_actions_stay_inside_the_window(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, _window| {
        view.screen = Screen::WebPackages;
        view.web_surface.package_tab = PackageTab::Native;
        view.locale = Locale::Zh;
        view.preferences.ui_text_scale = UiTextScale::Largest;
        let mut review = native_review();
        review.permissions = vec![
            NativePackagePermission::ContextRead {
                types: vec!["core.text".into()],
            };
            40
        ];
        view.web_surface.native.review = Some(review);
        cx.notify();
    });
    sync_test_viewport(cx, window, gpui_kit::size(px(416.), px(320.)));
    render_and_update(cx, window, |window, _cx| {
        let review = window.find("native-package-review").bounds();
        let cancel = window.find("cancel-native-review").bounds();
        let approve = window.find("approve-native-package").bounds();
        let viewport = window.viewport_size();
        assert!(review.bottom() > review.top());
        for button in [cancel, approve] {
            assert!(button.top() >= review.bottom());
            assert!(button.bottom() <= viewport.height);
            assert!(button.left() >= px(0.));
            assert!(button.right() <= viewport.width);
        }
        assert!(cancel.right() <= approve.left());
    });
    dispatch_shortcut(cx, window, "down");
    read_view(cx, &view, |view, _| {
        assert!(view.scrolls.package_review.offset().y < px(0.));
    });
    dispatch_shortcut(cx, window, "end");
    read_view(cx, &view, |view, _| {
        let scroll = &view.scrolls.package_review;
        assert!(scroll.max_offset().y > px(0.));
        assert_eq!(scroll.offset().y, -scroll.max_offset().y);
    });
    dispatch_shortcut(cx, window, "home");
    read_view(cx, &view, |view, _| {
        assert_eq!(view.scrolls.package_review.offset().y, px(0.))
    });
}

#[gpui_kit::test]
fn applying_native_package_statuses_updates_model_or_notice(cx: &mut TestAppContext) {
    let (_window, view) = open_view(cx);
    update_view(cx, &view, |view, _cx| {
        view.apply_native_package_result(Err("package conflict".into()));
        assert_eq!(view.notice.as_deref(), Some("package conflict"));
        view.apply_native_package_result(Ok(vec![native_package("one", false)]));
        assert!(view.notice.is_none());
        assert_eq!(view.web_surface.native.model.packages[0].id, "one");
    });
}

#[gpui_kit::test]
fn native_uninstall_confirmation_expires_on_same_version_reinstall(cx: &mut TestAppContext) {
    let (_, view) = open_view(cx);
    update_view(cx, &view, |view, _| {
        let mut package = native_package("pkg", false);
        view.apply_native_package_result(Ok(vec![package.clone()]));
        view.web_surface.native.uninstall_target = Some(package.id.clone());
        view.apply_native_package_result(Ok(vec![package.clone()]));
        assert!(view.web_surface.native.uninstall_target.is_some());
        package.source_id = "reinstalled".into();
        view.apply_native_package_result(Ok(vec![package]));
        assert!(view.web_surface.native.uninstall_target.is_none());
    });
}

#[gpui_kit::test]
fn web_uninstall_confirmation_expires_on_reinstall_or_digest_change(cx: &mut TestAppContext) {
    let (_, view) = open_view(cx);
    update_view(cx, &view, |view, _| {
        let mut package = web_package("pkg");
        view.apply_package_result(Ok(vec![package.clone()]));
        view.web_surface.uninstall_target = Some(package.id.clone());
        view.apply_package_result(Ok(vec![package.clone()]));
        assert!(view.web_surface.uninstall_target.is_some());
        package.source_id.push('1');
        view.apply_package_result(Ok(vec![package.clone()]));
        assert!(view.web_surface.uninstall_target.is_none());
        view.web_surface.uninstall_target = Some(package.id.clone());
        package.digest.push('1');
        view.apply_package_result(Ok(vec![package]));
        assert!(view.web_surface.uninstall_target.is_none());
    });
}

#[gpui_kit::test]
fn web_packages_tab_and_arrow_keys_cycle_sidebar_categories(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.screen = Screen::WebPackages;
        view.web_surface.package_tab = PackageTab::All;
        view.surface_focus_handle.focus(window, cx);
        cx.notify();
    });
    render_and_update(cx, window, |window, cx| {
        window.press("tab", cx);
    });
    read_view(cx, &view, |view, _| {
        assert_eq!(view.web_surface.package_tab, PackageTab::Native);
    });
    render_and_update(cx, window, |window, cx| {
        window.press("right", cx);
    });
    read_view(cx, &view, |view, _| {
        assert_eq!(view.web_surface.package_tab, PackageTab::Web);
    });
    render_and_update(cx, window, |window, cx| {
        window.press("left", cx);
    });
    read_view(cx, &view, |view, _| {
        assert_eq!(view.web_surface.package_tab, PackageTab::Native);
    });
}

#[gpui_kit::test]
fn short_native_approval_fits_above_footer_and_all_tab_keeps_open(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view_in_window(cx, window, &view, |view, cx, window| {
        view.open_screen(Screen::WebPackages, window, cx);
        view.locale = Locale::Zh;
        view.web_surface.package_tab = PackageTab::Native;
        view.web_surface
            .native
            .model
            .apply(vec![native_package("example", false)]);
        let mut review = native_review();
        review.commands.truncate(1);
        review.command_count = 1;
        review.background_action_count = 0;
        review.resolver_count = 0;
        review.permissions.truncate(2);
        view.web_surface.native.review = Some(review);
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, cx| {
        assert_eq!(view.read(cx).scrolls.package_review.max_offset().y, px(0.));
        assert!(
            window.find("approve-native-package").bounds().bottom()
                <= window.viewport_size().height
        );
    });
    dispatch_shortcut(cx, window, "escape");
    render_and_update(cx, window, |window, cx| {
        assert!(window.try_find("open-installed-native-plugin").is_some());
        window.click("package-tab-all", cx);
    });
    render_and_update(cx, window, |window, cx| {
        assert_eq!(view.read(cx).web_surface.package_tab, PackageTab::All);
        assert!(window.try_find("open-installed-native-plugin").is_some());
    });
}
