pub(crate) mod component_theme;
pub mod design_tokens;
pub mod layout;
pub mod styles;
pub mod theme;

use design_tokens::metrics;

pub const LAUNCHER_WIDTH: f32 = 696.0;
pub const SETTINGS_WIDTH: f32 = 922.0;
pub const SETTINGS_HEIGHT: f32 = 646.0;
#[cfg(test)]
pub const LAUNCHER_ROW_HEIGHT: f32 = metrics::ROW_HEIGHT;
pub const LAUNCHER_CORNER_RADIUS: f32 = metrics::RADIUS;
pub const TASKS_WINDOW_WIDTH: f32 = 1000.0;
pub const TASKS_WINDOW_HEIGHT: f32 = 690.0;
pub const TOOL_WINDOW_MIN_HEIGHT: f32 = 360.0;

/// Convert generated ARGB design tokens to GPUI's packed RGBA format.
pub fn argb(value: u32) -> u32 {
    ((value & 0x00ff_ffff) << 8) | (value >> 24)
}
