use std::mem::size_of;

use windows::core::Result;
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};
use windows::core::w;

pub fn is_light_taskbar() -> bool {
    let mut value: u32 = 0;
    let mut size: u32 = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    status.is_ok() && value != 0
}

pub fn create_mic_icon(light_taskbar: bool, muted: bool) -> Result<HICON> {
    const SIZE: i32 = 32;
    let mut pixels = vec![0u32; (SIZE * SIZE) as usize];

    let fg = if light_taskbar {
        (24u8, 24u8, 27u8) // dark zinc on light taskbar
    } else {
        (244u8, 244u8, 245u8) // crisp near-white on dark taskbar
    };

    // Draw microphone capsule: centered at x = 15.5, y = 4..=17, half-width = 4.5
    let cx = 15.5f32;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32;
            let fy = y as f32;

            let mut alpha = 0.0f32;

            // Capsule (rounded rectangle x: 11..20, y: 4..18)
            let cap_d = sd_capsule(fx, fy, cx, 8.2, cx, 13.8, 4.1);
            alpha = alpha.max(cov(cap_d));

            // U-shaped cradle arc centered at (15.5, 13.5), radius 7.0, thickness ~2.1
            if fy >= 12.0 {
                let dx = fx - cx;
                let dy = fy - 13.5;
                let r = (dx * dx + dy * dy).sqrt();
                let ring_d = (r - 7.0).abs() - 1.1;
                // Clip top tips smoothly at y >= 12.5
                let tip_d = 12.5 - fy;
                alpha = alpha.max(cov(ring_d.max(tip_d)));
            }

            // Vertical stem (x = 15.5, y = 20.5..26.5)
            let stem_d = sd_segment(fx, fy, cx, 20.5, cx, 26.5) - 1.15;
            alpha = alpha.max(cov(stem_d));

            // Base horizontal bar (x = 10.0..21.0, y = 26.8)
            let base_d = sd_segment(fx, fy, 10.2, 26.8, 20.8, 26.8) - 1.25;
            alpha = alpha.max(cov(base_d));

            if muted {
                // Diagonal mute slash from (5.5, 5.5) to (26.5, 26.5)
                let slash_d = sd_segment(fx, fy, 5.5, 5.5, 26.5, 26.5);
                let cut_cov = cov(slash_d - 2.6);
                let red_cov = cov(slash_d - 1.45);

                // Carve clean gap around the red slash for contrast
                let bg_alpha = alpha * (1.0 - cut_cov);
                let out_a = (red_cov + bg_alpha * (1.0 - red_cov)).clamp(0.0, 1.0);

                if out_a > 0.001 {
                    let r = 239.0 * red_cov + (fg.0 as f32) * bg_alpha * (1.0 - red_cov);
                    let g = 68.0 * red_cov + (fg.1 as f32) * bg_alpha * (1.0 - red_cov);
                    let b = 68.0 * red_cov + (fg.2 as f32) * bg_alpha * (1.0 - red_cov);
                    pixels[(y * SIZE + x) as usize] = pack_premultiplied_bgra(
                        (out_a * 255.0).round() as u8,
                        (r / out_a).clamp(0.0, 255.0).round() as u8,
                        (g / out_a).clamp(0.0, 255.0).round() as u8,
                        (b / out_a).clamp(0.0, 255.0).round() as u8,
                    );
                }
            } else if alpha > 0.001 {
                let a = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
                pixels[(y * SIZE + x) as usize] = pack_premultiplied_bgra(a, fg.0, fg.1, fg.2);
            }
        }
    }

    unsafe {
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE,
            biHeight: -SIZE, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };

        let screen_dc = GetDC(None);
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm_color = CreateDIBSection(
            screen_dc,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits,
            None,
            0,
        )?;
        let _ = ReleaseDC(None, screen_dc);

        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(
                pixels.as_ptr(),
                bits.cast::<u32>(),
                pixels.len(),
            );
        }

        let mask_bytes = vec![0u8; ((SIZE * SIZE) / 8) as usize];
        let hbm_mask = CreateBitmap(SIZE, SIZE, 1, 1, Some(mask_bytes.as_ptr().cast()));

        let icon_info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };

        let icon = CreateIconIndirect(&icon_info);

        let _ = DeleteObject(hbm_color);
        let _ = DeleteObject(hbm_mask);

        icon
    }
}

fn cov(signed_dist: f32) -> f32 {
    (0.5 - signed_dist).clamp(0.0, 1.0)
}

fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom > 0.0 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

fn sd_capsule(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, radius: f32) -> f32 {
    sd_segment(px, py, ax, ay, bx, by) - radius
}

fn pack_premultiplied_bgra(a: u8, r: u8, g: u8, b: u8) -> u32 {
    let af = a as f32 / 255.0;
    let pr = ((r as f32) * af).round() as u32;
    let pg = ((g as f32) * af).round() as u32;
    let pb = ((b as f32) * af).round() as u32;
    ((a as u32) << 24) | (pr << 16) | (pg << 8) | pb
}
