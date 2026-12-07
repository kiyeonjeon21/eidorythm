//! PNG output for rendered images.

use std::fmt;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::renderer::RgbaImage;

/// An error from encoding or writing a PNG.
#[derive(Debug)]
#[non_exhaustive]
pub enum PngError {
    /// The image's pixel buffer does not match its dimensions.
    InvalidImage {
        /// Bytes implied by the dimensions.
        expected: usize,
        /// Bytes in the buffer.
        actual: usize,
    },
    /// The file could not be created or written.
    Io(std::io::Error),
    /// The PNG encoder failed.
    Encoding(::png::EncodingError),
}

impl fmt::Display for PngError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidImage { expected, actual } => write!(
                f,
                "image buffer has {actual} bytes, but its dimensions need {expected}"
            ),
            Self::Io(err) => write!(f, "could not write PNG: {err}"),
            Self::Encoding(err) => write!(f, "could not encode PNG: {err}"),
        }
    }
}

impl std::error::Error for PngError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidImage { .. } => None,
            Self::Io(err) => Some(err),
            Self::Encoding(err) => Some(err),
        }
    }
}

impl From<std::io::Error> for PngError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<::png::EncodingError> for PngError {
    fn from(err: ::png::EncodingError) -> Self {
        Self::Encoding(err)
    }
}

/// Encodes an image as an 8-bit sRGB RGBA PNG into `writer`.
///
/// # Errors
///
/// Returns [`PngError`] if the pixel buffer does not match the dimensions or
/// encoding or writing fails.
pub fn encode_png<W: Write>(writer: W, image: &RgbaImage) -> Result<(), PngError> {
    let expected =
        usize::try_from(u64::from(image.width) * u64::from(image.height) * 4).unwrap_or(usize::MAX);
    if image.pixels.len() != expected || expected == 0 {
        return Err(PngError::InvalidImage {
            expected,
            actual: image.pixels.len(),
        });
    }
    let mut encoder = ::png::Encoder::new(writer, image.width, image.height);
    encoder.set_color(::png::ColorType::Rgba);
    encoder.set_depth(::png::BitDepth::Eight);
    encoder.set_source_srgb(::png::SrgbRenderingIntent::RelativeColorimetric);
    let mut png_writer = encoder.write_header()?;
    png_writer.write_image_data(&image.pixels)?;
    png_writer.finish()?;
    Ok(())
}

/// Writes an image as an 8-bit sRGB RGBA PNG file at `path`.
///
/// # Errors
///
/// Returns [`PngError`] if the pixel buffer does not match the dimensions or
/// the file cannot be created, encoded or written.
pub fn write_png(path: impl AsRef<Path>, image: &RgbaImage) -> Result<(), PngError> {
    let mut writer = BufWriter::new(File::create(path)?);
    encode_png(&mut writer, image)?;
    writer.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_decodable_png() {
        let image = RgbaImage {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 0, 0, 255, 128],
        };
        let mut bytes = Vec::new();
        encode_png(&mut bytes, &image).unwrap();

        let decoder = ::png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (2, 1));
        assert_eq!(info.color_type, ::png::ColorType::Rgba);
        assert_eq!(&buf[..info.buffer_size()], &image.pixels[..]);
    }

    #[test]
    fn rejects_mismatched_buffers() {
        let image = RgbaImage {
            width: 2,
            height: 2,
            pixels: vec![0; 4],
        };
        assert!(matches!(
            encode_png(Vec::new(), &image),
            Err(PngError::InvalidImage {
                expected: 16,
                actual: 4
            })
        ));
    }
}
