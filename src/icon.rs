//! Shared battery icon rasterizer for the tray and overlay.
pub mod notification;

use crate::{
    battery::{Kind, Power, Reading},
    settings::wide,
};
use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

#[derive(Clone, Copy, Debug)]
pub struct DeviceIcon {
    pub kind: Kind,
    pub fill: Option<u8>,
    pub percent: Option<u8>,
    pub charging: bool,
}

impl DeviceIcon {
    pub fn from_reading(reading: &Reading) -> Self {
        Self {
            kind: reading.kind,
            fill: reading.value.icon_fill(),
            percent: reading.percent(),
            charging: reading.power == Power::Charging && reading.percent().is_some(),
        }
    }

    pub fn unknown(kind: Kind) -> Self {
        Self {
            kind,
            fill: None,
            percent: None,
            charging: false,
        }
    }

    pub fn displayed_percentage(self, show_percentage: bool) -> Option<u8> {
        self.percent.filter(|_| show_percentage)
    }

    pub fn appearance(self, dark: bool, high_contrast: bool) -> Appearance {
        appearance(dark, high_contrast, self.fill, self.charging)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Appearance {
    pub foreground: u32,
    pub fill: u32,
}
const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}
fn appearance(dark: bool, hc: bool, percent: Option<u8>, charging: bool) -> Appearance {
    // SAFETY: GetSysColor reads a system colour value; no pointers or handles are involved.
    let foreground = unsafe {
        if hc {
            GetSysColor(COLOR_WINDOWTEXT)
        } else if percent.is_none() {
            if dark {
                rgb(167, 174, 185)
            } else {
                rgb(92, 99, 112)
            }
        } else if dark {
            rgb(250, 250, 250)
        } else {
            rgb(24, 28, 34)
        }
    };
    let fill = if hc {
        foreground
    } else if charging {
        if dark {
            rgb(108, 203, 95)
        } else {
            rgb(15, 123, 15)
        }
    } else if percent.is_some_and(|value| value <= 20) {
        if dark {
            rgb(255, 153, 164)
        } else {
            rgb(196, 43, 28)
        }
    } else if percent.is_some() {
        if dark {
            rgb(117, 194, 255)
        } else {
            rgb(0, 95, 184)
        }
    } else {
        foreground
    };
    Appearance { foreground, fill }
}
fn channels(c: u32) -> [f32; 3] {
    [
        (c & 255) as f32,
        ((c >> 8) & 255) as f32,
        ((c >> 16) & 255) as f32,
    ]
}
fn rounded(x: f32, y: f32, b: [f32; 4], radius: f32) -> bool {
    let [l, t, r, bottom] = b;
    if x < l || x > r || y < t || y > bottom {
        return false;
    }
    let cx = x.clamp(l + radius, r - radius);
    let cy = y.clamp(t + radius, bottom - radius);
    (x - cx) * (x - cx) + (y - cy) * (y - cy) <= radius * radius
}
const NUMBERED_BODY: [f32; 4] = [5.0, 8.85, 14.5, 15.6];
const NUMBERED_CLEARANCE: [f32; 4] = [4.1, 8.0, 16.0, 16.0];

fn numbered_battery(
    x: f32,
    y: f32,
    fill_edge: f32,
    glyph_alpha: f32,
    ink: [f32; 3],
    fill: [f32; 3],
) -> [f32; 4] {
    let (color, opacity) = if rounded(x, y, NUMBERED_BODY, 1.4) {
        // Keep the tiny numeral in one polarity across both sides of the fill.
        // WinUI retains this alpha contrast when it recolors the bitmap.
        if x < fill_edge {
            (fill, 1.0 - glyph_alpha)
        } else {
            (ink, 0.73 * (1.0 - glyph_alpha))
        }
    } else if rounded(x, y, [14.55, 11.0, 15.9, 13.45], 0.5) {
        (fill, 0.8)
    } else {
        (ink, 0.0)
    };
    [
        color[0] * opacity,
        color[1] * opacity,
        color[2] * opacity,
        255.0 * opacity,
    ]
}

#[derive(Default)]
struct GlyphMask {
    pixels: Vec<u8>,
    width: usize,
    height: usize,
    layout: [f32; 4],
}

impl GlyphMask {
    /// # Safety
    /// dc must be owned by the calling thread with the corresponding 32-bit DIB
    /// selected. bits must be aligned and exclusively accessible for side * side
    /// pixels throughout this call; side must be positive and its square fit i32.
    unsafe fn draw(
        dc: HDC,
        bits: *mut u32,
        side: i32,
        label: &str,
        (face, font_height, weight): (&str, i32, u32),
        [max_width, max_height, center_x, center_y]: [f32; 4],
    ) -> Self {
        // SAFETY: the caller owns a DIB section of side*side 32-bit pixels and dc; font/previous handles are locals.
        let mask = unsafe {
            std::ptr::write_bytes(bits, 0, (side * side) as usize);
            let font = CreateFontW(
                -font_height,
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                ANTIALIASED_QUALITY as u32,
                DEFAULT_PITCH as u32,
                wide(face).as_ptr(),
            );
            let previous = SelectObject(dc, font);
            let glyph = wide(label);
            let mut bounds = RECT {
                left: 0,
                top: 0,
                right: side,
                bottom: side,
            };
            DrawTextW(
                dc,
                glyph.as_ptr(),
                -1,
                &mut bounds,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            GdiFlush();
            SelectObject(dc, previous);
            DeleteObject(font);

            std::slice::from_raw_parts(bits, (side * side) as usize)
        };
        let side = side as usize;
        let mut left = side;
        let mut top = side;
        let mut right = 0;
        let mut bottom = 0;
        for (y, row) in mask.chunks_exact(side).enumerate() {
            for (x, pixel) in row.iter().enumerate() {
                if *pixel as u8 != 0 {
                    left = left.min(x);
                    top = top.min(y);
                    right = right.max(x + 1);
                    bottom = bottom.max(y + 1);
                }
            }
        }
        if right <= left || bottom <= top {
            return Self::default();
        }
        let width = right - left;
        let height = bottom - top;
        let mut pixels = Vec::with_capacity(width * height);
        for y in top..bottom {
            pixels.extend(
                mask[y * side + left..y * side + right]
                    .iter()
                    .map(|p| *p as u8),
            );
        }
        let scale = (max_height / height as f32).min(max_width / width as f32);
        let drawn_width = width as f32 * scale;
        let drawn_height = height as f32 * scale;
        Self {
            pixels,
            width,
            height,
            layout: [
                center_x - drawn_width / 2.0,
                center_y - drawn_height / 2.0,
                drawn_width,
                drawn_height,
            ],
        }
    }

    fn sample(&self, x: f32, y: f32) -> f32 {
        let [left, top, width, height] = self.layout;
        if x < left || x >= left + width || y < top || y >= top + height {
            return 0.0;
        }
        let gx = ((x - left) / width * self.width as f32) as usize;
        let gy = ((y - top) / height * self.height as f32) as usize;
        if gx < self.width && gy < self.height {
            f32::from(self.pixels[gy * self.width + gx]) / 255.0
        } else {
            0.0
        }
    }
}

fn pixels_for(
    device: DeviceIcon,
    style: Appearance,
    size: i32,
    show_percentage: bool,
) -> Result<Vec<u32>, String> {
    let number = device.displayed_percentage(show_percentage);
    let percent = device.fill;
    // SAFETY: every GDI object created here is deleted before return and bits points into the owned DIB section.
    unsafe {
        if !(16..=128).contains(&size) {
            return Err("无效的设备图标尺寸".into());
        }
        let factor = 4;
        let side = size * factor;
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return Err("无法创建图标绘图上下文".into());
        }
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = side;
        info.bmiHeader.biHeight = -side;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return Err("无法创建设备字形位图".into());
        }
        let previous = SelectObject(dc, bitmap);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0xFFFFFF);
        let glyph = GlyphMask::draw(
            dc,
            bits.cast(),
            side,
            &device.kind.glyph().to_string(),
            ("Segoe Fluent Icons", side, FW_NORMAL),
            [13.6, 14.9, 7.15, 7.8],
        );
        let numbered = number.map(|number| {
            let [left, top, right, bottom] = NUMBERED_BODY;
            let weight = if size <= 20 { FW_BOLD } else { FW_SEMIBOLD };
            let numeral = GlyphMask::draw(
                dc,
                bits.cast(),
                side,
                &number.to_string(),
                ("Segoe UI", side * 7 / 16, weight),
                [
                    right - left - 1.3,
                    4.65,
                    (left + right) / 2.0,
                    (top + bottom) / 2.0 - 0.1,
                ],
            );
            let edge = left + (right - left) * f32::from(number) / 100.0;
            (numeral, edge)
        });
        SelectObject(dc, previous);
        DeleteObject(bitmap);
        DeleteDC(dc);

