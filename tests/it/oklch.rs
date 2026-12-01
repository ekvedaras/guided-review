use gpui::{Hsla, Rgba};
use guided_review::oklch::{Oklch, oklch, oklcha};

fn close(a: f32, b: f32, within: f32) -> bool {
    (a - b).abs() <= within
}

#[test]
fn white_is_full_lightness_and_black_none() {
    assert_eq!(Oklch::new(1., 0., 0.).hex(), 0xffffff);
    assert_eq!(Oklch::new(0., 0., 0.).hex(), 0x000000);
}

#[test]
fn mid_grey_is_the_srgb_grey_of_the_same_lightness() {
    assert_eq!(Oklch::new(0.5999, 0., 0.).hex(), 0x808080);
}

#[test]
fn the_primaries_have_their_published_oklch_coordinates() {
    let red = Oklch::of_hex(0xff0000);
    assert!(close(red.l, 0.6279, 0.001) && close(red.c, 0.2577, 0.001) && close(red.h, 29.23, 0.1));
    let green = Oklch::of_hex(0x00ff00);
    assert!(
        close(green.l, 0.8664, 0.001)
            && close(green.c, 0.2948, 0.001)
            && close(green.h, 142.5, 0.1)
    );
    let blue = Oklch::of_hex(0x0000ff);
    assert!(
        close(blue.l, 0.4520, 0.001) && close(blue.c, 0.3132, 0.001) && close(blue.h, 264.05, 0.1)
    );
}

#[test]
fn coordinates_convert_back_to_the_primaries() {
    assert_eq!(Oklch::new(0.6279, 0.2577, 29.23).hex(), 0xff0000);
    assert_eq!(Oklch::new(0.8664, 0.2948, 142.5).hex(), 0x00ff00);
    assert_eq!(Oklch::new(0.4520, 0.3132, 264.05).hex(), 0x0000ff);
}

#[test]
fn a_hue_wraps_by_whole_turns() {
    assert_eq!(
        Oklch::new(0.6, 0.1, 30.).hex(),
        Oklch::new(0.6, 0.1, 390.).hex()
    );
    assert_eq!(
        Oklch::new(0.6, 0.1, 30.).hex(),
        Oklch::new(0.6, 0.1, -330.).hex()
    );
}

#[test]
fn a_colour_outside_srgb_loses_chroma_and_keeps_lightness_and_hue() {
    let wild = Oklch::new(0.7, 0.4, 150.);
    let mapped = Oklch::of_hex(wild.hex());
    assert!(mapped.c < 0.4 && mapped.c > 0.1);
    assert!(close(mapped.l, 0.7, 0.03));
    assert!(close(mapped.h, 150., 3.));
}

#[test]
fn lightness_beyond_the_range_clamps_to_white_or_black() {
    assert_eq!(Oklch::new(1.2, 0.1, 40.).hex(), 0xffffff);
    assert_eq!(Oklch::new(-0.1, 0.1, 40.).hex(), 0x000000);
}

#[test]
fn alpha_survives_into_both_gpui_types() {
    let rgba: Rgba = Oklch::with_alpha(0.5, 0.1, 200., 0.25).into();
    assert!(close(rgba.a, 0.25, 1e-6));
    let hsla: Hsla = oklcha(0.5, 0.1, 200., 0.25);
    assert!(close(hsla.a, 0.25, 1e-6));
    assert!(close(oklch(0.5, 0.1, 200.).a, 1., 1e-6));
}

#[test]
fn the_hsla_is_the_same_colour_as_the_rgba() {
    let color = Oklch::new(0.62, 0.19, 29.);
    let rgba: Rgba = color.into();
    let via_hsla: Rgba = Hsla::from(color).into();
    assert!(
        close(rgba.r, via_hsla.r, 1e-4)
            && close(rgba.g, via_hsla.g, 1e-4)
            && close(rgba.b, via_hsla.b, 1e-4)
    );
}

#[test]
fn a_hex_written_as_oklch_to_four_places_comes_back_unchanged() {
    for hex in [
        0x0e111c, 0xfdfdfe, 0x605eeb, 0x0399e0, 0x1aaa5a, 0xee514f, 0x11151d, 0x171c27, 0x1a202c,
        0xf2f5fb, 0xe6ebf4, 0xfc5fa3, 0x9b2393, 0x0b4f79, 0xff7b72, 0xa6e3a1, 0xbb9af7, 0x2ac3de,
        0x808080, 0x010101, 0xfefefe,
    ] {
        let color = Oklch::of_hex(hex);
        let written = Oklch::new(
            (color.l * 1e4).round() / 1e4,
            (color.c * 1e4).round() / 1e4,
            (color.h * 1e2).round() / 1e2,
        );
        assert_eq!(written.hex(), hex, "{hex:06x}");
    }
}
