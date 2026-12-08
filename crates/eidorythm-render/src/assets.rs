//! Loading the image and font files an evaluated scene draws with.
//!
//! [`load_assets`] reads exactly the assets the nodes of an
//! [`EvaluatedScene`] refer to and decodes them into an [`Assets`] set, which
//! [`lower`](crate::lower) then reads without touching the file system.
//! Images are PNG files, decoded by [`decode_png`]; fonts are TrueType or
//! OpenType files that Parley must be able to register.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::File;
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eidorythm_eval::{EvaluatedContent, EvaluatedScene};
use eidorythm_scene::Project;

use crate::draw::{Font, ImageData};
use crate::renderer::{MAX_DIMENSION, MAX_PIXELS, is_valid_size};
use crate::text::TextShaper;

/// The largest asset file, in bytes, [`load_assets`] reads: 64 MiB.
///
/// A larger file is refused with [`AssetError::Unreadable`] after reading at
/// most one byte past the limit, so an oversized or endless file never fills
/// memory.
pub const MAX_ASSET_BYTES: usize = 64 * 1024 * 1024;

/// Decoded images and fonts, each under the id of the asset it came from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Assets {
    images: BTreeMap<String, ImageData>,
    fonts: BTreeMap<String, Font>,
}

impl Assets {
    /// Creates an empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds or replaces the image of the asset `id`.
    pub fn insert_image(&mut self, id: impl Into<String>, image: ImageData) {
        self.images.insert(id.into(), image);
    }

    /// Adds or replaces the font of the asset `id`.
    pub fn insert_font(&mut self, id: impl Into<String>, font: Font) {
        self.fonts.insert(id.into(), font);
    }

    /// The image of the asset `id`, if loaded.
    #[must_use]
    pub fn image(&self, id: &str) -> Option<&ImageData> {
        self.images.get(id)
    }

    /// The font of the asset `id`, if loaded.
    #[must_use]
    pub fn font(&self, id: &str) -> Option<&Font> {
        self.fonts.get(id)
    }
}

/// An error from decoding a PNG with [`decode_png`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PngDecodeError {
    /// The bytes are not a PNG the decoder can read.
    Malformed(String),
    /// The image is larger than any renderer accepts (see
    /// [`is_valid_size`]).
    TooLarge {
        /// Width declared by the PNG header.
        width: u32,
        /// Height declared by the PNG header.
        height: u32,
    },
}

impl fmt::Display for PngDecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(reason) => write!(f, "not a readable PNG: {reason}"),
            Self::TooLarge { width, height } => write!(
                f,
                "the image is {width}x{height}; each side must be at most {MAX_DIMENSION} pixels, with at most {MAX_PIXELS} pixels in total"
            ),
        }
    }
}

impl std::error::Error for PngDecodeError {}

/// Decodes a PNG of any color type and bit depth into straight-alpha RGBA8
/// pixels.
///
/// Palette and low bit depth images are expanded, 16-bit samples are reduced
/// to 8 bits, grayscale becomes gray RGB, and an image without alpha becomes
/// opaque. The size from the header is checked before the pixel buffer is
/// allocated.
///
/// # Errors
///
/// Returns [`PngDecodeError::TooLarge`] when the declared size fails
/// [`is_valid_size`], and [`PngDecodeError::Malformed`] when the bytes do not
/// decode.
pub fn decode_png(bytes: &[u8]) -> Result<ImageData, PngDecodeError> {
    let malformed = |err: ::png::DecodingError| PngDecodeError::Malformed(err.to_string());
    let mut decoder = ::png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(
        ::png::Transformations::normalize_to_color8() | ::png::Transformations::ALPHA,
    );
    let (width, height) = decoder.read_header_info().map_err(malformed)?.size();
    if !is_valid_size(width, height) {
        return Err(PngDecodeError::TooLarge { width, height });
    }
    let mut reader = decoder.read_info().map_err(malformed)?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| PngDecodeError::Malformed("the image does not fit in memory".into()))?;
    let mut buffer = vec![0; size];
    let info = reader.next_frame(&mut buffer).map_err(malformed)?;
    buffer.truncate(info.buffer_size());
    let pixels = match (info.color_type, info.bit_depth) {
        (::png::ColorType::Rgba, ::png::BitDepth::Eight) => buffer,
        (::png::ColorType::GrayscaleAlpha, ::png::BitDepth::Eight) => buffer
            .chunks_exact(2)
            .flat_map(|pixel| [pixel[0], pixel[0], pixel[0], pixel[1]])
            .collect(),
        (color_type, bit_depth) => {
            return Err(PngDecodeError::Malformed(format!(
                "unexpected decoded format {color_type:?} at {bit_depth:?}"
            )));
        }
    };
    ImageData::new(info.width, info.height, Arc::from(pixels))
        .map_err(|err| PngDecodeError::Malformed(err.to_string()))
}

