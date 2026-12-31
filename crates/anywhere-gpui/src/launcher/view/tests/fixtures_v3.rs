//! Shared V3 test fixtures covering light/dark themes, text scales, long bilingual
//! titles, empty/disabled states, simulated platform capabilities, and runtime
//! observability counters.
use super::*;
use crate::host::UiTextScale;
use crate::platform::WindowAppearance;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SimulatedPlatformProfile {
    pub name: &'static str,
    pub ui_font: &'static str,
    pub mono_font: &'static str,
    pub primary_modifier: &'static str,
    pub safe_top_inset: f32,
    pub supports_live_tabs: bool,
    pub supports_accessibility_menus: bool,
}

pub(super) const MACOS_SIMULATED_PROFILE: SimulatedPlatformProfile = SimulatedPlatformProfile {
    name: "macos-simulated",
    ui_font: ".SystemUIFont",
    mono_font: "Menlo",
    primary_modifier: "⌘",
    safe_top_inset: 28.0,
    supports_live_tabs: true,
    supports_accessibility_menus: true,
};

pub(super) const WINDOWS_SIMULATED_PROFILE: SimulatedPlatformProfile = SimulatedPlatformProfile {
    name: "windows-simulated",
    ui_font: "Segoe UI Variable Text",
    mono_font: "Consolas",
    primary_modifier: "Ctrl+",
    safe_top_inset: 32.0,
    supports_live_tabs: false,
    supports_accessibility_menus: false,
};

pub(super) fn v3_simulated_profiles() -> [SimulatedPlatformProfile; 2] {
    [MACOS_SIMULATED_PROFILE, WINDOWS_SIMULATED_PROFILE]
}

pub(super) fn v3_theme_variants() -> [(WindowAppearance, bool, bool); 4] {
    [
        (WindowAppearance::Light, false, false),
        (WindowAppearance::Dark, false, false),
        (WindowAppearance::Light, true, true),
        (WindowAppearance::Dark, true, true),
    ]
}

pub(super) fn v3_text_scales() -> [UiTextScale; 3] {
    UiTextScale::ALL
}

pub(super) fn v3_bilingual_and_disabled_rows() -> Vec<LauncherRow> {
    vec![
        LauncherRow {
            id: SharedString::from("long-zh-app"),
            title: SharedString::from(
                "超长中文应用与工作区标题示例：跨平台统一设计系统与实时文件索引工作台",
            ),
            subtitle: Some(SharedString::from(
                "/Users/example/Documents/工作空间/跨平台统一设计系统/非常长的子目录路径示例",
            )),
            subtitle_is_path: true,
            shortcut: Some(SharedString::from("⌘1")),
            icon: "app".to_owned(),
            kind: CandidateKind::Application,
            enabled: true,
            is_menu: false,
            menu_path: Vec::new(),
            command_id: Some("app.open".to_owned()),
            file_kind: None,
            source_label: Some(SharedString::from("Application")),
            icon_identity: None,
            execution_context_id: None,
            primary_action: true,
        },
        LauncherRow {
            id: SharedString::from("long-en-disabled"),
            title: SharedString::from(
                "Very Long English Action Title Requiring Explicit Truncation Without Overflow",
            ),
            subtitle: Some(SharedString::from(
                "Disabled because Accessibility permission is not granted on this workspace",
            )),
            subtitle_is_path: false,
            shortcut: None,
            icon: "lock".to_owned(),
            kind: CandidateKind::Action,
            enabled: false,
            is_menu: false,
            menu_path: Vec::new(),
            command_id: Some("action.disabled".to_owned()),
            file_kind: None,
            source_label: Some(SharedString::from("Action")),
            icon_identity: None,
            execution_context_id: None,
            primary_action: false,
        },
    ]
}

#[gpui_kit::test]
fn v3_shared_fixtures_drive_existing_launcher_and_record_observability(cx: &mut TestAppContext) {
    let before_webviews = crate::launcher::view::observability::webview_creation_count();
    let (window, view) = open_view(cx);

    for profile in v3_simulated_profiles() {
        assert!(!profile.ui_font.is_empty(), "{}", profile.name);
        assert!(!profile.mono_font.is_empty(), "{}", profile.name);
        assert!(!profile.primary_modifier.is_empty(), "{}", profile.name);
        assert!(profile.safe_top_inset >= 0.0, "{}", profile.name);
    }

    for (appearance, opaque, contrast) in v3_theme_variants() {
        let palette = crate::ui::theme::palette_for(appearance, opaque, contrast);
        assert_ne!(palette.primary, 0);
    }

    for scale in v3_text_scales() {
        update_window(cx, window, |window, cx| {
            view.update(cx, |view, cx| {
                view.update_tool_presentation(Locale::Zh, scale, window, cx);
                view.model.rows = v3_bilingual_and_disabled_rows().into();
                view.model.select_row(0);
                view.focus_launcher_input(window, cx);
                cx.notify();
            });
            window.render_frame(cx);

            let counters = view.read(cx).observability_counters();
            assert_eq!(counters.webview_created_count, before_webviews);
            assert!(counters.focus_transitions >= 1);
            assert_eq!(counters.loaded_file_pages, 0);
            assert_eq!(counters.loaded_file_candidates, 0);
        });
    }

    // Empty state fixture renders cleanly with zero webview creations.
    update_window(cx, window, |window, cx| {
        view.update(cx, |view, cx| {
            view.model.rows = Vec::new().into();
            view.model.selected = 0;
            cx.notify();
        });
        window.render_frame(cx);
        let counters = view.read(cx).observability_counters();
        assert_eq!(counters.webview_created_count, before_webviews);
    });
}

