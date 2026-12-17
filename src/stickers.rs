use std::fs;
use std::path::{Path, PathBuf};

use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use image::{ExtendedColorType, GenericImageView};

const MAX_STICKER_CELL_ROWS: u32 = 15;
const MAX_STICKER_SEND_SIZE: u32 = 512;

pub struct StickerImage {
    pub width: u16,
    pub height: u16,
    pub pixels: Vec<[u8; 4]>,
}

pub fn sanitize_id(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn media_path(id: &str) -> PathBuf {
    PathBuf::from("bridge/data/media").join(format!("{}.webp", sanitize_id(id)))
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
        .map_err(|error| format!("No se pudo leer el archivo: {error}"))?;

    if data.is_empty() {
        return Err("El archivo está vacío".to_string());
    }

    let is_webp = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("webp"));

    if is_webp {
        return Ok(data);
    }

    let image = image::load_from_memory(&data)
        .map_err(|_| "Formato de imagen no soportado".to_string())?;

    let (source_width, source_height) = image.dimensions();

    if source_width == 0 || source_height == 0 {
        return Err("La imagen no es válida".to_string());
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
        .map_err(|error| format!("No se pudo convertir a WebP: {error}"))?;

    if output.len() > 1_000_000 {
        return Err("El sticker supera el límite de 1 MB".to_string());
    }

    Ok(output)
}
