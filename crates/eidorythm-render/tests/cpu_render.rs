//! The probe scene rendered on the CPU backend. These tests need no GPU.

use std::collections::HashSet;

use eidorythm_render::probe::{
    BACKGROUND, CLIPPED_COLOR, ELLIPSE_COLOR, OVERLAP_A_COLOR, OVERLAP_B_COLOR, ROUNDED_RECT_COLOR,
};
use eidorythm_render::{
    BackendKind, Color, CpuRenderer, ProbeScene, Rect, Renderer, RgbaImage, image_diff, probe_scene,
};

fn render(width: u32, height: u32) -> (ProbeScene, RgbaImage) {
    let scene = probe_scene(width, height).unwrap();
    let image = CpuRenderer::new()
        .render(&scene.list, width, height)
        .unwrap();
    (scene, image)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "test points lie inside the canvas"
)]
fn at(image: &RgbaImage, (x, y): (f64, f64)) -> [u8; 4] {
    image.pixel(x as u32, y as u32).unwrap()
}

fn close(actual: [u8; 4], expected: [u8; 4], tolerance: u8) -> bool {
    actual
        .iter()
        .zip(expected)
        .all(|(a, e)| a.abs_diff(e) <= tolerance)
}

/// Straight-alpha source-over of `top` onto an opaque `bottom`.
fn over(top: Color, bottom: [u8; 4]) -> [u8; 4] {
    let a = u32::from(top.a);
    let mix = |t: u8, b: u8| {
        let value = (u32::from(t) * a + u32::from(b) * (255 - a) + 127) / 255;
        u8::try_from(value).unwrap()
    };
    [
        mix(top.r, bottom[0]),
        mix(top.g, bottom[1]),
        mix(top.b, bottom[2]),
        255,
    ]
}

#[test]
fn cpu_backend_identifies_itself() {
    let backend = CpuRenderer::new().backend();
    assert_eq!(backend.name, "vello_cpu");
    assert_eq!(backend.kind, BackendKind::Cpu);
}

#[test]
fn cpu_probe_renders_requested_size_and_is_not_blank() {
    for (width, height) in [(800, 600), (320, 240)] {
        let (scene, image) = render(width, height);
        assert_eq!((image.width, image.height), (width, height));
        assert_eq!(image.pixels.len(), (width * height * 4) as usize);

        let colors: HashSet<[u8; 4]> = image
            .pixels
            .chunks_exact(4)
            .map(|p| [p[0], p[1], p[2], p[3]])
            .collect();
        assert!(
            colors.len() > 10,
            "{width}x{height}: only {} colors",
            colors.len()
        );
        assert!(
            image.pixels.chunks_exact(4).all(|p| p[3] == 255),
            "{width}x{height}: the opaque background covers every pixel"
        );
        assert_eq!(image.pixel(0, 0), Some(BACKGROUND.to_array()));

        let r = scene.regions;
        assert!(close(
            at(&image, r.rounded_rect.center()),
            ROUNDED_RECT_COLOR.to_array(),
            1
        ));
        assert!(close(
            at(&image, r.ellipse.center()),
            ELLIPSE_COLOR.to_array(),
            1
        ));
    }
}

#[test]
fn cpu_probe_text_region_contains_text_pixels() {
    for (width, height) in [(800, 600), (320, 240)] {
        let (scene, image) = render(width, height);
        let text = scene.regions.text;
        assert!(text.width > 0.0 && text.height > 0.0);
        let (mut ink, mut area) = (0_usize, 0_usize);
        for y in pixel_span(text.y, text.bottom(), height) {
            for x in pixel_span(text.x, text.right(), width) {
                area += 1;
                if image.pixel(x, y) != Some(BACKGROUND.to_array()) {
                    ink += 1;
                }
            }
        }
        assert!(
            ink * 20 > area,
            "{width}x{height}: {ink} of {area} text-box pixels differ from the background"
        );
        // The ink stays inside the text box: the band just below it is blank.
        let below = pixel_span(text.bottom() + 2.0, text.bottom() + 6.0, height);
        for y in below {
            for x in pixel_span(text.x, text.right(), width) {
                assert_eq!(image.pixel(x, y), Some(BACKGROUND.to_array()), "({x}, {y})");
            }
        }
    }
}

#[test]
fn cpu_probe_blends_semi_transparent_overlap() {
    let (scene, image) = render(800, 600);
    let r = scene.regions;
    let a_only = at(&image, r.overlap_a_only_point);
    let b_only = at(&image, r.overlap_b_only_point);
    let both = at(&image, r.overlap_point);

    let background = BACKGROUND.to_array();
    assert!(
        close(a_only, over(OVERLAP_A_COLOR, background), 2),
        "{a_only:?}"
    );
    assert!(
        close(b_only, over(OVERLAP_B_COLOR, background), 2),
        "{b_only:?}"
    );
    let expected = over(OVERLAP_B_COLOR, over(OVERLAP_A_COLOR, background));
    assert!(close(both, expected, 2), "{both:?} != {expected:?}");

    assert_ne!(both, a_only);
    assert_ne!(both, b_only);
    assert_ne!(both, OVERLAP_A_COLOR.to_array());
    assert_ne!(both, OVERLAP_B_COLOR.to_array());
}

#[test]
fn cpu_probe_clip_confines_clipped_shape() {
    let (scene, image) = render(800, 600);
    let r = scene.regions;
    assert!(close(
        at(&image, r.clip_inside_point),
        CLIPPED_COLOR.to_array(),
        1
    ));
    assert_eq!(at(&image, r.clip_outside_point), BACKGROUND.to_array());

    // No clipped-shape color leaks anywhere outside the clip bounds.
    let green = CLIPPED_COLOR.to_array();
    let clip = r.clip;
    for y in 0..image.height {
        for x in 0..image.width {
            let (fx, fy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            if !grown(clip, 1.0).contains(fx, fy) {
                assert_ne!(image.pixel(x, y), Some(green), "leak at ({x}, {y})");
            }
        }
    }
}

#[test]
fn cpu_probe_draws_the_image() {
    let (scene, image) = render(800, 600);
    let dst = scene.regions.image;
    // The generated image has a blue base everywhere and a red-green gradient.
    let center = at(&image, dst.center());
    assert_ne!(center, BACKGROUND.to_array());
    let top_left = at(&image, (dst.x + 4.0, dst.y + 4.0));
    let bottom_right = at(&image, (dst.right() - 4.0, dst.bottom() - 4.0));
    assert!(
        top_left[0] < 40 && top_left[1] < 40 && top_left[2] > 150,
        "{top_left:?}"
    );
    assert!(
        bottom_right[0] > 200 && bottom_right[1] > 200,
        "{bottom_right:?}"
    );
}

#[test]
fn cpu_rendering_is_deterministic() {
    let (_, first) = render(320, 240);
    let (_, second) = render(320, 240);
    let stats = image_diff(&first, &second).unwrap();
    assert_eq!(stats.max_channel_diff, 0);
}

fn grown(rect: Rect, by: f64) -> Rect {
    Rect::new(
        rect.x - by,
        rect.y - by,
        rect.width + 2.0 * by,
        rect.height + 2.0 * by,
    )
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "bounds are clamped to the canvas"
)]
fn pixel_span(start: f64, end: f64, limit: u32) -> std::ops::Range<u32> {
    let lo = start.floor().clamp(0.0, f64::from(limit)) as u32;
    let hi = end.ceil().clamp(0.0, f64::from(limit)) as u32;
    lo..hi
}
