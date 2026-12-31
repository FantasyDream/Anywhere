//! Pure cross-platform window sizing rules shared by launcher startup,
//! page transitions, standalone tool windows, and tests.
use super::design_tokens::metrics;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SurfaceKind {
    Home,
    CurrentApp,
    FileSearch,
    ApplicationHistory,
    BrowserWorkbench,
    Clipboard,
    ClipboardShelf,
    JsonWorkspace,
    TextPad,
    TextTransform,
    Snippets,
    Tasks,
    Packages,
    Settings,
    UnsupportedTool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayoutState {
    pub loading: bool,
    pub result_count: usize,
    pub overlay_open: bool,
    pub notice_height: f32,
    pub row_height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutSpec {
    pub width: f32,
    pub height: f32,
    pub min_width: f32,
    pub min_height: f32,
    pub narrow: bool,
}

pub fn surface_dimensions(surface: SurfaceKind) -> (f32, f32) {
    match surface {
        SurfaceKind::Home => (696.0, 560.0),
        SurfaceKind::CurrentApp => (696.0, 588.0),
        SurfaceKind::FileSearch => (874.0, 634.0),
        SurfaceKind::ApplicationHistory => (820.0, 574.0),
        SurfaceKind::BrowserWorkbench => (870.0, 616.0),
        SurfaceKind::Clipboard => (916.0, 634.0),
        SurfaceKind::ClipboardShelf => (458.0, 540.0),
        SurfaceKind::JsonWorkspace
        | SurfaceKind::TextPad
        | SurfaceKind::TextTransform
        | SurfaceKind::Tasks => (1000.0, 690.0),
        SurfaceKind::Snippets => (808.0, 574.0),
        SurfaceKind::Packages | SurfaceKind::Settings => (922.0, 646.0),
        SurfaceKind::UnsupportedTool => (696.0, 484.0),
    }
}

pub fn layout_for(
    surface: SurfaceKind,
    state: LayoutState,
    scale: f32,
    visible_bounds: Option<(f32, f32)>,
) -> LayoutSpec {
    let scale = scale.max(1.0);
    let (base_width, base_height) = surface_dimensions(surface);
    let header = metrics::PAGE_HEADER_HEIGHT + (scale - 1.) * metrics::PAGE_HEADING_LINE_HEIGHT;
    let footer = if surface == SurfaceKind::Packages {
        metrics::FOOTER_HEIGHT
    } else {
        0.
    };
    let chrome = header + metrics::DIVIDER_WIDTH + footer + state.notice_height;
    let body = if state.loading || state.result_count == 0 {
        metrics::EMPTY_STATE_MIN_HEIGHT
    } else {
        state.result_count as f32 * state.row_height + 2. * metrics::LIST_PADDING_Y
    };
    let natural_height = match surface {
        SurfaceKind::ApplicationHistory
        | SurfaceKind::BrowserWorkbench
        | SurfaceKind::Snippets
        | SurfaceKind::Clipboard
        | SurfaceKind::ClipboardShelf => {
            let toolbar = if surface == SurfaceKind::BrowserWorkbench {
                metrics::CONTROL_HEIGHT + 2. * metrics::SPACE_SM
            } else {
                0.
            };
            let minimum = if state.overlay_open {
                metrics::POPOVER_MAX_HEIGHT * scale + header + metrics::SPACE_LG
            } else if surface == SurfaceKind::ClipboardShelf {
                360.
            } else {
                0.
            };
            (chrome + toolbar + body).max(minimum).min(base_height)
        }
        SurfaceKind::Packages if state.overlay_open => {
            // Permissions scroll independently of the fixed approval controls.
            // Reserve both lines of the approval notice so the
            // boundary notices are fully visible above the confirmation bar.
            let review_body = 5. * state.row_height
                + 2. * metrics::CAPTION_SIZE * metrics::CAPTION_LINE_HEIGHT * scale
                + metrics::SPACE_SM;
            (chrome + metrics::TITLE_BAR_INSET + review_body).min(base_height)
        }
        SurfaceKind::Packages => {
            // Keep the footer in place when an empty list resolves to one or two packages.
            (chrome + metrics::TITLE_BAR_INSET + body.max(metrics::EMPTY_STATE_MIN_HEIGHT))
                .min(base_height)
        }
        SurfaceKind::Tasks if state.result_count == 0 && !state.loading => 420.0,
        _ => base_height,
    };

    let (min_width, min_height) = match surface {
        SurfaceKind::ClipboardShelf => (360.0, 360.0),
        SurfaceKind::Tasks
        | SurfaceKind::JsonWorkspace
        | SurfaceKind::TextPad
        | SurfaceKind::TextTransform => (metrics::LAUNCHER_REFLOW_WIDTH, 420.0),
        _ => (
            metrics::LAUNCHER_REFLOW_WIDTH.min(base_width),
            310.0_f32.min(natural_height),
        ),
    };

    let (width, height) = match visible_bounds {
        Some((avail_w, avail_h)) => crate::platform::constrained_window_extent(
            avail_w,
            avail_h,
            base_width,
            natural_height,
            metrics::SPACE_LG,
        ),
        None => (base_width, natural_height),
    };

    LayoutSpec {
        width,
        height,
        min_width: min_width.min(width),
        min_height: min_height.min(height),
        narrow: width < metrics::PLUGIN_WORKSPACE_NARROW_WIDTH,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_lists_use_one_row_per_result_and_keep_room_for_overlays() {
        for surface in [
            SurfaceKind::ApplicationHistory,
            SurfaceKind::BrowserWorkbench,
            SurfaceKind::Snippets,
            SurfaceKind::Clipboard,
        ] {
            let height = |count, overlay_open| {
                layout_for(
                    surface,
                    LayoutState {
                        result_count: count,
                        row_height: metrics::ROW_HEIGHT_COMFORTABLE,
                        overlay_open,
                        ..Default::default()
                    },
                    1.,
                    None,
                )
                .height
            };
            assert_eq!(
                height(2, false) - height(1, false),
                metrics::ROW_HEIGHT_COMFORTABLE
            );
            assert!(height(1, true) > height(1, false));
            assert_eq!(height(100, false), surface_dimensions(surface).1);
        }
    }

    #[test]
    fn file_search_keeps_stable_height_across_query_states() {
        let expected = surface_dimensions(SurfaceKind::FileSearch).1;
        for state in [
            LayoutState::default(),
            LayoutState {
                loading: true,
                ..Default::default()
            },
            LayoutState {
                result_count: 1,
                row_height: metrics::ROW_HEIGHT_COMFORTABLE,
                ..Default::default()
            },
            LayoutState {
                result_count: 2,
                row_height: metrics::ROW_HEIGHT_COMFORTABLE,
                overlay_open: true,
                ..Default::default()
            },
            LayoutState {
                result_count: 100,
                row_height: metrics::ROW_HEIGHT_COMFORTABLE,
                ..Default::default()
            },
        ] {
            assert_eq!(
                layout_for(SurfaceKind::FileSearch, state, 1.0, None).height,
                expected
            );
        }
    }

    #[test]
    fn short_package_lists_keep_the_initial_footer_position() {
        let height = |count| {
            layout_for(
                SurfaceKind::Packages,
                LayoutState {
                    result_count: count,
                    row_height: metrics::ROW_HEIGHT_COMFORTABLE,
                    ..Default::default()
                },
                1.,
                None,
            )
            .height
        };
        assert_eq!(height(1), height(0));
        assert_eq!(height(2), height(0));
        assert!(height(3) > height(2));
        assert_eq!(height(100), surface_dimensions(SurfaceKind::Packages).1);
    }

    #[test]
    fn workspace_fits_small_displays() {
        let constrained = layout_for(
            SurfaceKind::JsonWorkspace,
            LayoutState::default(),
            1.0,
            Some((640.0, 480.0)),
        );
        assert!(constrained.width <= 640.0);
        assert!(constrained.height <= 480.0);
        assert!(constrained.narrow);
    }
}
