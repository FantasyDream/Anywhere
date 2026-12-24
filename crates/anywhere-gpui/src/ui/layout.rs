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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LayoutState {
    pub compact: bool,
    pub query_empty: bool,
    pub has_filter: bool,
    pub loading: bool,
    pub result_count: usize,
    pub overlay_open: bool,
    pub notice_height: u32,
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
        SurfaceKind::Home => (696.0, 408.0),
        SurfaceKind::CurrentApp => (696.0, 484.0),
        SurfaceKind::FileSearch => (874.0, 606.0),
        SurfaceKind::ApplicationHistory => (820.0, 570.0),
        SurfaceKind::BrowserWorkbench => (870.0, 598.0),
        SurfaceKind::Clipboard => (916.0, 624.0),
        SurfaceKind::ClipboardShelf => (458.0, 540.0),
        SurfaceKind::JsonWorkspace
        | SurfaceKind::TextPad
        | SurfaceKind::TextTransform
        | SurfaceKind::Tasks => (1000.0, 690.0),
        SurfaceKind::Snippets => (808.0, 558.0),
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
    let natural_height = match surface {
        SurfaceKind::Home => {
            if state.overlay_open {
                base_height
            } else if state.query_empty && state.compact && !state.has_filter {
                66.0 * scale
            } else if !state.query_empty && !state.loading {
                let rows_height = if state.result_count == 0 {
                    310.0
                } else {
                    let step = metrics::SEARCH_ROW_STEP * scale;
                    (155.0 + (state.result_count.max(2) as f32) * step).min(base_height)
                };
                (rows_height + state.notice_height as f32).min(base_height)
            } else {
                base_height
            }
        }
        SurfaceKind::CurrentApp => {
            if (!state.query_empty || state.has_filter) && !state.loading {
                if state.result_count == 0 {
                    342.0
                } else {
                    let step = metrics::CURRENT_APP_ROW_STEP * scale;
                    (158.0 + (state.result_count.max(2) as f32) * step).min(base_height)
                }
            } else {
                base_height
            }
        }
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
    fn layout_for_matches_all_v3_surface_dimensions() {
        let home_full = layout_for(
            SurfaceKind::Home,
            LayoutState {
                query_empty: true,
                ..Default::default()
            },
            1.0,
            None,
        );
        assert_eq!((home_full.width, home_full.height), (696.0, 408.0));

        let home_compact = layout_for(
            SurfaceKind::Home,
            LayoutState {
                compact: true,
                query_empty: true,
                ..Default::default()
            },
            1.0,
            None,
        );
        assert_eq!((home_compact.width, home_compact.height), (696.0, 66.0));

        let home_two = layout_for(
            SurfaceKind::Home,
            LayoutState {
                query_empty: false,
                result_count: 2,
                ..Default::default()
            },
            1.0,
            None,
        );
        assert_eq!(home_two.height, 241.0);

        let home_empty = layout_for(
            SurfaceKind::Home,
            LayoutState {
                query_empty: false,
                result_count: 0,
                ..Default::default()
            },
            1.0,
            None,
        );
        assert_eq!(home_empty.height, 310.0);

        let current_empty = layout_for(
            SurfaceKind::CurrentApp,
            LayoutState {
                query_empty: false,
                result_count: 0,
                ..Default::default()
            },
            1.0,
            None,
        );
        assert_eq!((current_empty.width, current_empty.height), (696.0, 342.0));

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
