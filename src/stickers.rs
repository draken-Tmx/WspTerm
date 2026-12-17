use std::fs;
use std::io::Cursor;
use std::path::Path;

use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use image::{ExtendedColorType, GenericImageView, ImageFormat};

const MAX_STICKER_CELL_ROWS: u32 = 15;
const MAX_STICKER_SEND_SIZE: u32 = 512;

pub struct StickerImage {
    pub width: u16,
    pub height: u16,
    pub pixels: Vec<[u8; 4]>,
}

fn display_limits() -> (u32, u32) {
    let (columns, rows) = crossterm::terminal::size().unwrap_or((80, 24));

    let width_cells = ((columns as u32).saturating_sub(4) * 9 / 10)
        .saturating_sub(2);
    let height_cells = (rows as u32).saturating_sub(9);

    let cell_rows = MAX_STICKER_CELL_ROWS
        .min(height_cells)
        .min(width_cells / 2)
        .max(1);
    let cell_cols = cell_rows * 2;

    (cell_cols * 2, cell_rows * 4)
}

pub fn decode_sticker(path: &Path) -> Option<StickerImage> {
    let (max_width, max_height) = display_limits();
    decode_sticker_sized(path, max_width, max_height)
}

pub fn load_sticker_image(path: &Path) -> Option<image::DynamicImage> {
    let data = fs::read(path).ok()?;
    image::load_from_memory(&data).ok()
}

pub fn decode_sticker_sized(
    path: &Path,
    max_width: u32,
    max_height: u32,
) -> Option<StickerImage> {
    let data = fs::read(path).ok()?;
    let image = image::load_from_memory(&data).ok()?;
    let (source_width, source_height) = image.dimensions();

    if source_width == 0 || source_height == 0 {
        return None;
    }

    let scale = (max_width as f64 / source_width as f64)
        .min(max_height as f64 / source_height as f64);

    let width =
        ((source_width as f64 * scale).round() as u32).clamp(1, max_width);
    let height =
        ((source_height as f64 * scale).round() as u32).clamp(1, max_height);

    let resized = image
        .resize_exact(width, height, FilterType::Lanczos3)
        .to_rgba8();

    Some(StickerImage {
        width: width as u16,
        height: height as u16,
        pixels: resized.pixels().map(|pixel| pixel.0).collect(),
    })
}


pub fn prepare_sticker(path: &Path) -> Result<Vec<u8>, String> {
    let data = fs::read(path)
        .map_err(|error| format!("Could not read file: {error}"))?;

    if data.is_empty() {
        return Err("The file is empty".to_string());
    }

    let is_webp = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("webp"));

    if is_webp {
        return Ok(data);
    }

    let image = image::load_from_memory(&data)
        .map_err(|_| "Unsupported image format".to_string())?;

    let (source_width, source_height) = image.dimensions();

    if source_width == 0 || source_height == 0 {
        return Err("The image is not valid".to_string());
    }

    let scale = (MAX_STICKER_SEND_SIZE as f64 / source_width as f64)
        .min(MAX_STICKER_SEND_SIZE as f64 / source_height as f64)
        .min(1.0);

    let width = ((source_width as f64 * scale).round() as u32).max(1);
    let height = ((source_height as f64 * scale).round() as u32).max(1);

    let resized = if scale < 1.0 {
        image.resize_exact(width, height, FilterType::Triangle)
    } else {
        image
    };

    let rgba = resized.to_rgba8();
    let mut output = Vec::new();
    WebPEncoder::new_lossless(&mut output)
        .encode(rgba.as_raw(), rgba.width(), rgba.height(), ExtendedColorType::Rgba8)
        .map_err(|error| format!("Could not convert to WebP: {error}"))?;

    if output.len() > 1_000_000 {
        return Err("Sticker exceeds the 1 MB limit".to_string());
    }

    Ok(output)
}

pub fn prepare_image(path: &Path) -> Result<(Vec<u8>, &'static str), String> {
    let data = fs::read(path)
        .map_err(|error| format!("Could not read file: {error}"))?;

    if data.is_empty() {
        return Err("The file is empty".to_string());
    }

    if data.len() > 25 * 1024 * 1024 {
        return Err("Image exceeds the 25 MB limit".to_string());
    }

    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .unwrap_or_default();

    match extension.as_str() {
        "jpg" | "jpeg" => Ok((data, "image/jpeg")),
        "png" => Ok((data, "image/png")),
        "webp" => {
            let image = image::load_from_memory(&data)
                .map_err(|_| "Unsupported image format".to_string())?;
            let mut output = Cursor::new(Vec::new());
            image
                .write_to(&mut output, ImageFormat::Png)
                .map_err(|error| format!("Could not convert image: {error}"))?;
            Ok((output.into_inner(), "image/png"))
        }
        _ => Err("Unsupported image format. Use PNG, JPG or WebP.".to_string()),
    }
}
