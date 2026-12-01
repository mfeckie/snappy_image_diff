use image::imageops::FilterType;
use image::DynamicImage;

/// Target size with the long edge at most `max_edge`, preserving aspect ratio.
/// `None` when the image already fits.
pub fn target_size(width: u32, height: u32, max_edge: u32) -> Option<(u32, u32)> {
    let long = width.max(height);
    if long <= max_edge {
        return None;
    }

    let scale = f64::from(max_edge) / f64::from(long);
    let scaled = |edge: u32| ((f64::from(edge) * scale).round() as u32).clamp(1, max_edge);
    Some((scaled(width), scaled(height)))
}

/// Lanczos3 keeps small text legible after heavy downscaling, which is the
/// point of handing these images to a model.
pub fn fit(image: &DynamicImage, max_edge: u32) -> Option<DynamicImage> {
    let (width, height) = target_size(image.width(), image.height(), max_edge)?;
    Some(image.resize_exact(width, height, FilterType::Lanczos3))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let resized = fit(&DynamicImage::new_rgba8(400, 100), 200).unwrap();
        assert_eq!((resized.width(), resized.height()), (200, 50));
    }
}
