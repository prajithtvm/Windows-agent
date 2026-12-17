use crate::models::{ScreenContext, WindowInfo};
use crate::windows_native::uia;
use base64::Engine;
use chrono::Utc;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::DynamicImage;
use sha2::{Digest, Sha256};
use std::io::Cursor;
use xcap::{Monitor, Window as XcapWindow};

/// Captures the primary (or active) monitor strictly on-demand.
pub fn capture_screen_on_demand() -> Result<ScreenContext, String> {
    capture_screen_with_options(false, &[], false)
}

/// Computes a fast visual fingerprint for detecting whether screen content actually changed.
pub fn compute_frame_fingerprint(screen: &ScreenContext) -> String {
    let mut hasher = Sha256::new();
    if let Some(ref w) = screen.active_window {
        hasher.update(w.title.as_bytes());
    }
    hasher.update(screen.image_base64_jpeg.len().to_le_bytes());
    let bytes = screen.image_base64_jpeg.as_bytes();
    if !bytes.is_empty() {
        let step = (bytes.len() / 256).max(1);
        for chunk in bytes.chunks(step).take(256) {
            if let Some(&b) = chunk.first() {
                hasher.update([b]);
            }
        }
    }
    hex::encode(hasher.finalize())
}

fn is_skydesk_window(title: &str, app: &str) -> bool {
    let t = title.to_lowercase();
    let a = app.to_lowercase();
    t.starts_with("skydesk") || a.contains("skydesk")
}

/// Captures either the full primary monitor OR (when `private_mode` is enabled and not capturing desktop)
/// strictly the focused/allowlisted external application window so background apps never leak to AI.
pub fn capture_screen_with_options(
    private_mode: bool,
    private_apps: &[String],
    lightweight_mode: bool,
) -> Result<ScreenContext, String> {
    capture_screen_with_goal(private_mode, private_apps, lightweight_mode, false)
}

pub fn capture_screen_with_goal(
    private_mode: bool,
    private_apps: &[String],
    lightweight_mode: bool,
    force_desktop_monitor: bool,
) -> Result<ScreenContext, String> {
    let raw = capture_raw_buffer(private_mode, private_apps, force_desktop_monitor)?;
    encode_captured_screen(raw, lightweight_mode, false)
}

/// Raw uncompressed monitor/window frame retained briefly in-memory during a step
/// so Pass-2 zoomed local refinement can crop exact 1:1 native pixels with zero re-capture.
pub struct RawCapturedFrame {
    pub rgba: image::RgbaImage,
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub active_override: Option<WindowInfo>,
}

