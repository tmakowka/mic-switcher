use std::ffi::c_void;
use std::mem::size_of;

use windows::core::{w, Result};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    FrameRect, GetDC, GetDeviceCaps, InvalidateRect, ReleaseDC, SelectObject, SetBkMode,
    SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_NORMAL,
    FW_SEMIBOLD, HBRUSH, HFONT, LOGPIXELSY, OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, KillTimer,
    RegisterClassW, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, SystemParametersInfoW, CREATESTRUCTW, GWLP_USERDATA, HWND_TOPMOST, LWA_ALPHA,
    SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    WM_DESTROY, WM_NCCREATE, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const OSD_TIMER_ID: usize = 1;
const OSD_DURATION_MS: u32 = 2200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdAccent {
    Info,
    Unmuted,
    Muted,
}

impl OsdAccent {
    fn colorref(self) -> COLORREF {
        match self {
            OsdAccent::Info => COLORREF(0x00EB_6325),    // RGB(37, 99, 235)
            OsdAccent::Unmuted => COLORREF(0x004A_A316), // RGB(22, 163, 74)
            OsdAccent::Muted => COLORREF(0x0044_44EF),   // RGB(239, 68, 68)
        }
    }
}

struct OsdData {
    title: String,
    subtitle: String,
    accent: OsdAccent,
    light_theme: bool,
}

pub struct OsdOverlay {
    hwnd: HWND,
}

impl OsdOverlay {
    pub fn new() -> Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;
            let class_name = w!("MicSwitcherOsdWindowClass");

            let wc = WNDCLASSW {
                lpfnWndProc: Some(osd_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let initial = Box::into_raw(Box::new(OsdData {
                title: String::new(),
                subtitle: String::new(),
                accent: OsdAccent::Info,
                light_theme: false,
            }));

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                class_name,
                w!("Mic Switcher OSD"),
                WS_POPUP,
                0,
                0,
                340,
                76,
                None,
                None,
                hinstance,
                Some(initial.cast()),
            )?;

            let corner_pref = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&corner_pref as *const _) as *const c_void,
                size_of::<windows::Win32::Graphics::Dwm::DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            );
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 242, LWA_ALPHA);

            Ok(Self { hwnd })
        }
    }

    pub fn show(&self, title: &str, subtitle: &str, accent: OsdAccent, light_theme: bool) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut OsdData;
            if ptr.is_null() {
                return;
            }
            {
                let data = &mut *ptr;
                data.title = title.to_string();
                data.subtitle = subtitle.to_string();
                data.accent = accent;
                data.light_theme = light_theme;
            }

            let scale = dpi_scale(self.hwnd);
            let width = (360.0 * scale).round() as i32;
            let height = (78.0 * scale).round() as i32;
            let margin = (16.0 * scale).round() as i32;

            let mut work_area = RECT::default();
            let got_area = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some((&mut work_area as *mut RECT).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .is_ok();

            let (x, y) = if got_area {
                (
                    work_area.right - width - margin,
                    work_area.bottom - height - margin,
                )
            } else {
                (100, 100)
            };

            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = InvalidateRect(self.hwnd, None, true);
            let _ = SetTimer(self.hwnd, OSD_TIMER_ID, OSD_DURATION_MS, None);
        }
    }
}

impl Drop for OsdOverlay {
    fn drop(&mut self) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe fn dpi_scale(hwnd: HWND) -> f32 {
    let hdc = GetDC(hwnd);
    let dpi = GetDeviceCaps(hdc, LOGPIXELSY);
    let _ = ReleaseDC(hwnd, hdc);
    if dpi > 0 {
        dpi as f32 / 96.0
    } else {
        1.0
    }
}

unsafe extern "system" fn osd_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        if !cs.lpCreateParams.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let data_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OsdData;

    match msg {
        WM_TIMER => {
            if wparam.0 == OSD_TIMER_ID {
                let _ = KillTimer(hwnd, OSD_TIMER_ID);
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            return LRESULT(0);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !data_ptr.is_null() {
                paint_osd(hwnd, hdc, &*data_ptr);
            }
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, OSD_TIMER_ID);
            if !data_ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(data_ptr));
            }
            return LRESULT(0);
        }
        _ => {}
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn paint_osd(hwnd: HWND, hdc: windows::Win32::Graphics::Gdi::HDC, data: &OsdData) {
    let mut rc = RECT::default();
    let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);

    let (bg_color, border_color, title_color, sub_color) = if data.light_theme {
        (
            COLORREF(0x00FB_F9F9), // #F9F9FB
            COLORREF(0x00DC_D8D4), // subtle light border
            COLORREF(0x001B_1818), // near black
            COLORREF(0x0066_5F5B), // muted slate
        )
    } else {
        (
            COLORREF(0x0024_2020), // #202024
            COLORREF(0x003D_3836), // subtle dark border
            COLORREF(0x00F6_F4F4), // near white
            COLORREF(0x00B4_ACA8), // soft gray
        )
    };

    let bg_brush: HBRUSH = CreateSolidBrush(bg_color);
    let _ = FillRect(hdc, &rc, bg_brush);
    let _ = DeleteObject(bg_brush);

    let border_brush: HBRUSH = CreateSolidBrush(border_color);
    let _ = FrameRect(hdc, &rc, border_brush);
    let _ = DeleteObject(border_brush);

    let scale = dpi_scale(hwnd);
    let bar_w = (5.0 * scale).round() as i32;
    let bar_rc = RECT {
        left: 0,
        top: 0,
        right: bar_w,
        bottom: rc.bottom,
    };
    let bar_brush: HBRUSH = CreateSolidBrush(data.accent.colorref());
    let _ = FillRect(hdc, &bar_rc, bar_brush);
    let _ = DeleteObject(bar_brush);

    let _ = SetBkMode(hdc, TRANSPARENT);

    let title_h = -(16.0 * scale).round() as i32;
    let sub_h = -(13.0 * scale).round() as i32;
    let pad_x = (16.0 * scale).round() as i32;
    let pad_y = (13.0 * scale).round() as i32;
    let mid_y = (40.0 * scale).round() as i32;

    let title_font: HFONT = CreateFontW(
        title_h,
        0,
        0,
        0,
        FW_SEMIBOLD.0 as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        w!("Segoe UI"),
    );

    let sub_font: HFONT = CreateFontW(
        sub_h,
        0,
        0,
        0,
        FW_NORMAL.0 as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        w!("Segoe UI"),
    );

    let prev_font = SelectObject(hdc, title_font);
    let _ = SetTextColor(hdc, title_color);
    let mut title_rc = RECT {
        left: pad_x,
        top: pad_y,
        right: rc.right - pad_x,
        bottom: mid_y,
    };
    let mut title_u16: Vec<u16> = data.title.encode_utf16().collect();
    if !title_u16.is_empty() {
        let _ = DrawTextW(
            hdc,
            &mut title_u16,
            &mut title_rc,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }

    let _ = SelectObject(hdc, sub_font);
    let _ = SetTextColor(hdc, sub_color);
    let mut sub_rc = RECT {
        left: pad_x,
        top: mid_y,
        right: rc.right - pad_x,
        bottom: rc.bottom - pad_y,
    };
    let mut sub_u16: Vec<u16> = data.subtitle.encode_utf16().collect();
    if !sub_u16.is_empty() {
        let _ = DrawTextW(
            hdc,
            &mut sub_u16,
            &mut sub_rc,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }

    let _ = SelectObject(hdc, prev_font);
    let _ = DeleteObject(title_font);
    let _ = DeleteObject(sub_font);
}