#[test]
fn v3_components_and_tool_icons_share_unified_cross_platform_specs() {
    use crate::launcher::components::{ListRow, RowKind, RowVisualState, ToolIconKind};

    assert_eq!(RowKind::Recent.height_at(1.0), 60.0);
    assert_eq!(RowKind::Search.height_at(1.0), 60.0);
    assert_eq!(RowKind::Search.step_at(1.0), 60.0);
    assert_eq!(RowKind::CurrentApp.height_at(1.0), 60.0);
    assert_eq!(RowKind::CurrentApp.step_at(1.0), 60.0);

    for id in [
        "files",
        "clip",
        "browser",
        "json",
        "history",
        "text",
        "transform",
        "snips",
        "tasks",
        "packages",
        "settings",
        "all",
    ] {
        let icon = ToolIconKind::from_tool_id(id);
        assert!(!icon.icon_name().path().is_empty(), "{id}");
    }

    let _inactive = ListRow::new("row-inactive")
        .row_kind(RowKind::Recent)
        .visual_state(RowVisualState {
            enabled: true,
            selected: true,
            active_region: false,
            hovered: true,
            keyboard_focus: true,
        })
        .title("未激活高亮但保留逻辑选中")
        .build();
}

#[gpui_kit::test]
fn v3_result_list_renders_virtualized_slice_across_states(cx: &mut TestAppContext) {
    let (window, view) = open_view(cx);
    update_view(cx, &view, |view, cx| {
        let mut rows: Vec<LauncherRow> = v3_bilingual_and_disabled_rows();
        for index in 2..200 {
            rows.push(file_row(
                &format!("item-{index}"),
                &format!("File-{index}.rs"),
            ));
        }
        view.model.rows = rows.into();
        view.model.select_row(0);
        cx.notify();
    });
    sync_test_viewport_to_desired(cx, window, &view);
    render_and_update(cx, window, |window, _cx| {
        assert!(window.try_find("candidate-0").is_some());
        assert!(window.try_find("candidate-1").is_some());
        assert!(
            window.try_find("candidate-150").is_none(),
            "uniform_list must virtualize rows instead of building all 200 rows"
        );
    });
}

#[test]
fn v3_desktop_tokens_and_window_tint_contrast() {
    use crate::ui::{design_tokens::desktop, theme};

    fn channel(byte: u8) -> f64 {
        let c = f64::from(byte) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn blend(fg: u32, bg: u32) -> (u8, u8, u8) {
        let a = f64::from((fg >> 24) & 0xff) / 255.0;
        let mix = |shift: u32| -> u8 {
            let f = f64::from((fg >> shift) & 0xff);
            let b = f64::from((bg >> shift) & 0xff);
            (f * a + b * (1.0 - a)).round() as u8
        };
        (mix(16), mix(8), mix(0))
    }

    fn luminance(rgb: (u8, u8, u8)) -> f64 {
        0.2126 * channel(rgb.0) + 0.7152 * channel(rgb.1) + 0.0722 * channel(rgb.2)
    }

    fn contrast(fg: u32, bg: (u8, u8, u8)) -> f64 {
        let l1 = luminance((
            ((fg >> 16) & 0xff) as u8,
            ((fg >> 8) & 0xff) as u8,
            (fg & 0xff) as u8,
        ));
        let l2 = luminance(bg);
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    for palette in [desktop::LIGHT, desktop::DARK] {
        let tint_alpha = palette.window_tint >> 24;
        assert!(tint_alpha > 0 && tint_alpha < 255);
        for backdrop in [0xff00_0000_u32, 0xffff_ffff, 0xffff_0000, 0xff00_66ff] {
            let composited = blend(palette.window_tint, backdrop);
            for (name, ink) in [
                ("primary", palette.primary),
                ("secondary", palette.secondary),
                ("muted", palette.muted),
                ("accent", palette.accent),
                ("warning", palette.warning),
                ("danger", palette.danger),
                ("success", palette.success),
            ] {
                let ratio = contrast(ink, composited);
                assert!(ratio >= 4.5, "{name} contrast {ratio:.2} on {backdrop:#x}");
            }
            let focus_ratio = contrast(palette.focus_ring, composited);
            assert!(
                focus_ratio >= 3.0,
                "focus contrast {focus_ratio:.2} on {backdrop:#x}"
            );
        }
        for backdrop in [0xff00_0000_u32, 0xffff_ffff, 0xffff_0000, 0xff00_66ff] {
            let (r, g, b) = blend(palette.window_tint, backdrop);
            let packed = 0xff00_0000_u32 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
            let selected_bg = blend(palette.selection_fill, packed);
            assert!(contrast(palette.selection_ink, selected_bg) >= 4.5);
        }
        let accent_bg = (
            ((palette.accent_fill >> 16) & 0xff) as u8,
            ((palette.accent_fill >> 8) & 0xff) as u8,
            (palette.accent_fill & 0xff) as u8,
        );
        assert!(contrast(palette.accent_ink, accent_bg) >= 4.5);
    }

    let _guard = crate::platform::test_material_lock();
    crate::platform::set_material_environment_for_test(
        crate::platform::WindowAppearance::Light,
        false,
        false,
        false,
    );
    let light_tint = theme::window_background(false);
    assert!(light_tint.a > 0.0 && light_tint.a < 1.0);
    assert_eq!(theme::window_background(true).a, 1.0);
}
