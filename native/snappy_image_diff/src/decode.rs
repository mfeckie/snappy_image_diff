use std::io::Cursor;

use image::{DynamicImage, ImageFormat, ImageReader, RgbaImage};

/// Caller-supplied images are rejected above this before any pixel buffer is allocated.
pub const MAX_PIXELS: u64 = 50_000_000;

const SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    TooLarge,
    Invalid,
}

/// Read from IHDR directly: the decoder reads ahead to the first IDAT before
/// reporting dimensions, so a header-only PNG would fail as invalid rather than too large.
pub fn dimensions(bytes: &[u8]) -> Result<(u32, u32), Error> {
    if bytes.len() < 24 || bytes[..8] != SIGNATURE || &bytes[12..16] != b"IHDR" {
        return Err(Error::Invalid);
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());

    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(Error::TooLarge);
    }
    Ok((width, height))
}

pub fn png(bytes: &[u8]) -> Result<DynamicImage, Error> {
    dimensions(bytes)?;
    ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png)
        .decode()
        .map_err(|_| Error::Invalid)
}

pub fn rgba(bytes: &[u8]) -> Result<RgbaImage, Error> {
    png(bytes).map(DynamicImage::into_rgba8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        DynamicImage::new_rgba8(width, height)
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .unwrap();
        bytes
    }

    fn with_header_dimensions(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = encoded(1, 1);
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        let crc = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        bytes
    }

    fn crc32(data: &[u8]) -> u32 {
        !data.iter().fold(0xFFFF_FFFF, |crc, &byte| {
            (0..8).fold(crc ^ u32::from(byte), |crc, _| {
                if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                }
            })
        })
    }

    #[test]
    fn decodes_a_png() {
        let image = png(&encoded(3, 2)).unwrap();
        assert_eq!((image.width(), image.height()), (3, 2));
    }

    #[test]
    fn rejects_oversized_header_before_decoding() {
        let bytes = with_header_dimensions(100_000, 100_000);
        assert_eq!(dimensions(&bytes), Err(Error::TooLarge));
        assert_eq!(png(&bytes).unwrap_err(), Error::TooLarge);
    }

    #[test]
    fn rejects_oversized_header_without_pixel_data() {
        let mut bytes = with_header_dimensions(100_000, 100_000);
        bytes.truncate(33);
        assert_eq!(png(&bytes).unwrap_err(), Error::TooLarge);
    }

    #[test]
    fn accepts_header_at_the_cap() {
        let bytes = with_header_dimensions(10_000, 5_000);
        assert_eq!(dimensions(&bytes), Ok((10_000, 5_000)));
    }

    #[test]
    fn rejects_non_png_bytes() {
        assert_eq!(dimensions(b"not a png").unwrap_err(), Error::Invalid);
        assert_eq!(png(b"").unwrap_err(), Error::Invalid);
    }
}
