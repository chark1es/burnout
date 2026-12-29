use base64::{Engine, engine::general_purpose::STANDARD};
use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder,
};
use std::io::Cursor;

const MAX: usize = 2 * 1024 * 1024;

pub fn sanitize(data: &str) -> Option<String> {
    let (prefix, encoded) = data.split_once(',')?;
    let format = match prefix {
        "data:image/jpeg;base64" => ImageFormat::Jpeg,
        "data:image/png;base64" => ImageFormat::Png,
        "data:image/webp;base64" => ImageFormat::WebP,
        _ => return None,
    };
    if encoded.len() > MAX.div_ceil(3) * 4 {
        return None;
    }
    let raw = STANDARD.decode(encoded).ok()?;
    if raw.len() > MAX || image::guess_format(&raw).ok()? != format {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(raw), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0
        || h == 0
        || u64::from(w) * u64::from(h) > 16_000_000
        || decoder.total_bytes() > 64 * 1024 * 1024
    {
        return None;
    }
    let orientation = decoder.orientation().ok()?;
    let mut pixels = DynamicImage::from_decoder(decoder).ok()?;
    pixels.apply_orientation(orientation);
    // Fresh RGB pixels only. No EXIF, embedded thumbnails or other metadata.
    // Flatten transparency before resizing so invisible RGB data is never sent.
    let mut pixels = pixels.into_rgba8();
    for pixel in pixels.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel.0[..3] {
            *channel = ((u16::from(*channel) * alpha + 255 * (255 - alpha)) / 255) as u8;
        }
        pixel[3] = 255;
    }
    let pixels = DynamicImage::ImageRgba8(pixels);
    let rgb = if w.max(h) > 1280 {
        pixels.thumbnail(1280, 1280)
    } else {
        pixels
    }
    .into_rgb8();
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 82)
        .encode_image(&rgb)
        .ok()?;
    (jpeg.len() <= MAX).then(|| format!("data:image/jpeg;base64,{}", STANDARD.encode(jpeg)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_real_images_and_drops_trailing_metadata() {
        let pixels = DynamicImage::new_rgb8(12, 9);
        for (kind, mime) in [
            (ImageFormat::Jpeg, "jpeg"),
            (ImageFormat::Png, "png"),
            (ImageFormat::WebP, "webp"),
        ] {
            let mut bytes = Cursor::new(Vec::new());
            pixels.write_to(&mut bytes, kind).unwrap();
            let mut raw = bytes.into_inner();
            let marker = b"GPS-private-location";
            raw.extend_from_slice(marker);
            let data = format!("data:image/{mime};base64,{}", STANDARD.encode(raw));
            let cleaned = sanitize(&data).unwrap();
            let bytes = STANDARD
                .decode(cleaned.strip_prefix("data:image/jpeg;base64,").unwrap())
                .unwrap();
            assert!(!bytes.windows(marker.len()).any(|b| b == marker));
            assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 12);
            assert!(
                sanitize(&data.replace(mime, if mime == "png" { "jpeg" } else { "png" })).is_none()
            );
        }
        assert!(sanitize("https://example.invalid/image.jpg").is_none());
        assert!(
            sanitize(&format!(
                "data:image/png;base64,{}",
                STANDARD.encode(vec![0; MAX + 1])
            ))
            .is_none()
        );
    }
}
