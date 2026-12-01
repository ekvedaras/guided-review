//! OKLCH colours, the space the app's palettes are written in (docs/wiki/oklch-palettes.md).

use gpui::{Hsla, Rgba};

/// A colour as lightness `l` (0 to 1), chroma `c` (0 and up) and hue `h` (degrees, any value wraps), with
/// an `alpha` of 0 to 1. Converted to sRGB through Björn Ottosson's Oklab; a colour outside sRGB loses
/// chroma, as CSS Color 4 does, until it fits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    pub l: f32,
    pub c: f32,
    pub h: f32,
    pub alpha: f32,
}

impl Oklch {
    pub const fn new(l: f32, c: f32, h: f32) -> Self {
        Self::with_alpha(l, c, h, 1.)
    }

    pub const fn with_alpha(l: f32, c: f32, h: f32, alpha: f32) -> Self {
        Self { l, c, h, alpha }
    }

    /// The colour of an 8-bit sRGB hex (0xRRGGBB), as the coordinates its OKLCH is written with.
    pub fn of_hex(hex: u32) -> Self {
        let [_, red, green, blue] = hex.to_be_bytes();
        Self::of_channels([red, green, blue].map(|channel| f32::from(channel) / 255.))
    }

    /// The colour of an sRGB colour, alpha left out.
    pub fn of_rgba(color: Rgba) -> Self {
        Self::of_channels([color.r, color.g, color.b])
    }

    fn of_channels(channels: [f32; 3]) -> Self {
        let linear = channels.map(to_linear);
        let [lightness, green_red, blue_yellow] = oklab_of_linear(linear);
        let chroma = green_red.hypot(blue_yellow);
        let hue = if chroma < 1e-4 {
            0.
        } else {
            blue_yellow.atan2(green_red).to_degrees().rem_euclid(360.)
        };
        Self::new(lightness, chroma, hue)
    }

    /// The 8-bit sRGB hex nearest this colour, alpha left out.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a channel is clamped to 0..=255 before the cast"
    )]
    pub fn hex(self) -> u32 {
        let Rgba { r, g, b, .. } = self.rgba();
        let [r, g, b] = [r, g, b].map(|channel| (channel * 255.).round().clamp(0., 255.) as u8);
        u32::from_be_bytes([0, r, g, b])
    }

    /// In sRGB. A colour outside it has its chroma reduced until clipping it to sRGB is a difference
    /// the eye cannot see (CSS Color 4's gamut mapping), so its hue and lightness hold.
    pub fn rgba(self) -> Rgba {
        let [r, g, b] = self.mapped_into_srgb().map(from_linear);
        Rgba {
            r,
            g,
            b,
            a: self.alpha.clamp(0., 1.),
        }
    }

    fn oklab_at(self, chroma: f32) -> [f32; 3] {
        let (sin, cos) = self.h.rem_euclid(360.).to_radians().sin_cos();
        [self.l.clamp(0., 1.), chroma * cos, chroma * sin]
    }

    /// Linear sRGB channels, each within 0 to 1.
    fn mapped_into_srgb(self) -> [f32; 3] {
        const NOT_NOTICEABLE: f32 = 0.02;
        const PRECISION: f32 = 0.0001;
        if self.l >= 1. {
            return [1.; 3];
        }
        if self.l <= 0. {
            return [0.; 3];
        }
        let chroma = self.c.max(0.);
        let origin = self.oklab_at(chroma);
        let unclipped = linear_of_oklab(origin);
        if is_inside(unclipped) {
            return unclipped;
        }
        let mut clipped = unclipped.map(|channel| channel.clamp(0., 1.));
        if distance(oklab_of_linear(clipped), origin) < NOT_NOTICEABLE {
            return clipped;
        }
        let (mut low, mut high) = (0., chroma);
        let mut low_is_inside = true;
        while high - low > PRECISION {
            let middle = f32::midpoint(low, high);
            let candidate = self.oklab_at(middle);
            let linear = linear_of_oklab(candidate);
            if low_is_inside && is_inside(linear) {
                low = middle;
                continue;
            }
            clipped = linear.map(|channel| channel.clamp(0., 1.));
            let difference = distance(oklab_of_linear(clipped), candidate);
            if difference < NOT_NOTICEABLE {
                if NOT_NOTICEABLE - difference < PRECISION {
                    return clipped;
                }
                low_is_inside = false;
                low = middle;
            } else {
                high = middle;
            }
        }
        clipped
    }
}

fn is_inside(linear: [f32; 3]) -> bool {
    linear.iter().all(|channel| (0. ..=1.).contains(channel))
}

fn distance([l, a, b]: [f32; 3], [other_l, other_a, other_b]: [f32; 3]) -> f32 {
    (l - other_l).hypot(a - other_a).hypot(b - other_b)
}

fn to_linear(channel: f32) -> f32 {
    if channel <= 0.040_45 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(channel: f32) -> f32 {
    if channel <= 0.003_130_8 {
        channel * 12.92
    } else {
        1.055 * channel.powf(1. / 2.4) - 0.055
    }
}

/// Oklab's cone responses: long, medium and short wavelengths.
fn oklab_of_linear([red, green, blue]: [f32; 3]) -> [f32; 3] {
    let long = (0.412_221_47 * red + 0.536_332_55 * green + 0.051_445_995 * blue).cbrt();
    let medium = (0.211_903_5 * red + 0.680_699_5 * green + 0.107_396_96 * blue).cbrt();
    let short = (0.088_302_46 * red + 0.281_718_85 * green + 0.629_978_7 * blue).cbrt();
    [
        0.210_454_26 * long + 0.793_617_8 * medium - 0.004_072_047 * short,
        1.977_998_5 * long - 2.428_592_2 * medium + 0.450_593_7 * short,
        0.025_904_037 * long + 0.782_771_77 * medium - 0.808_675_77 * short,
    ]
}

fn linear_of_oklab([lightness, green_red, blue_yellow]: [f32; 3]) -> [f32; 3] {
    let long = (lightness + 0.396_337_78 * green_red + 0.215_803_76 * blue_yellow).powi(3);
    let medium = (lightness - 0.105_561_346 * green_red - 0.063_854_17 * blue_yellow).powi(3);
    let short = (lightness - 0.089_484_18 * green_red - 1.291_485_5 * blue_yellow).powi(3);
    [
        4.076_741_7 * long - 3.307_711_6 * medium + 0.230_969_93 * short,
        -1.268_438 * long + 2.609_757_4 * medium - 0.341_319_4 * short,
        -0.004_196_086 * long - 0.703_418_6 * medium + 1.707_614_7 * short,
    ]
}

impl From<Oklch> for Rgba {
    fn from(color: Oklch) -> Self {
        color.rgba()
    }
}

impl From<Oklch> for Hsla {
    fn from(color: Oklch) -> Self {
        color.rgba().into()
    }
}

/// A palette entry in a `const`: `lch(l, c, h)`.
pub const fn lch(l: f32, c: f32, h: f32) -> Oklch {
    Oklch::new(l, c, h)
}

/// Drop-in for `gpui::rgb` where a palette is written in OKLCH.
pub fn rgb(color: Oklch) -> Rgba {
    color.rgba()
}

pub fn oklch(l: f32, c: f32, h: f32) -> Hsla {
    Oklch::new(l, c, h).into()
}

pub fn oklcha(l: f32, c: f32, h: f32, alpha: f32) -> Hsla {
    Oklch::with_alpha(l, c, h, alpha).into()
}
