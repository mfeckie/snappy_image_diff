use image::imageops::FilterType;
use image::DynamicImage;

/// Size with the long edge at most `max_edge`, preserving aspect ratio; `None`
/// when the image already fits.
pub fn target_size(width: u32, height: u32, max_edge: u32) -> Option<(u32, u32)> {
    let long = width.max(height);
    if long <= max_edge {
        return None;
    }

    let scale = f64::from(max_edge) / f64::from(long);
    let scaled = |edge: u32| ((f64::from(edge) * scale).round() as u32).clamp(1, max_edge);
    Some((scaled(width), scaled(height)))
}

/// Lanczos3 keeps small text legible after heavy downscaling.
pub fn resize(image: &DynamicImage, (width, height): (u32, u32)) -> DynamicImage {
    image.resize_exact(width, height, FilterType::Lanczos3)
}

/// Enlarging stops here so a degenerate sliver cannot blow up the response.
const MAX_ENLARGE: u32 = 8;

/// Integer factor that brings the long edge up to about `target` when it is
/// shorter than `below`; 1 means leave the image alone. `below` of 0 disables
/// enlarging.
pub fn enlarge_factor(width: u32, height: u32, below: u32, target: u32) -> u32 {
    let long = width.max(height).max(1);
    if long >= below {
        return 1;
    }
    (target / long).clamp(2, MAX_ENLARGE)
}

/// Nearest-neighbour keeps every source pixel a crisp block, so one-pixel
/// borders and colour shifts stay visible instead of being smoothed away.
pub fn enlarge(image: &DynamicImage, factor: u32) -> DynamicImage {
    image.resize_exact(
        image.width() * factor,
        image.height() * factor,
        FilterType::Nearest,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn enlarge_factor_targets_the_long_edge() {
        assert_eq!(enlarge_factor(52, 52, 128, 256), 4);
        assert_eq!(enlarge_factor(68, 40, 128, 256), 3);
        assert_eq!(enlarge_factor(100, 10, 128, 256), 2);
    }

    #[test]
    fn enlarge_factor_is_at_least_two_and_capped() {
        assert_eq!(enlarge_factor(127, 127, 128, 200), 2);
        assert_eq!(enlarge_factor(3, 3, 128, 256), MAX_ENLARGE);
        assert_eq!(enlarge_factor(0, 0, 128, 256), MAX_ENLARGE);
    }

    #[test]
    fn enlarge_factor_leaves_large_images_and_disabled_option_alone() {
        assert_eq!(enlarge_factor(128, 10, 128, 256), 1);
        assert_eq!(enlarge_factor(10, 10, 0, 256), 1);
    }

    #[test]
    fn enlarge_repeats_pixels_without_blending() {
        let mut image = RgbaImage::from_pixel(2, 1, Rgba([0, 0, 0, 255]));
        image.put_pixel(1, 0, Rgba([255, 255, 255, 255]));

        let enlarged = enlarge(&DynamicImage::ImageRgba8(image), 3).into_rgba8();
        assert_eq!(enlarged.dimensions(), (6, 3));
        for y in 0..3 {
            for x in 0..6 {
                let expected = if x < 3 { 0 } else { 255 };
                assert_eq!(
                    enlarged.get_pixel(x, y).0,
                    [expected, expected, expected, 255]
                );
            }
        }
    }

    #[test]
    fn leaves_images_within_bounds_alone() {
        assert_eq!(target_size(1568, 800, 1568), None);
        assert_eq!(target_size(10, 10, 1568), None);
    }

    #[test]
    fn scales_portrait_by_height() {
        assert_eq!(target_size(1280, 4200, 1568), Some((478, 1568)));
    }

    #[test]
    fn scales_landscape_by_width() {
        assert_eq!(target_size(3000, 1000, 1500), Some((1500, 500)));
    }

    #[test]
    fn never_collapses_an_edge_to_zero() {
        assert_eq!(target_size(10_000, 1, 100), Some((100, 1)));
    }

    #[test]
    fn resizes_pixels() {
        let resized = resize(&DynamicImage::new_rgba8(400, 100), (200, 50));
        assert_eq!((resized.width(), resized.height()), (200, 50));
    }
}
