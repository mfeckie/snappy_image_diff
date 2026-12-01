mod fit;
mod png;
mod regions;

use image::{imageops, DynamicImage, RgbaImage};
use image_compare::Algorithm;
use rustler::types::atom;
use rustler::{Binary, Encoder, Env, Error, NewBinary, NifMap, NifResult, Term};

rustler::atoms! {
    decode_error,
    different,
    dimension_mismatch,
    images_match,
    baseline_image_not_found,
    comparison_image_not_found,
    write_failure,
    too_large,
    encode_error,
    coverage,
    regions,
    x,
    y,
    width,
    height,
    changed_pixels,
    baseline_png,
    current_png,
}

#[rustler::nif(schedule = "DirtyCpu")]
pub fn diff<'a>(
    env: Env<'a>,
    before_path: &str,
    after_path: &str,
    output_path: &str,
) -> NifResult<Term<'a>> {
    let before = match image::open(before_path) {
        Ok(image) => image.to_rgb8(),
        Err(_) => return Ok((atom::error(), baseline_image_not_found()).encode(env)),
    };

    let after = match image::open(after_path) {
        Ok(image) => image.to_rgb8(),
        Err(_) => return Ok((atom::error(), comparison_image_not_found()).encode(env)),
    };

    match image_compare::rgb_similarity_structure(&Algorithm::RootMeanSquared, &before, &after) {
        Ok(result) => {
            if result.score == 1.0 {
                return Ok((atom::ok(), images_match()).encode(env));
            } else {
                let output_file = format!("{}.png", output_path);
                match result.image.to_color_map().save(&output_file) {
                    Ok(_) => {
                        return Ok(
                            (atom::error(), different(), result.score, output_file).encode(env)
                        )
                    }
                    Err(_) => return Ok((atom::error(), write_failure()).encode(env)),
                }
            }
        }
        Err(_) => return Ok((atom::error(), dimension_mismatch()).encode(env)),
    }
}

#[rustler::nif(schedule = "DirtyCpu")]
pub fn score<'a>(env: Env<'a>, before_path: &str, after_path: &str) -> NifResult<Term<'a>> {
    let before = match image::open(before_path) {
        Ok(image) => image.to_rgb8(),
        Err(_) => return Ok((atom::error(), baseline_image_not_found()).encode(env)),
    };

    let after = match image::open(after_path) {
        Ok(image) => image.to_rgb8(),
        Err(_) => return Ok((atom::error(), comparison_image_not_found()).encode(env)),
    };

    match image_compare::rgb_similarity_structure(&Algorithm::RootMeanSquared, &before, &after) {
        Ok(result) => {
            if result.score == 1.0 {
                return Ok((atom::ok(), images_match()).encode(env));
            } else {
                return Ok((atom::error(), different(), result.score).encode(env));
            }
        }
        Err(_) => return Ok((atom::error(), dimension_mismatch()).encode(env)),
    }
}

#[derive(NifMap)]
struct RegionOptions {
    threshold: u8,
    dilation: u32,
    merge_distance: u32,
    min_changed_pixels: u64,
    padding: u32,
    max_regions: usize,
    max_coverage: f64,
}

fn decode_failure<'a>(env: Env<'a>, error: png::DecodeError) -> Term<'a> {
    let reason = match error {
        png::DecodeError::TooLarge => too_large(),
        png::DecodeError::Invalid => decode_error(),
    };
    (atom::error(), reason).encode(env)
}

fn binary<'a>(env: Env<'a>, bytes: &[u8]) -> Term<'a> {
    let mut out = NewBinary::new(env, bytes.len());
    out.as_mut_slice().copy_from_slice(bytes);
    Binary::from(out).encode(env)
}

fn encode_png<'a>(env: Env<'a>, image: DynamicImage) -> NifResult<Term<'a>> {
    png::encode(&image)
        .map(|bytes| binary(env, &bytes))
        .map_err(|_| Error::Term(Box::new(encode_error())))
}

fn crop(image: &RgbaImage, bounds: &regions::Rect) -> DynamicImage {
    let view = imageops::crop_imm(image, bounds.x0, bounds.y0, bounds.width(), bounds.height());
    DynamicImage::ImageRgba8(view.to_image())
}

#[rustler::nif(schedule = "DirtyCpu")]
fn region_crops_nif<'a>(
    env: Env<'a>,
    baseline: Binary,
    current: Binary,
    options: RegionOptions,
) -> NifResult<Term<'a>> {
    let baseline = match png::decode_rgba(baseline.as_slice()) {
        Ok(image) => image,
        Err(error) => return Ok(decode_failure(env, error)),
    };
    let current = match png::decode_rgba(current.as_slice()) {
        Ok(image) => image,
        Err(error) => return Ok(decode_failure(env, error)),
    };

    let detection = match regions::detect(
        &baseline,
        &current,
        &regions::Options {
            threshold: options.threshold,
            dilation: options.dilation,
            merge_distance: options.merge_distance,
            min_changed_pixels: options.min_changed_pixels,
            max_regions: options.max_regions,
            max_coverage: options.max_coverage,
        },
    ) {
        Some(detection) => detection,
        None => return Ok((atom::error(), dimension_mismatch()).encode(env)),
    };

    let (image_width, image_height) = baseline.dimensions();
    let mut crops = Vec::with_capacity(detection.regions.len());
    for region in &detection.regions {
        let bounds = region
            .bounds
            .padded(options.padding, image_width, image_height);
        crops.push(
            Term::map_new(env)
                .map_put(x(), bounds.x0)?
                .map_put(y(), bounds.y0)?
                .map_put(width(), bounds.width())?
                .map_put(height(), bounds.height())?
                .map_put(changed_pixels(), region.changed_pixels)?
                .map_put(baseline_png(), encode_png(env, crop(&baseline, &bounds))?)?
                .map_put(current_png(), encode_png(env, crop(&current, &bounds))?)?,
        );
    }

    let result = Term::map_new(env)
        .map_put(coverage(), detection.coverage)?
        .map_put(regions(), crops)?;
    Ok((atom::ok(), result).encode(env))
}

#[rustler::nif(schedule = "DirtyCpu")]
fn fit_nif<'a>(env: Env<'a>, png_term: Term<'a>, max_edge: u32) -> NifResult<Term<'a>> {
    let bytes: Binary = png_term.decode()?;
    let (image_width, image_height) = match png::dimensions(bytes.as_slice()) {
        Ok(dimensions) => dimensions,
        Err(error) => return Ok(decode_failure(env, error)),
    };

    if fit::target_size(image_width, image_height, max_edge).is_none() {
        return Ok((atom::ok(), png_term).encode(env));
    }

    let image = match png::decode(bytes.as_slice()) {
        Ok(image) => image,
        Err(error) => return Ok(decode_failure(env, error)),
    };
    match fit::fit(&image, max_edge) {
        Some(resized) => Ok((atom::ok(), encode_png(env, resized)?).encode(env)),
        None => Ok((atom::ok(), png_term).encode(env)),
    }
}

rustler::init!("Elixir.SnappyImageDiff");
