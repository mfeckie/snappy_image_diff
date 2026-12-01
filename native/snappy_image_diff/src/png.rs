use std::io::Cursor;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{DynamicImage, ImageEncoder, ImageFormat, ImageReader, RgbaImage};

/// Upper bound on decoded image area. These NIFs run on web nodes against
/// caller-supplied bytes, so the cap is checked from the PNG header before
/// any pixel buffer is allocated. 50 MP covers a 1920px-wide page about
/// 26,000px tall; at 16-bit RGBA that is ~400 MB, inside the image crate's
/// default 512 MiB allocation limit.
pub const MAX_PIXELS: u64 = 50_000_000;

#[derive(Debug, PartialEq, Eq)]
pub enum DecodeError {
    TooLarge,
    Invalid,
}

const SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// Reads dimensions straight from IHDR, which the PNG spec requires to be the
/// first chunk, rather than asking the decoder: the decoder reads ahead to the
/// first IDAT before reporting dimensions, so a header-only PNG claiming a huge
/// size would surface as a decode error instead of being rejected as too large.
pub fn dimensions(bytes: &[u8]) -> Result<(u32, u32), DecodeError> {
    if bytes.len() < 24 || bytes[..8] != SIGNATURE || &bytes[12..16] != b"IHDR" {
        return Err(DecodeError::Invalid);
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());

    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(DecodeError::TooLarge);
    }

    Ok((width, height))
}

pub fn decode(bytes: &[u8]) -> Result<DynamicImage, DecodeError> {
    dimensions(bytes)?;

    ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png)
        .decode()
        .map_err(|_| DecodeError::Invalid)
}

pub fn decode_rgba(bytes: &[u8]) -> Result<RgbaImage, DecodeError> {
    decode(bytes).map(DynamicImage::into_rgba8)
}

/// Output is produced per request for immediate delivery, so encode speed
/// matters more than the last few percent of file size.
pub fn encode(image: &DynamicImage) -> Result<Vec<u8>, image::ImageError> {
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive).write_image(
        image.as_bytes(),
        image.width(),
        image.height(),
        image.color().into(),
    )?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_with_header_dimensions(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = encode(&DynamicImage::new_rgba8(1, 1)).unwrap();
        // IHDR data starts after the 8-byte signature, 4-byte length and 4-byte type.
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        let crc = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        bytes
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }

    #[test]
    fn round_trips_a_png() {
        let image = DynamicImage::new_rgba8(3, 2);
        let decoded = decode(&encode(&image).unwrap()).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (3, 2));
    }

    #[test]
    fn rejects_oversized_header_before_decoding() {
        let bytes = png_with_header_dimensions(100_000, 100_000);
        assert_eq!(dimensions(&bytes), Err(DecodeError::TooLarge));
        assert_eq!(decode(&bytes).unwrap_err(), DecodeError::TooLarge);
    }

    #[test]
    fn accepts_header_at_the_cap() {
        let bytes = png_with_header_dimensions(10_000, 5_000);
        assert_eq!(dimensions(&bytes), Ok((10_000, 5_000)));
    }

    #[test]
    fn rejects_oversized_header_without_pixel_data() {
        let mut bytes = png_with_header_dimensions(100_000, 100_000);
        bytes.truncate(33);
        assert_eq!(decode(&bytes).unwrap_err(), DecodeError::TooLarge);
    }

    #[test]
    fn rejects_non_png_bytes() {
        assert_eq!(dimensions(b"not a png").unwrap_err(), DecodeError::Invalid);
        assert_eq!(decode(b"").unwrap_err(), DecodeError::Invalid);
    }
}