pub fn capture_raw_buffer(
    private_mode: bool,
    private_apps: &[String],
    force_desktop_monitor: bool,
) -> Result<RawCapturedFrame, String> {
    let (rgba, monitor_x, monitor_y, active_override) = if private_mode && !force_desktop_monitor {
        let wins = XcapWindow::all().map_err(|e| format!("Private capture failed: {e}"))?;
        let eligible: Vec<XcapWindow> = wins
            .into_iter()
            .filter(|w| {
                if w.is_minimized().unwrap_or(false) {
                    return false;
                }
                let width = w.width().unwrap_or(0);
                let height = w.height().unwrap_or(0);
                if width < 80 || height < 80 {
                    return false;
                }
                let title = w.title().unwrap_or_default();
                let app = w.app_name().unwrap_or_default();
                if title.trim().is_empty() || is_skydesk_window(&title, &app) {
                    return false;
                }
                true
            })
            .collect();

        let candidate = if !private_apps.is_empty() {
            let matching: Vec<&XcapWindow> = eligible
                .iter()
                .filter(|w| {
                    let t_low = w.title().unwrap_or_default().to_lowercase();
                    let a_low = w.app_name().unwrap_or_default().to_lowercase();
                    private_apps.iter().any(|allowed| {
                        let al = allowed.trim().to_lowercase();
                        !al.is_empty() && (t_low.contains(&al) || a_low.contains(&al))
                    })
                })
                .collect();
            matching
                .iter()
                .find(|w| w.is_focused().unwrap_or(false))
                .or_else(|| matching.first())
                .map(|w| (*w).clone())
        } else {
            eligible
                .iter()
                .find(|w| w.is_focused().unwrap_or(false))
                .or_else(|| eligible.first())
                .cloned()
        };

        let target_win = candidate.ok_or_else(|| {
            if private_apps.is_empty() {
                "Private Capture Mode: no active non-SKYDESK window found to capture.".to_string()
            } else {
                format!(
                    "Private Capture Mode blocked screenshot: active window does not match allowed Private Capture apps ({}).",
                    private_apps.join(", ")
                )
            }
        })?;

        let title = target_win.title().unwrap_or_else(|_| "Application Window".into());
        let app_name = target_win.app_name().unwrap_or_default();
        let wx = target_win.x().unwrap_or(0);
        let wy = target_win.y().unwrap_or(0);
        let ww = target_win.width().unwrap_or(0) as i32;
        let wh = target_win.height().unwrap_or(0) as i32;
        let img = target_win
            .capture_image()
            .map_err(|e| format!("Window-scoped private capture failed for '{title}': {e}"))?;
        let win_info = WindowInfo {
            title,
            process_name: app_name,
            x: wx,
            y: wy,
            width: ww,
            height: wh,
            is_foreground: true,
        };
        (img, wx, wy, Some(win_info))
    } else {
        let monitors = Monitor::all().map_err(|e| format!("Failed to enumerate monitors: {e}"))?;
        // For Desktop tasks, always prefer the primary monitor (where desktop icons reside even if Chat is on a secondary display)
        let selected_monitor = if force_desktop_monitor {
            monitors
                .iter()
                .find(|m| m.is_primary().unwrap_or(false))
                .or_else(|| monitors.first())
        } else {
            crate::windows_native::input::get_cursor_position()
                .and_then(|(cx, cy)| {
                    monitors.iter().find(|m| {
                        let mx = m.x().unwrap_or(0);
                        let my = m.y().unwrap_or(0);
                        let mw = m.width().unwrap_or(0) as i32;
                        let mh = m.height().unwrap_or(0) as i32;
                        cx >= mx && cx < mx + mw && cy >= my && cy < my + mh
                    })
                })
                .or_else(|| monitors.iter().find(|m| m.is_primary().unwrap_or(false)))
                .or_else(|| monitors.first())
        }
        .ok_or_else(|| "No monitors detected for screen capture".to_string())?;

        let mx = selected_monitor.x().unwrap_or(0);
        let my = selected_monitor.y().unwrap_or(0);
        let img = selected_monitor
            .capture_image()
            .map_err(|e| format!("On-demand screen capture failed: {e}"))?;
        (img, mx, my, None)
    };

    Ok(RawCapturedFrame {
        rgba,
        monitor_x,
        monitor_y,
        active_override,
    })
}

fn draw_subtle_grid_and_ticks(img: &mut image::RgbImage) {
    let w = img.width();
    let h = img.height();
    if w < 100 || h < 100 {
        return;
    }
    // Subtle translucent gridlines every 10% (0..1000 normalized ruler) so Vision grounds icons accurately
    for step in 1..10 {
        let gx = ((w as f64 * step as f64) / 10.0).round() as u32;
        if gx < w {
            for y in (0..h).step_by(6) {
                let p = img.get_pixel_mut(gx, y);
                p[0] = ((p[0] as u16 * 3 + 220) / 4) as u8;
                p[1] = ((p[1] as u16 * 3 + 220) / 4) as u8;
                p[2] = ((p[2] as u16 * 3 + 120) / 4) as u8;
            }
        }
        let gy = ((h as f64 * step as f64) / 10.0).round() as u32;
        if gy < h {
            for x in (0..w).step_by(6) {
                let p = img.get_pixel_mut(x, gy);
                p[0] = ((p[0] as u16 * 3 + 220) / 4) as u8;
                p[1] = ((p[1] as u16 * 3 + 220) / 4) as u8;
                p[2] = ((p[2] as u16 * 3 + 120) / 4) as u8;
            }
        }
    }
}