/// An error from loading the assets of a scene. Every variant names the asset
/// id and the path the file was looked for at.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AssetError {
    /// The file is missing, could not be read, or is larger than
    /// [`MAX_ASSET_BYTES`].
    Unreadable {
        /// The id of the asset.
        id: String,
        /// The resolved path of the file.
        path: PathBuf,
        /// What went wrong.
        reason: String,
    },
    /// The file was read but is not a usable image or font: a PNG that does
    /// not decode or is too large to render, or a font Parley cannot register.
    Decode {
        /// The id of the asset.
        id: String,
        /// The resolved path of the file.
        path: PathBuf,
        /// What went wrong.
        reason: String,
    },
}

impl AssetError {
    /// The id of the asset that failed.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Unreadable { id, .. } | Self::Decode { id, .. } => id,
        }
    }

    /// The resolved path of the file that failed.
    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            Self::Unreadable { path, .. } | Self::Decode { path, .. } => path,
        }
    }
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { id, path, reason } => write!(
                f,
                "cannot read asset {id:?} at {}: {reason}",
                path.display()
            ),
            Self::Decode { id, path, reason } => write!(
                f,
                "cannot decode asset {id:?} at {}: {reason}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for AssetError {}

/// Loads every image and font the nodes of `scene` refer to, each id once,
/// from the paths `project` declares for them, resolved against `base_dir`
/// (the directory of the project file).
///
/// Every node counts, shown or hidden, so the result does not depend on which
/// nodes are visible at the evaluated time. An id with no asset in `project`
/// is skipped; [`lower`](crate::lower) reports it as missing.
///
/// # Errors
///
/// Returns [`AssetError::Unreadable`] when a file is missing, cannot be read
/// or is larger than [`MAX_ASSET_BYTES`], and [`AssetError::Decode`] when an
/// image is not a renderable PNG or a font cannot be registered.
pub fn load_assets(
    project: &Project,
    scene: &EvaluatedScene,
    base_dir: &Path,
) -> Result<Assets, AssetError> {
    let mut images = BTreeSet::new();
    let mut fonts = BTreeSet::new();
    for node in &scene.nodes {
        match &node.content {
            EvaluatedContent::Image(image) => {
                images.insert(image.asset.as_str());
            }
            EvaluatedContent::Text(text) => {
                if let Some(font) = &text.font {
                    fonts.insert(font.as_str());
                }
            }
            _ => {}
        }
    }

    let declared = |id: &str| project.assets.iter().find(|asset| asset.id == id);
    let mut assets = Assets::new();
    for id in images {
        let Some(asset) = declared(id) else { continue };
        let path = base_dir.join(&asset.path);
        let bytes = read_asset(id, &path)?;
        let image = decode_png(&bytes).map_err(|err| AssetError::Decode {
            id: id.to_owned(),
            path: path.clone(),
            reason: err.to_string(),
        })?;
        assets.insert_image(id, image);
    }
    for id in fonts {
        let Some(asset) = declared(id) else { continue };
        let path = base_dir.join(&asset.path);
        let font = Font::new(Arc::from(read_asset(id, &path)?), 0);
        TextShaper::with_font(&font).map_err(|err| AssetError::Decode {
            id: id.to_owned(),
            path: path.clone(),
            reason: err.to_string(),
        })?;
        assets.insert_font(id, font);
    }
    Ok(assets)
}

/// Reads the file of asset `id`, refusing one larger than
/// [`MAX_ASSET_BYTES`].
fn read_asset(id: &str, path: &Path) -> Result<Vec<u8>, AssetError> {
    let unreadable = |reason: String| AssetError::Unreadable {
        id: id.to_owned(),
        path: path.to_owned(),
        reason,
    };
    let bytes = read_at_most(path, MAX_ASSET_BYTES).map_err(|err| unreadable(err.to_string()))?;
    if bytes.len() > MAX_ASSET_BYTES {
        return Err(unreadable(format!(
            "the file is larger than the limit of {MAX_ASSET_BYTES} bytes"
        )));
    }
    Ok(bytes)
}

/// Reads at most `limit + 1` bytes, so a result longer than `limit` tells
/// that the file is over the limit without reading all of it.
fn read_at_most(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let cap = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    File::open(path)?.take(cap).read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::png::encode_png;
    use crate::renderer::RgbaImage;

    fn encoded(image: &RgbaImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        encode_png(&mut bytes, image).unwrap();
        bytes
    }

    /// The CRC-32 of PNG chunks (ISO 3309, reflected polynomial).
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0_u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    #[test]
    fn decode_png_round_trips_encode_png() {
        let image = RgbaImage {
            width: 3,
            height: 2,
            pixels: vec![
                255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, //
                10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 255,
            ],
        };
        let decoded = decode_png(&encoded(&image)).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (3, 2));
        assert_eq!(decoded.pixels(), &image.pixels[..]);
    }

    #[test]
    fn decode_png_normalizes_grayscale_and_rgb_to_rgba8() {
        let encode = |color, depth, data: &[u8]| {
            let mut bytes = Vec::new();
            let mut encoder = ::png::Encoder::new(&mut bytes, 2, 1);
            encoder.set_color(color);
            encoder.set_depth(depth);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(data).unwrap();
            writer.finish().unwrap();
            bytes
        };
        let gray = decode_png(&encode(
            ::png::ColorType::Grayscale,
            ::png::BitDepth::Eight,
            &[7, 200],
        ))
        .unwrap();
        assert_eq!(gray.pixels(), &[7, 7, 7, 255, 200, 200, 200, 255]);
        let rgb16 = decode_png(&encode(
            ::png::ColorType::Rgb,
            ::png::BitDepth::Sixteen,
            &[255, 0, 0, 0, 0x80, 0, 0, 0, 0, 0, 255, 255],
        ))
        .unwrap();
        assert_eq!(rgb16.pixels(), &[255, 0, 128, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn decode_png_rejects_garbage() {
        assert!(matches!(
            decode_png(b"definitely not a png"),
            Err(PngDecodeError::Malformed(_))
        ));
        assert!(matches!(decode_png(&[]), Err(PngDecodeError::Malformed(_))));
    }

    #[test]
    fn decode_png_rejects_an_oversized_header_before_decoding() {
        let mut bytes = encoded(&RgbaImage {
            width: 1,
            height: 1,
            pixels: vec![0, 0, 0, 255],
        });
        // The IHDR chunk follows the 8-byte signature: length (4), type (4),
        // width (4), height (4), five more bytes, then the CRC of type and
        // data.
        bytes[16..20].copy_from_slice(&60_000_u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&50_000_u32.to_be_bytes());
        let crc = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        assert_eq!(
            decode_png(&bytes),
            Err(PngDecodeError::TooLarge {
                width: 60_000,
                height: 50_000
            })
        );

        // A real image one pixel wider than any renderer accepts.
        let wide = encoded(&RgbaImage {
            width: MAX_DIMENSION + 1,
            height: 1,
            pixels: vec![0; (MAX_DIMENSION as usize + 1) * 4],
        });
        assert!(matches!(
            decode_png(&wide),
            Err(PngDecodeError::TooLarge { .. })
        ));
    }
}
