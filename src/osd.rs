use std::ffi::c_void;
use std::mem::size_of;

use windows::core::{w, Result};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    FrameRect, GetDC, GetDeviceCaps, InvalidateRect, ReleaseDC, SelectObject, SetBkMode,
    SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_NORMAL,
    FW_SEMIBOLD, HBRUSH, HDC, HFONT, LOGPIXELSY, OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW, KillTimer,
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

    fn d2d_color(self) -> D2D1_COLOR_F {
        match self {
            OsdAccent::Info => rgb_f(37, 99, 235),
            OsdAccent::Unmuted => rgb_f(22, 163, 74),
            OsdAccent::Muted => rgb_f(239, 68, 68),
        }
    }
}

fn rgb_f(r: u8, g: u8, b: u8) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

struct OsdData {
    title: String,
    subtitle: String,
    accent: OsdAccent,
    light_theme: bool,
    d2d_target: Option<ID2D1DCRenderTarget>,
    dwrite_factory: Option<IDWriteFactory>,
}

impl OsdData {
    unsafe fn new() -> Self {
        let d2d_target = D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
            .ok()
            .and_then(|factory| {
                let props = D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_IGNORE,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                };
                factory.CreateDCRenderTarget(&props).ok()
            });

        let dwrite_factory =
            DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED).ok();

        Self {
            title: String::new(),
            subtitle: String::new(),
            accent: OsdAccent::Info,
            light_theme: false,
            d2d_target,
            dwrite_factory,
        }
    }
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

            let initial = Box::into_raw(Box::new(OsdData::new()));

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                class_name,
                w!("Mic Switcher OSD"),
                WS_POPUP,
                0,
                0,
                380,
                78,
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
            let width = (380.0 * scale).round() as i32;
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
                let data = &*data_ptr;
                if paint_osd_d2d(hwnd, hdc, data).is_err() {
                    paint_osd_gdi(hwnd, hdc, data);
                }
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

unsafe fn create_text_format(
    dwrite: &IDWriteFactory,
    size: f32,
    semi_bold: bool,
) -> Result<IDWriteTextFormat> {
    let weight = if semi_bold {
        DWRITE_FONT_WEIGHT_SEMI_BOLD
    } else {
        DWRITE_FONT_WEIGHT_NORMAL
    };
    let format = dwrite.CreateTextFormat(
        w!("Segoe UI"),
        None,
        weight,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        size,
        w!(""),
    )?;
    format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
    format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
    let sign = dwrite.CreateEllipsisTrimmingSign(&format)?;
    let trimming = DWRITE_TRIMMING {
        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
        delimiter: 0,
        delimiterCount: 0,
    };
    format.SetTrimming(&trimming, &sign)?;
    Ok(format)
}

unsafe fn paint_osd_d2d(hwnd: HWND, hdc: HDC, data: &OsdData) -> Result<()> {
    let (Some(target), Some(dwrite)) = (&data.d2d_target, &data.dwrite_factory) else {
        return Err(windows::core::Error::empty());
    };

    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);

    target.BindDC(hdc, &rc)?;
    target.BeginDraw();

    let draw_result = (|| -> Result<()> {
        let (bg_color, border_color, title_color, sub_color) = if data.light_theme {
            (
                rgb_f(249, 249, 251),
                rgb_f(212, 216, 220),
                rgb_f(24, 24, 27),
                rgb_f(91, 95, 102),
            )
        } else {
            (
                rgb_f(32, 32, 36),
                rgb_f(54, 56, 61),
                rgb_f(244, 244, 246),
                rgb_f(168, 172, 180),
            )
        };

        target.Clear(Some(&bg_color));

        let scale = dpi_scale(hwnd);
        let w = rc.right as f32;
        let h = rc.bottom as f32;

        let border_brush = target.CreateSolidColorBrush(&border_color, None)?;
        let border_rect = D2D_RECT_F {
            left: 0.5,
            top: 0.5,
            right: (w - 0.5).max(1.0),
            bottom: (h - 0.5).max(1.0),
        };
        target.DrawRectangle(&border_rect, &border_brush, 1.0, None);

        let bar_brush = target.CreateSolidColorBrush(&data.accent.d2d_color(), None)?;
        let bar_rect = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: 5.0 * scale,
            bottom: h,
        };
        target.FillRectangle(&bar_rect, &bar_brush);

        let pad_x = 16.0 * scale;
        let pad_y = 12.0 * scale;
        let mid_y = 40.0 * scale;

        let title_fmt = create_text_format(dwrite, 15.0 * scale, true)?;
        let sub_fmt = create_text_format(dwrite, 12.5 * scale, false)?;

        let title_brush = target.CreateSolidColorBrush(&title_color, None)?;
        let sub_brush = target.CreateSolidColorBrush(&sub_color, None)?;

        let title_u16: Vec<u16> = data.title.encode_utf16().collect();
        if !title_u16.is_empty() {
            let title_rect = D2D_RECT_F {
                left: pad_x,
                top: pad_y,
                right: (w - pad_x).max(pad_x + 1.0),
                bottom: mid_y,
            };
            target.DrawText(
                &title_u16,
                &title_fmt,
                &title_rect,
                &title_brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }

        let sub_u16: Vec<u16> = data.subtitle.encode_utf16().collect();
        if !sub_u16.is_empty() {
            let sub_rect = D2D_RECT_F {
                left: pad_x,
                top: mid_y,
                right: (w - pad_x).max(pad_x + 1.0),
                bottom: (h - pad_y).max(mid_y + 1.0),
            };
            target.DrawText(
                &sub_u16,
                &sub_fmt,
                &sub_rect,
                &sub_brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }

        Ok(())
    })();

    let end_result = target.EndDraw(None, None);
    draw_result.and(end_result)
}

unsafe fn paint_osd_gdi(hwnd: HWND, hdc: HDC, data: &OsdData) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);

    let (bg_color, border_color, title_color, sub_color) = if data.light_theme {
        (
            COLORREF(0x00FB_F9F9),
            COLORREF(0x00DC_D8D4),
            COLORREF(0x001B_1818),
            COLORREF(0x0066_5F5B),
        )
    } else {
        (
            COLORREF(0x0024_2020),
            COLORREF(0x003D_3836),
            COLORREF(0x00F6_F4F4),
            COLORREF(0x00B4_ACA8),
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
