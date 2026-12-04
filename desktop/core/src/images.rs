//! Downscaling for covers and comic pages. The webview should only ever get
//! images about the size it shows them (ADR 0005: full-size comic pages cost
//! hundreds of MB in a webview).

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;

/// Cover widths, as on the server.
pub const COVER_SIZES: [(&str, u32); 2] = [("sm", 260), ("md", 480)];

/// Requested page widths are rounded up to this step so the cache stays small.
pub const PAGE_WIDTH_STEP: u32 = 160;

/// Decodes `data`, scales it down to `width` (never up) and encodes a JPEG.
/// None if the image can't be decoded (AVIF, for example: then the original is served).
pub fn resize_jpeg(data: &[u8], width: u32) -> Option<Vec<u8>> {
    let img = image::load_from_memory(data).ok()?;
    let img = if img.width() > width {
        let height = ((img.height() as f64) * width as f64 / img.width() as f64).round().max(1.0) as u32;
        img.resize_exact(width, height, FilterType::CatmullRom)
    } else {
        img
    };
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 85).encode_image(&img.to_rgb8()).ok()?;
    Some(out)
}
