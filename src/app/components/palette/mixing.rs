//! Colour arithmetic the themes that derive their roles share: mixing, and moving a colour until it reads.

use gpui::Rgba;

use super::Gradient;
use crate::oklch::Oklch;

/// The contrast every text colour keeps against the grounds it is drawn on (WCAG AA body text).
pub(super) const BODY_TEXT: f32 = 4.5;

pub(super) fn gradient(start: Rgba, end: Rgba) -> Gradient {
    Gradient { start, end }
}

pub(super) fn mix(from: Rgba, to: Rgba, amount: f32) -> Rgba {
    let channel = |from: f32, to: f32| from + (to - from) * amount;
    Rgba {
        r: channel(from.r, to.r),
        g: channel(from.g, to.g),
        b: channel(from.b, to.b),
        a: 1.,
    }
}

/// A translucent colour as it looks over an opaque one.
pub(super) fn over(top: Rgba, under: Rgba) -> Rgba {
    mix(under, top, top.a)
}

/// The colour moved towards `end` as little as makes it `good`, or `end` when no step is.
pub(super) fn moved(color: Rgba, end: Rgba, good: impl Fn(Rgba) -> bool) -> Rgba {
    const STEPS: u8 = 50;
    (0..STEPS)
        .map(|step| mix(color, end, f32::from(step) / f32::from(STEPS)))
        .find(|color| good(*color))
        .unwrap_or(end)
}

/// The colour with its lightness moved to `end_lightness` (0 black, 1 white) as little as makes it `good`, its
/// hue and chroma kept (as far as sRGB holds them at that lightness), so a colour that must darken to read
/// stays the colour and does not go grey.
pub(super) fn deepened(color: Oklch, end_lightness: f32, good: impl Fn(Rgba) -> bool) -> Rgba {
    const STEPS: u8 = 100;
    let at = |step: u8| Oklch {
        l: color.l + (end_lightness - color.l) * f32::from(step) / f32::from(STEPS),
        ..color
    };
    (0..=STEPS)
        .map(|step| at(step).rgba())
        .find(|color| good(*color))
        .unwrap_or_else(|| at(STEPS).rgba())
}

/// A tint of `color` over `ground`: the lightness the two mixed give, but the colour's own hue and a chroma
/// that grows with `amount` and `richness`. Mixing in sRGB leaves a tint of red over blue-slate magenta and
/// of green teal, and greyer than the colour it names; this one stays red or green.
pub(super) fn rich_tint(ground: Rgba, color: Oklch, amount: f32, richness: f32) -> Rgba {
    let mixed = Oklch::of_rgba(mix(ground, color.rgba(), amount));
    Oklch::new(mixed.l, color.c * amount * richness, color.h).rgba()
}

/// WCAG relative luminance.
pub(super) fn luminance(color: Rgba) -> f32 {
    let linear = |channel: f32| {
        if channel <= 0.03928 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

pub(super) fn contrast(one: Rgba, other: Rgba) -> f32 {
    let (one, other) = (luminance(one) + 0.05, luminance(other) + 0.05);
    one.max(other) / one.min(other)
}
