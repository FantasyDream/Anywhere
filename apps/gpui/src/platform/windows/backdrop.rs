use std::{
    cell::{Cell, RefCell},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
        DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_ROUND,
    },
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    UI::{
        Controls::MARGINS,
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
        Shell::{DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetClientRect, GetCursorPos, GetWindowLongW, GetWindowRect, IsWindow, IsZoomed,
            SendMessageW, SetWindowLongW, SetWindowPos, GWL_STYLE, HTBOTTOM, HTBOTTOMLEFT,
            HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, MINMAXINFO,
            SPI_SETNONCLIENTMETRICS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SWP_NOZORDER, USER_DEFAULT_SCREEN_DPI, WM_CAPTURECHANGED, WM_GETMINMAXINFO,
            WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDOWN,
            WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_THEMECHANGED, WS_CAPTION, WS_MAXIMIZEBOX,
            WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
        },
    },
};

const BACKDROP_SUBCLASS_ID: usize = 1;
const RESIZE_EDGE_DIP: f32 = 6.0;

#[derive(Clone, Copy)]
struct ResizeDrag {
    edge: u32,
    start_cursor: POINT,
    start_rect: RECT,
    min_width: i32,
    min_height: i32,
}

struct BackdropHost {
    resizable: bool,
    frame_extended: bool,
    material_active: Cell<bool>,
    resize_drag: RefCell<Option<ResizeDrag>>,
}

fn desired_backdrop(system_background_available: bool) -> i32 {
    if system_background_available {
        DWMSBT_TRANSIENTWINDOW
    } else {
        DWMSBT_NONE
    }
}

fn apply_material(hwnd: HWND, frame_extended: bool) -> bool {
    let use_material = frame_extended
        && !crate::platform::uses_opaque_fallback()
        && crate::platform::native_surfaces().is_some();
    let backdrop = desired_backdrop(use_material);
    let accepted = set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, backdrop);
    use_material && accepted
}

pub(super) struct InstalledBackdrop {
    pub(super) client_width: i32,
    pub(super) client_height: i32,
}

pub(super) fn install(hwnd: HWND) -> Option<InstalledBackdrop> {
    let mut client = RECT::default();
    let has_client = unsafe { GetClientRect(hwnd, &mut client) } != 0;
    let client_width = if has_client {
        client.right - client.left
    } else {
        0
    };
    let client_height = if has_client {
        client.bottom - client.top
    } else {
        0
    };

    let resizable = strip_window_frame(hwnd);
    let full_sheet = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    let frame_extended = unsafe { DwmExtendFrameIntoClientArea(hwnd, &full_sheet) } >= 0;
    let _ = set_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);

    let host = Box::new(BackdropHost {
        resizable,
        frame_extended,
        material_active: Cell::new(false),
        resize_drag: RefCell::new(None),
    });
    set_dark_appearance(hwnd);
    host.material_active
        .set(apply_material(hwnd, frame_extended));
    let raw = Box::into_raw(host);
    // SAFETY: the subclass owns this Box until WM_NCDESTROY, or we reclaim it
    // below if Windows rejects the registration.
    if unsafe {
        SetWindowSubclass(
            hwnd,
            Some(backdrop_subclass_proc),
            BACKDROP_SUBCLASS_ID,
            raw as usize,
        )
    } != 0
    {
        return Some(InstalledBackdrop {
            client_width,
            client_height,
        });
    }
    unsafe { drop(Box::from_raw(raw)) };
    let _ = set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);

    None
}

pub(super) fn finalize_install(hwnd: HWND, installed: InstalledBackdrop) {
    if unsafe { IsWindow(hwnd) } == 0 {
        return;
    }
    if installed.client_width > 0 && installed.client_height > 0 {
        unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                installed.client_width,
                installed.client_height,
                SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER,
            );
        }
    } else {
        unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
    }
    // Synchronously refresh gpui-fast-windows's cached WindowBorderOffset to (0, 0)
    // before any subsequent window.resize() runs.
    unsafe {
        let _ = SendMessageW(hwnd, WM_SETTINGCHANGE, SPI_SETNONCLIENTMETRICS as usize, 0);
    }
    refresh_material(hwnd);
}

