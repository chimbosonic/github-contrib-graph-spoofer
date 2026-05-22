use std::path::Path;

use anyhow::{Context, Result};
use image::{GenericImageView, imageops::FilterType};

use crate::grid::{Grid, ROWS};

/// Load an image, resize to 7 rows preserving aspect, and quantize pixel
/// brightness to grid intensities 0..=4. Dark pixels become lit cells (the
/// natural "dark ink on white paper" mapping). To produce a negative graph,
/// invert the final placed grid instead via `Grid::invert`.
pub fn render_image(path: &Path) -> Result<Grid> {
    let img = image::open(path).with_context(|| format!("opening image {}", path.display()))?;
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        anyhow::bail!("image {} has zero dimension", path.display());
    }

    // Scale to height = 7, preserving aspect; width derived.
    let new_h = u32::try_from(ROWS).unwrap_or(7);
    let scaled = (u64::from(w) * u64::from(new_h)).div_ceil(u64::from(h));
    let new_w = u32::try_from(scaled).unwrap_or(u32::MAX).max(1);

    let resized = img
        .grayscale()
        .resize_exact(new_w, new_h, FilterType::Lanczos3);
    let luma = resized.to_luma8();

    let weeks = new_w as usize;
    let mut g = Grid::new(weeks);
    for (x, y, px) in luma.enumerate_pixels() {
        // Dark pixels (low luma) -> high intensity.
        let inverted = 255 - px.0[0];
        g.set(y as usize, x as usize, quantize(inverted));
    }
    Ok(g)
}

fn quantize(v: u8) -> u8 {
    match v {
        0..=31 => 0,
        32..=95 => 1,
        96..=159 => 2,
        160..=223 => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Luma};
    use tempfile::tempdir;

    fn save_png(buf: &ImageBuffer<Luma<u8>, Vec<u8>>) -> tempfile::TempDir {
        let dir = tempdir().unwrap();
        let path = dir.path().join("img.png");
        buf.save(&path).unwrap();
        dir
    }

    #[test]
    fn solid_black_quantizes_to_max() {
        let buf: ImageBuffer<Luma<u8>, Vec<u8>> = ImageBuffer::from_pixel(10, 7, Luma([0]));
        let dir = save_png(&buf);
        let g = render_image(&dir.path().join("img.png")).unwrap();
        assert_eq!(g.weeks, 10);
        for row in 0..ROWS {
            for col in 0..10 {
                assert_eq!(g.get(row, col), 4, "black should be max intensity");
            }
        }
    }

    #[test]
    fn solid_white_quantizes_to_zero() {
        let buf: ImageBuffer<Luma<u8>, Vec<u8>> = ImageBuffer::from_pixel(10, 7, Luma([255]));
        let dir = save_png(&buf);
        let g = render_image(&dir.path().join("img.png")).unwrap();
        for row in 0..ROWS {
            for col in 0..10 {
                assert_eq!(g.get(row, col), 0, "white should be zero intensity");
            }
        }
    }

    #[test]
    fn horizontal_gradient_is_monotonic() {
        // Generate a 50-wide gradient running 255 -> 0 left to right.
        // Dark = lit, so col 0 should be 0 and col 49 should be 4.
        let mut buf: ImageBuffer<Luma<u8>, Vec<u8>> = ImageBuffer::new(50, 7);
        for y in 0..7 {
            for x in 0..50u32 {
                let scaled = u8::try_from((x * 255) / 49).unwrap_or(255);
                let v = 255u8 - scaled;
                buf.put_pixel(x, y, Luma([v]));
            }
        }
        let dir = save_png(&buf);
        let g = render_image(&dir.path().join("img.png")).unwrap();
        assert_eq!(g.get(3, 0), 0, "leftmost should be 0");
        assert_eq!(g.get(3, g.weeks - 1), 4, "rightmost should be 4");
        let mut prev = 0u8;
        for col in 0..g.weeks {
            let v = g.get(3, col);
            assert!(v >= prev, "non-monotonic at col {col}: {prev} -> {v}");
            prev = v;
        }
    }

    #[test]
    fn quantize_buckets() {
        assert_eq!(quantize(0), 0);
        assert_eq!(quantize(31), 0);
        assert_eq!(quantize(32), 1);
        assert_eq!(quantize(95), 1);
        assert_eq!(quantize(96), 2);
        assert_eq!(quantize(159), 2);
        assert_eq!(quantize(160), 3);
        assert_eq!(quantize(223), 3);
        assert_eq!(quantize(224), 4);
        assert_eq!(quantize(255), 4);
    }
}
