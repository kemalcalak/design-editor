//! WebP files, written with the `image` crate: the Skia binaries this
//! project links are built without a WebP encoder. Its encoder is lossless,
//! so there is no quality to choose.

use image::codecs::webp::WebPEncoder;

use crate::ExportError;

/// The longest side a WebP file can have. The lossless bit stream would take
/// one pixel more, which the format's reference library does not write.
pub(crate) const MAX_SIDE_PX: i64 = 16_383;

const ENCODE_FAILED: ExportError = ExportError::Encode { format: "WEBP" };

pub(crate) fn encode(image: &skia_safe::Image) -> Result<Vec<u8>, ExportError> {
    let (width, height) = (image.width(), image.height());
    // The surface holds premultiplied pixels in the platform's channel order;
    // a file holds plain RGBA. Skia converts while it copies.
    let info = skia_safe::ImageInfo::new(
        (width, height),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    // Rows without padding, as the encoder wants them.
    let row_bytes = info.min_row_bytes();
    let mut pixels = vec![0; info.compute_min_byte_size()];
    let hint = skia_safe::image::CachingHint::Disallow;
    if !image.read_pixels(&info, &mut pixels, row_bytes, (0, 0), hint) {
        return Err(ENCODE_FAILED);
    }
    let mut file = Vec::new();
    WebPEncoder::new_lossless(&mut file)
        .encode(
            &pixels,
            width.unsigned_abs(),
            height.unsigned_abs(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| ENCODE_FAILED)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use crate::test_support::{filled_rect, scene_with};
    use crate::{render_node_raster_bytes, ExportError, RasterFormat};
    use de_editor_ui::Color;

    fn color(r: u8, g: u8, b: u8, a: f32) -> Color {
        let part = |v: u8| f32::from(v) / 255.0;
        Color {
            r: part(r),
            g: part(g),
            b: part(b),
            a,
        }
    }

    /// An odd width, so a padded row would shear the picture.
    #[test]
    fn a_webp_keeps_size_colors_and_transparency() {
        let mut frame = filled_rect("f", 0.0, 0.0, 61.0, 40.0, color(0, 0, 0, 0.0));
        frame.children = vec![
            filled_rect("solid", 0.0, 0.0, 20.0, 40.0, color(200, 100, 50, 1.0)),
            filled_rect("half", 20.0, 0.0, 20.0, 40.0, color(200, 100, 50, 0.5)),
        ];
        let scene = scene_with(vec![frame]);

        let file = render_node_raster_bytes(&scene, "f", RasterFormat::Webp, 1.0).expect("webp");

        assert!(file.starts_with(b"RIFF") && &file[8..12] == b"WEBP");
        let image = image::load_from_memory_with_format(&file, image::ImageFormat::WebP)
            .expect("decodes")
            .to_rgba8();
        assert_eq!(image.dimensions(), (61, 40));
        for y in [2, 37] {
            assert_eq!(image.get_pixel(10, y).0, [200, 100, 50, 255]);
            let half = image.get_pixel(30, y).0;
            // Eight-bit premultiplied storage rounds by one step at most
            // twice here, far from the halved color it would be unconverted.
            for (got, want) in half.into_iter().zip([200u8, 100, 50, 128]) {
                assert!(got.abs_diff(want) <= 2, "{half:?}");
            }
            assert_eq!(image.get_pixel(50, y).0[3], 0);
        }
    }

    #[test]
    fn a_side_over_the_webp_limit_is_refused_by_name() {
        let scene = scene_with(vec![
            filled_rect("fits", 0.0, 0.0, 16_383.0, 2.0, color(1, 2, 3, 1.0)),
            filled_rect("wide", 0.0, 10.0, 16_384.0, 2.0, color(1, 2, 3, 1.0)),
            filled_rect("tall", 0.0, 20.0, 2.0, 16_384.0, color(1, 2, 3, 1.0)),
        ]);
        let render = |id: &str, format| render_node_raster_bytes(&scene, id, format, 1.0);

        let file = render("fits", RasterFormat::Webp).expect("at the limit");
        let image = image::load_from_memory(&file).expect("decodes");
        assert_eq!((image.width(), image.height()), (16_383, 2));
        for id in ["wide", "tall"] {
            let error = render(id, RasterFormat::Webp).expect_err("over the limit");
            assert!(
                matches!(error, ExportError::WebpTooLarge { .. }),
                "{error:?}"
            );
            let message = error.to_string();
            assert!(message.contains("16384"), "{message}");
            assert!(message.contains("16383 px per side"), "{message}");
            render(id, RasterFormat::Png).expect("PNG allows it");
        }
    }
}