unsafe extern "system" fn backdrop_subclass_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass_id: usize,
    ref_data: usize,
) -> LRESULT {
    if message == WM_NCDESTROY {
        unsafe { RemoveWindowSubclass(hwnd, Some(backdrop_subclass_proc), subclass_id) };
        if ref_data != 0 {
            unsafe {
                drop(Box::from_raw(ref_data as *mut BackdropHost));
            }
        }
        return unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    }
    if ref_data != 0 {
        let host = unsafe { &*(ref_data as *const BackdropHost) };
        match message {
            WM_GETMINMAXINFO => {
                let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
                clamp_maximize_to_work_area(hwnd, lparam);
                return result;
            }
            WM_NCHITTEST if host.resizable && unsafe { IsZoomed(hwnd) } == 0 => {
                if let Some(edge) = hit_test_resize_edge(hwnd, lparam) {
                    return edge as LRESULT;
                }
            }
            WM_NCLBUTTONDOWN if host.resizable && is_resize_edge(wparam as u32) => {
                begin_resize_drag(hwnd, host, wparam as u32);
                return 0;
            }
            WM_MOUSEMOVE if host.resize_drag.borrow().is_some() => {
                update_resize_drag(hwnd, host);
                return 0;
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED if host.resize_drag.borrow().is_some() => {
                host.resize_drag.borrow_mut().take();
                if message == WM_LBUTTONUP {
                    unsafe { ReleaseCapture() };
                }
                return 0;
            }
            _ => {}
        }
    }
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if matches!(message, WM_THEMECHANGED | WM_SYSCOLORCHANGE)
        || (message == WM_SETTINGCHANGE && wparam != SPI_SETNONCLIENTMETRICS as usize)
    {
        super::notify_accessibility_display_changed();
    }
    result
}

fn strip_window_frame(hwnd: HWND) -> bool {
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
    let resizable = (style & WS_THICKFRAME as i32) != 0;
    let borderless = style
        & !((WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX) as i32);
    if style != borderless {
        unsafe {
            // Apply style bits now; finalize_install issues SWP_FRAMECHANGED on the next tick
            // so WM_MOVE/WM_SIZE never re-enter GPUI while open_window holds an App borrow.
            SetWindowLongW(hwnd, GWL_STYLE, borderless);
        }
    }
    resizable
}

fn clamp_maximize_to_work_area(hwnd: HWND, lparam: LPARAM) {
    if lparam == 0 {
        return;
    }
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return;
    }
    let minmax = unsafe { &mut *(lparam as *mut MINMAXINFO) };
    minmax.ptMaxPosition.x = info.rcWork.left - info.rcMonitor.left;
    minmax.ptMaxPosition.y = info.rcWork.top - info.rcMonitor.top;
    minmax.ptMaxSize.x = info.rcWork.right - info.rcWork.left;
    minmax.ptMaxSize.y = info.rcWork.bottom - info.rcWork.top;
}

fn is_resize_edge(hit: u32) -> bool {
    matches!(
        hit,
        HTLEFT | HTRIGHT | HTTOP | HTTOPLEFT | HTTOPRIGHT | HTBOTTOM | HTBOTTOMLEFT | HTBOTTOMRIGHT
    )
}

fn hit_test_resize_edge(hwnd: HWND, lparam: LPARAM) -> Option<u32> {
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
        return None;
    }
    let x = (lparam & 0xffff) as i16 as i32;
    let y = ((lparam >> 16) & 0xffff) as i16 as i32;
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let scale = if dpi > 0 {
        dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32
    } else {
        1.0
    };
    let margin = (RESIZE_EDGE_DIP * scale).round().max(4.0) as i32;
    let left = x >= rect.left && x < rect.left + margin;
    let right = x <= rect.right && x > rect.right - margin;
    let top = y >= rect.top && y < rect.top + margin;
    let bottom = y <= rect.bottom && y > rect.bottom - margin;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(HTTOPLEFT),
        (_, true, true, _) => Some(HTTOPRIGHT),
        (true, _, _, true) => Some(HTBOTTOMLEFT),
        (_, true, _, true) => Some(HTBOTTOMRIGHT),
        (true, _, _, _) => Some(HTLEFT),
        (_, true, _, _) => Some(HTRIGHT),
        (_, _, true, _) => Some(HTTOP),
        (_, _, _, true) => Some(HTBOTTOM),
        _ => None,
    }
}

