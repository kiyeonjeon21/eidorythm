//! Per-channel comparison of two rendered images.

use std::fmt;

use crate::renderer::RgbaImage;

/// How far apart two images are, channel by channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiffStats {
    /// The largest absolute difference of any single channel of any pixel.
    pub max_channel_diff: u8,
    /// The mean absolute difference over every channel (R, G, B and A) of
    /// every pixel.
    pub mean_channel_diff: f64,
}

/// An error from comparing images.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiffError {
    /// The images have different dimensions.
    SizeMismatch {
        /// Size of the first image as `(width, height)`.
        left: (u32, u32),
        /// Size of the second image as `(width, height)`.
        right: (u32, u32),
    },
    /// An image's pixel buffer does not match its dimensions.
    InvalidImage,
}

impl fmt::Display for DiffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SizeMismatch { left, right } => write!(
                f,
                "cannot compare a {}x{} image with a {}x{} image",
                left.0, left.1, right.0, right.1
            ),
            Self::InvalidImage => f.write_str("image buffer does not match its dimensions"),
        }
    }
}

impl std::error::Error for DiffError {}

/// Compares two images of the same size channel by channel.
///
/// # Errors
///
/// Returns [`DiffError::SizeMismatch`] for images of different sizes and
/// [`DiffError::InvalidImage`] when a buffer does not match its dimensions.
pub fn image_diff(left: &RgbaImage, right: &RgbaImage) -> Result<DiffStats, DiffError> {
    if (left.width, left.height) != (right.width, right.height) {
        return Err(DiffError::SizeMismatch {
            left: (left.width, left.height),
            right: (right.width, right.height),
        });
    }
    let expected = usize::try_from(u64::from(left.width) * u64::from(left.height) * 4)
        .map_err(|_| DiffError::InvalidImage)?;
    if left.pixels.len() != expected || right.pixels.len() != expected {
        return Err(DiffError::InvalidImage);
    }
    let mut max = 0_u8;
    let mut sum = 0_u64;
    for (a, b) in left.pixels.iter().zip(&right.pixels) {
        let d = a.abs_diff(*b);
        max = max.max(d);
        sum += u64::from(d);
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "the mean is a report value; byte counts below 2^53 convert exactly"
    )]
    let mean = if expected == 0 {
        0.0
    } else {
        sum as f64 / expected as f64
    };
    Ok(DiffStats {
        max_channel_diff: max,
        mean_channel_diff: mean,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(pixels: Vec<u8>) -> RgbaImage {
        RgbaImage {
            width: 2,
            height: 1,
            pixels,
        }
    }

    #[test]
    fn identical_images_have_zero_diff() {
        let a = image(vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let stats = image_diff(&a, &a.clone()).unwrap();
        assert_eq!(stats.max_channel_diff, 0);
        assert!(stats.mean_channel_diff.abs() < f64::EPSILON);
    }

    #[test]
    fn diff_reports_max_and_mean() {
        let a = image(vec![0, 0, 0, 255, 10, 10, 10, 255]);
        let b = image(vec![0, 0, 8, 255, 10, 2, 10, 255]);
        let stats = image_diff(&a, &b).unwrap();
        assert_eq!(stats.max_channel_diff, 8);
        assert!((stats.mean_channel_diff - 2.0).abs() < f64::EPSILON);
        // Symmetric.
        assert_eq!(image_diff(&b, &a).unwrap(), stats);
    }

    #[test]
    fn diff_rejects_mismatched_images() {
        let a = image(vec![0; 8]);
        let tall = RgbaImage {
            width: 1,
            height: 2,
            pixels: vec![0; 8],
        };
        assert_eq!(
            image_diff(&a, &tall),
            Err(DiffError::SizeMismatch {
                left: (2, 1),
                right: (1, 2)
            })
        );
        assert_eq!(
            image_diff(&a, &image(vec![0; 7])),
            Err(DiffError::InvalidImage)
        );
    }
}
