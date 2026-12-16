/// 颜色，分量 0–255。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Color = Color::rgb(0, 0, 0);
    pub const WHITE: Color = Color::rgb(255, 255, 255);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color { r, g, b, a: 255 }
    }

    /// 解析 `#RGB`、`#RRGGBB`、`#RRGGBBAA`。`none` 和看不懂的写法返回 `None`。
    pub fn parse(text: &str) -> Option<Color> {
        let hex = text.trim().strip_prefix('#')?;
        if !hex.is_ascii() {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
        match hex.len() {
            3 => {
                let nibble =
                    |i: usize| u8::from_str_radix(hex.get(i..=i)?, 16).ok().map(|v| v * 17);
                Some(Color::rgb(nibble(0)?, nibble(1)?, nibble(2)?))
            }
            6 => Some(Color::rgb(byte(0)?, byte(2)?, byte(4)?)),
            8 => Some(Color {
                r: byte(0)?,
                g: byte(2)?,
                b: byte(4)?,
                a: byte(6)?,
            }),
            _ => None,
        }
    }

    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    /// 把不透明度乘上 `alpha`（0–1）。
    pub fn with_alpha(self, alpha: f32) -> Color {
        Color {
            a: (f32::from(self.a) * alpha.clamp(0.0, 1.0)).round() as u8,
            ..self
        }
    }

    /// 叠在 `under` 上之后看到的颜色。
    pub fn over(self, under: Color) -> Color {
        let alpha = f32::from(self.a) / 255.0;
        let mix = |top: u8, bottom: u8| {
            (f32::from(top) * alpha + f32::from(bottom) * (1.0 - alpha)).round() as u8
        };
        Color::rgb(
            mix(self.r, under.r),
            mix(self.g, under.g),
            mix(self.b, under.b),
        )
    }

    /// 相对亮度（WCAG 2），0 最暗，1 最亮。半透明的先叠到白底上。
    pub fn luminance(self) -> f32 {
        let solid = self.over(Color::WHITE);
        let channel = |value: u8| {
            let c = f32::from(value) / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(solid.r) + 0.7152 * channel(solid.g) + 0.0722 * channel(solid.b)
    }

    /// 两种颜色的对比度（WCAG 2），1 到 21。
    pub fn contrast(self, other: Color) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// 颜色偏深，上面该用浅色文字：白字的对比度够得上 [`Color::MIN_TEXT_CONTRAST`]。
    pub fn is_dark(self) -> bool {
        Color::WHITE.contrast(self) > Color::MIN_TEXT_CONTRAST
    }

    /// 文字和底色之间至少要有的对比度（`docs/format/03` §5.3.1）。
    pub const MIN_TEXT_CONTRAST: f32 = 3.0;

    /// 给底色 `under` 挑文字颜色：白色够清楚就用白色，否则从候选里挑对比最强的，
    /// 都不够就用接近黑的深灰。
    pub fn readable_on(under: Color, candidates: &[Color]) -> Color {
        if Color::WHITE.contrast(under) > Color::MIN_TEXT_CONTRAST {
            return Color::WHITE;
        }
        let mut best: Option<(f32, Color)> = None;
        for candidate in candidates {
            let ratio = candidate.contrast(under);
            if best.is_none_or(|(top, _)| ratio > top) {
                best = Some((ratio, *candidate));
            }
        }
        match best {
            Some((ratio, color)) if ratio > Color::MIN_TEXT_CONTRAST => color,
            _ => Color::rgb(0x10, 0x10, 0x10),
        }
    }

    /// 色相和饱和度不变，把 HSL 的亮度改成 `lightness`（0–1）。
    pub fn with_lightness(self, lightness: f32) -> Color {
        let (r, g, b) = (
            f32::from(self.r) / 255.0,
            f32::from(self.g) / 255.0,
            f32::from(self.b) / 255.0,
        );
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let delta = max - min;
        let old = (max + min) / 2.0;
        let saturation = if delta == 0.0 {
            0.0
        } else {
            delta / (1.0 - (2.0 * old - 1.0).abs())
        };
        let hue = if delta == 0.0 {
            0.0
        } else if max == r {
            ((g - b) / delta).rem_euclid(6.0)
        } else if max == g {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        let l = lightness.clamp(0.0, 1.0);
        let chroma = (1.0 - (2.0 * l - 1.0).abs()) * saturation;
        let x = chroma * (1.0 - (hue.rem_euclid(2.0) - 1.0).abs());
        let (r1, g1, b1) = match hue as u8 {
            0 => (chroma, x, 0.0),
            1 => (x, chroma, 0.0),
            2 => (0.0, chroma, x),
            3 => (0.0, x, chroma),
            4 => (x, 0.0, chroma),
            _ => (chroma, 0.0, x),
        };
        let m = l - chroma / 2.0;
        let byte = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Color {
            r: byte(r1),
            g: byte(g1),
            b: byte(b1),
            a: self.a,
        }
    }
}