fn begin_resize_drag(hwnd: HWND, host: &BackdropHost, edge: u32) {
    let mut start_cursor = POINT::default();
    let mut start_rect = RECT::default();
    if unsafe { GetCursorPos(&mut start_cursor) == 0 || GetWindowRect(hwnd, &mut start_rect) == 0 }
    {
        return;
    }
    let mut minmax = MINMAXINFO::default();
    unsafe {
        DefSubclassProc(
            hwnd,
            WM_GETMINMAXINFO,
            0,
            std::ptr::from_mut(&mut minmax) as LPARAM,
        );
    }
    let min_width = minmax.ptMinTrackSize.x.max(240);
    let min_height = minmax.ptMinTrackSize.y.max(120);
    *host.resize_drag.borrow_mut() = Some(ResizeDrag {
        edge,
        start_cursor,
        start_rect,
        min_width,
        min_height,
    });
    unsafe { SetCapture(hwnd) };
}

fn update_resize_drag(hwnd: HWND, host: &BackdropHost) {
    let Some(drag) = *host.resize_drag.borrow() else {
        return;
    };
    let mut cursor = POINT::default();
    if unsafe { GetCursorPos(&mut cursor) } == 0 {
        return;
    }
    let dx = cursor.x - drag.start_cursor.x;
    let dy = cursor.y - drag.start_cursor.y;
    let mut rect = drag.start_rect;
    match drag.edge {
        HTLEFT | HTTOPLEFT | HTBOTTOMLEFT => {
            rect.left = (drag.start_rect.left + dx).min(drag.start_rect.right - drag.min_width);
        }
        HTRIGHT | HTTOPRIGHT | HTBOTTOMRIGHT => {
            rect.right = (drag.start_rect.right + dx).max(drag.start_rect.left + drag.min_width);
        }
        _ => {}
    }
    match drag.edge {
        HTTOP | HTTOPLEFT | HTTOPRIGHT => {
            rect.top = (drag.start_rect.top + dy).min(drag.start_rect.bottom - drag.min_height);
        }
        HTBOTTOM | HTBOTTOMLEFT | HTBOTTOMRIGHT => {
            rect.bottom = (drag.start_rect.bottom + dy).max(drag.start_rect.top + drag.min_height);
        }
        _ => {}
    }
    unsafe {
        SetWindowPos(
            hwnd,
            null_mut(),
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

fn with_backdrop_host<R>(hwnd: HWND, f: impl FnOnce(&BackdropHost) -> R) -> Option<R> {
    let mut ref_data = 0usize;
    // SAFETY: this function and the subclass both run on the window thread.
    // The subclass owns ref_data for as long as it is registered.
    let installed = unsafe {
        GetWindowSubclass(
            hwnd,
            Some(backdrop_subclass_proc),
            BACKDROP_SUBCLASS_ID,
            &mut ref_data,
        )
    };
    if installed == 0 || ref_data == 0 {
        return None;
    }
    Some(f(unsafe { &*(ref_data as *const BackdropHost) }))
}

pub(super) fn has_material(hwnd: HWND) -> bool {
    with_backdrop_host(hwnd, |host| host.material_active.get()).unwrap_or(false)
}

fn set_dark_appearance(hwnd: HWND) {
    let dark = i32::from(
        crate::platform::current_window_appearance() == crate::platform::WindowAppearance::Dark,
    );
    let _ = set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, dark);
}

fn refresh_material(hwnd: HWND) {
    set_dark_appearance(hwnd);
    if let Some(frame_extended) = with_backdrop_host(hwnd, |host| host.frame_extended) {
        let active = apply_material(hwnd, frame_extended);
        with_backdrop_host(hwnd, |host| host.material_active.set(active));
    }
}

pub(super) fn update_appearance(hwnd: HWND) {
    refresh_material(hwnd);
}
fn set_attribute(hwnd: HWND, attribute: i32, value: i32) -> bool {
    (unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute as u32,
            std::ptr::from_ref(&value).cast(),
            size_of::<i32>() as u32,
        )
    }) >= 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_backdrop_uses_acrylic_when_available() {
        assert_eq!(desired_backdrop(true), DWMSBT_TRANSIENTWINDOW);
        assert_eq!(desired_backdrop(false), DWMSBT_NONE);
    }
}