pub fn encode_captured_screen(
    raw: RawCapturedFrame,
    lightweight_mode: bool,
    with_planner_grid: bool,
) -> Result<ScreenContext, String> {
    let orig_w = raw.rgba.width();
    let orig_h = raw.rgba.height();
    let dyn_img = DynamicImage::ImageRgba8(raw.rgba);

    let max_width = if lightweight_mode { 1440 } else { 1920 };
    let jpeg_quality = if lightweight_mode { 82 } else { 88 };

    let (resized, image_width, image_height) = if orig_w > max_width {
        let new_h = ((orig_h as f64 * (max_width as f64 / orig_w as f64)).round() as u32).max(1);
        (
            dyn_img.resize_exact(max_width, new_h, FilterType::CatmullRom),
            max_width,
            new_h,
        )
    } else {
        (dyn_img, orig_w, orig_h)
    };

    let mut rgb = resized.to_rgb8();
    if with_planner_grid {
        draw_subtle_grid_and_ticks(&mut rgb);
    }
    let mut buf = Cursor::new(Vec::new());
    let mut encoder = JpegEncoder::new_with_quality(&mut buf, jpeg_quality);
    encoder
        .encode_image(&rgb)
        .map_err(|e| format!("JPEG encode failed: {e}"))?;

    let image_base64_jpeg = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
    let (visible_windows, active_window, ui_elements) = if let Some(scoped) = raw.active_override {
        (vec![scoped.clone()], Some(scoped), uia::inspect_foreground_ui_elements(35))
    } else {
        let vis = uia::list_visible_windows();
        let act = vis.iter().find(|w| w.is_foreground).cloned();
        let els = uia::inspect_foreground_ui_elements(45);
        (vis, act, els)
    };

    Ok(ScreenContext {
        captured_at: Utc::now().to_rfc3339(),
        width: orig_w,
        height: orig_h,
        monitor_x: raw.monitor_x,
        monitor_y: raw.monitor_y,
        image_width,
        image_height,
        active_window,
        visible_windows,
        ui_elements,
        image_base64_jpeg,
    })
}

/// Crops a 1:1 native-resolution `crop_size x crop_size` window around `(screen_x, screen_y)`
/// from a `RawCapturedFrame` (with center crosshairs) for ultra-precise click grounding.
pub fn encode_zoom_crop_around(
    raw: &RawCapturedFrame,
    screen_x: i32,
    screen_y: i32,
    crop_size: u32,
) -> Result<(String, i32, i32, u32, u32), String> {
    let fw = raw.rgba.width() as i32;
    let fh = raw.rgba.height() as i32;
    let half = (crop_size / 2) as i32;
    let rel_x = screen_x - raw.monitor_x;
    let rel_y = screen_y - raw.monitor_y;
    let left = (rel_x - half).clamp(0, (fw - crop_size as i32).max(0));
    let top = (rel_y - half).clamp(0, (fh - crop_size as i32).max(0));
    let cw = (crop_size as i32).min(fw - left).max(1) as u32;
    let ch = (crop_size as i32).min(fh - top).max(1) as u32;

    let sub = image::imageops::crop_imm(&raw.rgba, left as u32, top as u32, cw, ch).to_image();
    let mut rgb = DynamicImage::ImageRgba8(sub).to_rgb8();

    // Subtle 50px ticks + border markers inside crop so vision places (x, y) dead-center
    for gx in (50..cw).step_by(50) {
        for y in (0..ch).step_by(5) {
            let p = rgb.get_pixel_mut(gx, y);
            p[0] = ((p[0] as u16 * 3 + 235) / 4) as u8;
            p[1] = ((p[1] as u16 * 3 + 235) / 4) as u8;
            p[2] = ((p[2] as u16 * 3 + 100) / 4) as u8;
        }
    }
    for gy in (50..ch).step_by(50) {
        for x in (0..cw).step_by(5) {
            let p = rgb.get_pixel_mut(x, gy);
            p[0] = ((p[0] as u16 * 3 + 235) / 4) as u8;
            p[1] = ((p[1] as u16 * 3 + 235) / 4) as u8;
            p[2] = ((p[2] as u16 * 3 + 100) / 4) as u8;
        }
    }

    let mut buf = Cursor::new(Vec::new());
    let mut encoder = JpegEncoder::new_with_quality(&mut buf, 92);
    encoder
        .encode_image(&rgb)
        .map_err(|e| format!("Zoom crop JPEG encode failed: {e}"))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
    Ok((b64, raw.monitor_x + left, raw.monitor_y + top, cw, ch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_crop_maps_multi_monitor_coordinates_accurately() {
        let img = image::RgbaImage::new(1920, 1080);
        let raw = RawCapturedFrame {
            rgba: img,
            monitor_x: 1920,
            monitor_y: 0,
            active_override: None,
        };
        let target_sx = 2000;
        let target_sy = 140;
        let (_b64, crop_left, crop_top, cw, ch) =
            encode_zoom_crop_around(&raw, target_sx, target_sy, 320).unwrap();
        assert_eq!(cw, 320);
        assert_eq!(ch, 320);
        // rel_x = 80 -> clamped left = 0 -> crop_left = 1920, target offset = 80
        assert_eq!(crop_left, 1920);
        assert_eq!(crop_top, 0);
        assert_eq!(crop_left + 80, target_sx);
        assert_eq!(crop_top + 140, target_sy);
    }
}
