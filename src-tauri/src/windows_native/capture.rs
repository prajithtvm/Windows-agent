use crate::models::ScreenContext;
use crate::windows_native::uia;
use base64::Engine;
use chrono::Utc;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::DynamicImage;
use std::io::Cursor;
use xcap::Monitor;

/// Captures the primary (or active) monitor strictly on-demand.
/// Never runs continuously; downscales to <= 1280px wide JPEG for low memory & token efficiency,
/// while preserving monitor origin and image dimensions for exact click coordinate mapping.
pub fn capture_screen_on_demand() -> Result<ScreenContext, String> {
    let monitors = Monitor::all().map_err(|e| format!("Failed to enumerate monitors: {e}"))?;
    let primary = monitors
        .iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .or_else(|| monitors.first())
        .ok_or_else(|| "No monitors detected for screen capture".to_string())?;

    let monitor_x = primary.x().unwrap_or(0);
    let monitor_y = primary.y().unwrap_or(0);
    let rgba = primary
        .capture_image()
        .map_err(|e| format!("On-demand screen capture failed: {e}"))?;

    let orig_w = rgba.width();
    let orig_h = rgba.height();
    let dyn_img = DynamicImage::ImageRgba8(rgba);

    let (resized, image_width, image_height) = if orig_w > 1280 {
        let new_h = ((orig_h as f64 * (1280.0 / orig_w as f64)).round() as u32).max(1);
        (
            dyn_img.resize_exact(1280, new_h, FilterType::Triangle),
            1280,
            new_h,
        )
    } else {
        (dyn_img, orig_w, orig_h)
    };

    let rgb = resized.to_rgb8();
    let mut buf = Cursor::new(Vec::new());
    let mut encoder = JpegEncoder::new_with_quality(&mut buf, 80);
    encoder
        .encode_image(&rgb)
        .map_err(|e| format!("JPEG encode failed: {e}"))?;

    let image_base64_jpeg = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
    let visible_windows = uia::list_visible_windows();
    let active_window = visible_windows.iter().find(|w| w.is_foreground).cloned();
    let ui_elements = uia::inspect_foreground_ui_elements(45);

    Ok(ScreenContext {
        captured_at: Utc::now().to_rfc3339(),
        width: orig_w,
        height: orig_h,
        monitor_x,
        monitor_y,
        image_width,
        image_height,
        active_window,
        visible_windows,
        ui_elements,
        image_base64_jpeg,
    })
}
