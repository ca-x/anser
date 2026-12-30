use nsh_core::prelude::*;

/// Local QR recognition for the mobile sign-in camera. Never uploads photos.
#[module]
pub(crate) struct PairingQr;

#[module]
impl PairingQr {
    /// Returns a single QR payload, or an empty string for ambiguous or unreadable images.
    pub async fn decode(bytes: Vec<u8>) -> String {
        #[cfg(any(test, target_os = "android", target_os = "ios"))]
        return decode_photo(&bytes).unwrap_or_default();
        #[cfg(not(any(test, target_os = "android", target_os = "ios")))]
        {
            let _ = bytes;
            String::new()
        }
    }
}

#[cfg(any(test, target_os = "android", target_os = "ios"))]
fn decode_photo(bytes: &[u8]) -> Option<String> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1600);
    limits.max_image_height = Some(1600);
    reader.limits(limits);
    let gray = reader.decode().ok()?.into_luma8();
    let mut scanner = quircs::Quirc::default();
    let mut codes = scanner
        .identify(gray.width() as usize, gray.height() as usize, &gray)
        .flatten()
        .filter_map(|code| code.decode().ok());
    let first = codes.next()?;
    if codes.next().is_some() {
        return None;
    }
    String::from_utf8(first.payload).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GrayImage, Luma, codecs::jpeg::JpegEncoder};

    fn jpeg(img: &GrayImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        JpegEncoder::new(&mut bytes).encode_image(img).unwrap();
        bytes
    }

    #[test]
    fn recognizes_one_pairing_photo_only() {
        let link = format!(
            "anser://connect?server=https%3A%2F%2Fanser.example.org&code={}",
            "a".repeat(43)
        );
        let qr = qrcode::QrCode::new(&link)
            .unwrap()
            .render::<Luma<u8>>()
            .module_dimensions(8, 8)
            .build();
        assert_eq!(decode_photo(&jpeg(&qr)), Some(link));
        let mut both = GrayImage::new(qr.width() * 2, qr.height());
        image::imageops::replace(&mut both, &qr, 0, 0);
        image::imageops::replace(&mut both, &qr, qr.width().into(), 0);
        assert_eq!(decode_photo(&jpeg(&both)), None);
        assert_eq!(decode_photo(b"invalid"), None);
    }
}