        let ink = channels(style.foreground);
        let fill = channels(style.fill);
        let unit = 16.0 / side as f32;
        let mut result = vec![0u32; (size * size) as usize];
        for py in 0..size {
            for px in 0..size {
                let mut sum = [0f32; 4];
                for sy in 0..factor {
                    for sx in 0..factor {
                        let x = (px * factor + sx) as f32 * unit + unit / 2.0;
                        let y = (py * factor + sy) as f32 * unit + unit / 2.0;
                        let p = if let Some((numeral, edge)) = &numbered
                            && rounded(x, y, NUMBERED_CLEARANCE, 2.0)
                        {
                            numbered_battery(x, y, *edge, numeral.sample(x, y), ink, fill)
                        } else if numbered.is_none() && x > 6.25 && y > 9.7 {
                            // Keep a transparent gap between the device and its battery badge.
                            let outer = rounded(x, y, [7.0, 10.6, 14.9, 15.35], 0.65);
                            let inner = rounded(x, y, [8.0, 11.55, 13.95, 14.4], 0.15);
                            let terminal = (14.9..15.9).contains(&x) && (12.0..14.0).contains(&y);
                            let frame = (outer && !inner) || terminal;
                            let level = inner
                                && percent.is_some()
                                && x <= 8.0
                                    + 5.95 * f32::from(percent.unwrap_or(0).min(100)) / 100.0;
                            let unknown = inner
                                && percent.is_none()
                                && ((x - 8.0) / 5.95 + (y - 11.55) / 2.85 - 1.0).abs() < 0.17;
                            if frame || level || unknown {
                                [fill[0], fill[1], fill[2], 255.0]
                            } else {
                                [0.0; 4]
                            }
                        } else {
                            let glyph_alpha = glyph.sample(x, y);
                            [
                                ink[0] * glyph_alpha,
                                ink[1] * glyph_alpha,
                                ink[2] * glyph_alpha,
                                255.0 * glyph_alpha,
                            ]
                        };
                        for c in 0..4 {
                            sum[c] += p[c] / (factor * factor) as f32;
                        }
                    }
                }
                result[(py * size + px) as usize] = ((sum[3].round() as u32) << 24)
                    | ((sum[0].round() as u32) << 16)
                    | ((sum[1].round() as u32) << 8)
                    | (sum[2].round() as u32);
            }
        }
        Ok(result)
    }
}
pub fn create(
    device: DeviceIcon,
    style: Appearance,
    size: i32,
    show_percentage: bool,
) -> Result<HICON, String> {
    // SAFETY: the pixel buffer matches the DIB dimensions and every created GDI object is deleted.
    unsafe {
        let pixels = pixels_for(device, style, size, show_percentage)?;
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = size;
        info.bmiHeader.biHeight = -size;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let image = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if image.is_null() {
            return Err("无法创建电量图标位图".into());
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
        let mask_bits = vec![0u8; (((size + 15) / 16) * 2 * size) as usize];
        let mask = CreateBitmap(size, size, 1, 1, mask_bits.as_ptr().cast());
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: image,
        });
        DeleteObject(mask);
        DeleteObject(image);
        if icon.is_null() {
            Err("无法创建设备电量图标".into())
        } else {
            Ok(icon)
        }
    }
}
/// Both icon modes in light and dark: 16 px native, and 28 px at 2x zoom.
pub fn export_preview(path: &std::path::Path) -> Result<(), String> {
    let width = 640usize;
    let height = 480usize;
    let mut canvas = vec![0u8; width * height * 4];
    let cases = [
        (Kind::Mouse, Some(100)),
        (Kind::Keyboard, Some(75)),
        (Kind::Headset, Some(37)),
        (Kind::Gamepad, Some(20)),
        (Kind::Phone, Some(5)),
        (Kind::Mouse, Some(0)),
        (Kind::Headset, Some(60)),
        (Kind::Keyboard, None),
    ];
    for (row, (dark, show_percentage)) in
        [(false, false), (true, false), (false, true), (true, true)]
            .into_iter()
            .enumerate()
    {
        let bg = if dark { [32u8; 3] } else { [250u8; 3] };
        for y in row * 120..(row + 1) * 120 {
            for x in 0..width {
                let at = (y * width + x) * 4;
                canvas[at..at + 3].copy_from_slice(&bg);
                canvas[at + 3] = 255;
            }
        }
        for (column, (kind, percent)) in cases.into_iter().enumerate() {
            let device = DeviceIcon {
                kind,
                fill: percent,
                percent,
                charging: column == 6,
            };
            let style = device.appearance(dark, false);
            for (dy, size, zoom) in [(16, 16, 1), (51, 28, 2)] {
                let image = pixels_for(device, style, size, show_percentage)?;
                for y in 0..size as usize {
                    for x in 0..size as usize {
                        let p = image[y * size as usize + x];
                        let a = p >> 24;
                        let c = [p & 255, (p >> 8) & 255, (p >> 16) & 255];
                        for sy in 0..zoom {
                            for sx in 0..zoom {
                                let at = (((row * 120 + dy + y * zoom + sy) * width)
                                    + (column * 80 + 15 + x * zoom + sx))
                                    * 4;
                                for i in 0..3 {
                                    canvas[at + i] =
                                        (c[i] + u32::from(bg[i]) * (255 - a) / 255).min(255) as u8;
                                }
                                canvas[at + 3] = 255;
                            }
                        }
                    }
                }
            }
        }
    }
    let mut bmp = Vec::with_capacity(54 + canvas.len());
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&(54u32 + canvas.len() as u32).to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&54u32.to_le_bytes());
    bmp.extend_from_slice(&40u32.to_le_bytes());
    bmp.extend_from_slice(&(width as i32).to_le_bytes());
    bmp.extend_from_slice(&(-(height as i32)).to_le_bytes());
    bmp.extend_from_slice(&1u16.to_le_bytes());
    bmp.extend_from_slice(&32u16.to_le_bytes());
    bmp.extend_from_slice(&[0; 24]);
    bmp.extend_from_slice(&canvas);
    std::fs::write(path, bmp).map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::{Level, Value};

    fn mouse_icon(value: Value) -> DeviceIcon {
        DeviceIcon::from_reading(&Reading::new(value, Kind::Mouse, Power::Battery))
    }

    #[test]
    fn colors_reflect_charge_and_level() {
        assert_ne!(
            appearance(true, false, Some(5), false).fill,
            appearance(true, false, Some(75), false).fill
        );
        assert_ne!(
            appearance(true, false, Some(75), true).fill,
            appearance(true, false, Some(75), false).fill
        );
    }
    #[test]
    fn battery_badge_fill_grows_with_percentage() {
        let style = appearance(true, false, Some(50), false);
        let mut previous = 0u64;
        for percent in [0, 20, 50, 100] {
            let image = pixels_for(mouse_icon(Value::reported(percent)), style, 16, false).unwrap();
            let alpha: u64 = (11..15)
                .flat_map(|y| (8..14).map(move |x| y * 16 + x))
                .map(|i| u64::from(image[i] >> 24))
                .sum();
            assert!(alpha > previous, "fill must grow at {percent}%");
            previous = alpha;
        }
    }
    #[test]
    fn every_device_glyph_stays_visible_with_battery_numbers_on_or_off() {
        for kind in [
            Kind::Mouse,
            Kind::Keyboard,
            Kind::Headset,
            Kind::Gamepad,
            Kind::Phone,
            Kind::Other,
        ] {
            for size in [16, 24, 32, 64] {
                let device = DeviceIcon::from_reading(&Reading::new(
                    Value::reported(18),
                    kind,
                    Power::Battery,
                ));
                let style = device.appearance(true, false);
                let plain = pixels_for(device, style, size, false).unwrap();
                let numbered = pixels_for(device, style, size, true).unwrap();
                let top = (size * (size / 2)) as usize;
                assert!(plain[..top].iter().any(|pixel| pixel >> 24 != 0));
                assert_eq!(plain[..top], numbered[..top], "{kind:?} at {size} px");
                let left = (size / 4) as usize;
                for (plain_row, numbered_row) in plain
                    .chunks_exact(size as usize)
                    .zip(numbered.chunks_exact(size as usize))
                {
                    assert_eq!(
                        plain_row[..left],
                        numbered_row[..left],
                        "{kind:?} at {size} px"
                    );
                }
                assert_ne!(plain[top..], numbered[top..], "{kind:?} at {size} px");
            }
        }
    }
    #[test]
    fn raster_is_premultiplied_at_all_supported_tray_sizes() {
        for size in [16, 20, 24, 32, 64] {
            for p in [None, Some(0), Some(5), Some(37), Some(100)] {
                let device = mouse_icon(p.map_or(Value::Unknown, Value::reported));
                for show in [false, true] {
                    let image =
                        pixels_for(device, device.appearance(true, false), size, show).unwrap();
                    assert_eq!(image.len(), (size * size) as usize);
                    assert!(image.iter().any(|p| p >> 24 != 0));
                    assert!(image.iter().all(|p| {
                        let a = p >> 24;
                        (p & 255) <= a && ((p >> 8) & 255) <= a && ((p >> 16) & 255) <= a
                    }));
                }
            }
        }
    }

    #[test]
    fn only_reported_percentages_get_a_number_in_the_badge() {
        for value in [
            Value::Ordinal { level: Level::High },
            Value::EstimatedPercent {
                percent: 75,
                model_version: 1,
            },
            Value::Unknown,
        ] {
            let icon = mouse_icon(value);
            let style = icon.appearance(true, false);
            assert_eq!(icon.displayed_percentage(true), None);
            assert_eq!(
                pixels_for(icon, style, 16, false),
                pixels_for(icon, style, 16, true)
            );
        }
        for number in [0, 5, 37, 100] {
            let icon = mouse_icon(Value::reported(number));
            let style = icon.appearance(true, false);
            assert_eq!(icon.displayed_percentage(true), Some(number));
            let plain = pixels_for(icon, style, 16, false).unwrap();
            let numbered = pixels_for(icon, style, 16, true).unwrap();
            assert_ne!(plain, numbered);
        }
    }

    #[test]
    fn centered_numerals_have_contrast_on_the_empty_track_and_full_fill() {
        for number in [0, 100] {
            let icon = mouse_icon(Value::reported(number));
            let pixels = pixels_for(icon, icon.appearance(true, false), 16, true).unwrap();
            let center = (10..14).flat_map(|y| (7..12).map(move |x| y * 16 + x));
            assert!(
                center
                    .map(|index| pixels[index] >> 24)
                    .any(|alpha| alpha < 128),
                "the numeral should stand out at {number}%"
            );
        }
    }
}
