mod decode;
mod fit;
mod regions;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{imageops, DynamicImage, ImageEncoder, RgbaImage};
use image_compare::Algorithm;
use rustler::types::atom::{self, Atom};
use rustler::{Binary, Encoder, Env, NewBinary, NifMap, NifResult, Term};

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
    enlarge_below: u32,
    enlarge_to: u32,
}

impl From<&RegionOptions> for regions::Options {
    fn from(options: &RegionOptions) -> Self {
        regions::Options {
            threshold: options.threshold,
            dilation: options.dilation,
            merge_distance: options.merge_distance,
            min_changed_pixels: options.min_changed_pixels,
            max_regions: options.max_regions,
            max_coverage: options.max_coverage,
        }
    }
}

#[derive(NifMap)]
struct Crop<'a> {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    changed_pixels: u64,
    max_delta: u8,
    scale: u32,
    baseline_png: Binary<'a>,
    current_png: Binary<'a>,
}

#[derive(NifMap)]
struct Regions<'a> {
    coverage: f64,
    regions: Vec<Crop<'a>>,
}

impl From<decode::Error> for Atom {
    fn from(error: decode::Error) -> Atom {
        match error {
            decode::Error::TooLarge => too_large(),
            decode::Error::Invalid => decode_error(),
        }
    }
}

impl From<regions::DimensionMismatch> for Atom {
    fn from(_: regions::DimensionMismatch) -> Atom {
        dimension_mismatch()
    }
}

fn reply<'a>(env: Env<'a>, result: Result<impl Encoder, Atom>) -> NifResult<Term<'a>> {
    Ok(match result {
        Ok(value) => (atom::ok(), value).encode(env),
        Err(reason) => (atom::error(), reason).encode(env),
    })
}

/// Encode speed matters more than size: output is built per request.
fn encode_png<'a>(env: Env<'a>, image: &DynamicImage) -> Result<Binary<'a>, Atom> {
    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            image.as_bytes(),
            image.width(),
            image.height(),
            image.color().into(),
        )
        .map_err(|_| encode_error())?;

    let mut binary = NewBinary::new(env, bytes.len());
    binary.as_mut_slice().copy_from_slice(&bytes);
    Ok(binary.into())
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
    reply(env, region_crops(env, &baseline, &current, &options))
}

fn region_crops<'a>(
    env: Env<'a>,
    baseline: &[u8],
    current: &[u8],
    options: &RegionOptions,
) -> Result<Regions<'a>, Atom> {
    let baseline = decode::rgba(baseline)?;
    let current = decode::rgba(current)?;
    let detection = regions::detect(&baseline, &current, &options.into())?;

    let (width, height) = baseline.dimensions();
    let regions = detection
        .regions
        .iter()
        .map(|region| {
            let bounds = region.bounds.padded(options.padding, width, height);
            let scale = fit::enlarge_factor(
                bounds.width(),
                bounds.height(),
                options.enlarge_below,
                options.enlarge_to,
            );
            let render = |image: &RgbaImage| match scale {
                1 => encode_png(env, &crop(image, &bounds)),
                _ => encode_png(env, &fit::enlarge(&crop(image, &bounds), scale)),
            };
            Ok(Crop {
                x: bounds.x0,
                y: bounds.y0,
                width: bounds.width(),
                height: bounds.height(),
                changed_pixels: region.changed_pixels,
                max_delta: regions::max_delta(&baseline, &current, &region.bounds),
                scale,
                baseline_png: render(&baseline)?,
                current_png: render(&current)?,
            })
        })
        .collect::<Result<_, Atom>>()?;

    Ok(Regions {
        coverage: detection.coverage,
        regions,
    })
}

#[rustler::nif(schedule = "DirtyCpu")]
fn fit_nif<'a>(env: Env<'a>, png: Binary<'a>, max_edge: u32) -> NifResult<Term<'a>> {
    reply(env, fit(env, png, max_edge))
}

fn fit<'a>(env: Env<'a>, png: Binary<'a>, max_edge: u32) -> Result<Binary<'a>, Atom> {
    let (width, height) = decode::dimensions(&png)?;
    match fit::target_size(width, height, max_edge) {
        None => Ok(png),
        Some(size) => encode_png(env, &fit::resize(&decode::png(&png)?, size)),
    }
}

rustler::init!("Elixir.SnappyImageDiff");
