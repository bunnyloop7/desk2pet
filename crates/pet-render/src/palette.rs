use serde::{Deserialize, Deserializer, Serialize};

const DEFAULT_PROFILE: &str = include_str!("../../../pets/cat/profile.json");

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32,
}

impl Color {
    pub(crate) const fn rgb(value: u32) -> Self {
        let [_, r, g, b] = value.to_be_bytes();
        Self { r, g, b, a: 1.0 }
    }

    pub fn parse(text: &str) -> Option<Self> {
        if let Some(hex) = text.strip_prefix('#') {
            if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let value = u32::from_str_radix(hex, 16).ok()?;
            let [_, r, g, b] = value.to_be_bytes();
            return Some(Self { r, g, b, a: 1.0 });
        }
        let inner = text.strip_prefix("rgba(")?.strip_suffix(')')?;
        let mut values = inner.split(',').map(str::trim);
        let color = Self {
            r: values.next()?.parse().ok()?,
            g: values.next()?.parse().ok()?,
            b: values.next()?.parse().ok()?,
            a: values.next()?.parse().ok()?,
        };
        (values.next().is_none() && (0.0..=1.0).contains(&color.a)).then_some(color)
    }

    pub fn mix(self, other: Color, amount: f32) -> Color {
        let channel = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * amount) as u8;
        Color {
            r: channel(self.r, other.r),
            g: channel(self.g, other.g),
            b: channel(self.b, other.b),
            a: self.a + (other.a - self.a) * amount,
        }
    }

    pub fn fade(self, alpha: f32) -> Color {
        Color {
            a: self.a * alpha.clamp(0.0, 1.0),
            ..self
        }
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Color::parse(&text).ok_or_else(|| serde::de::Error::custom(format!("bad color {text}")))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Palette {
    pub body: Color,
    pub accent: Color,
    pub outline: Color,
    pub blush: Color,
    pub eyes: Color,
    pub paw_pad: Color,
    pub shadow: Color,
}

macro_rules! measures {
    ($name:ident { $($field:ident),+ }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
        pub struct $name {
            $(pub $field: f32),+
        }

        impl $name {
            fn valid(&self) -> bool {
                [$(self.$field),+].iter().all(|v| *v > 0.0 && *v <= 1.0)
            }
        }
    };
}

measures!(BodyShape {
    torso_rx,
    torso_ry,
    head_rx,
    head_ry,
    leg_length,
    leg_radius,
    paw_radius,
    outline_width
});
measures!(EarShape {
    offset_x,
    offset_y,
    half_width,
    height
});
measures!(TailShape {
    segment_length,
    radius
});
measures!(StrideShape {
    front_anchor,
    back_anchor,
    walk_lift,
    run_lift,
    run_reach
});

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PetAppearance {
    pub name: String,
    pub colors: Palette,
    pub body: BodyShape,
    pub ears: EarShape,
    pub tail: TailShape,
    pub stride: StrideShape,
}

/// Retained for callers that supply a custom cat profile.
pub type CatAppearance = PetAppearance;

impl PetAppearance {
    pub fn from_json(json: &str) -> Result<Self, String> {
        let appearance: Self = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let valid = appearance.body.valid()
            && appearance.ears.valid()
            && appearance.tail.valid()
            && appearance.stride.valid();
        if valid {
            Ok(appearance)
        } else {
            Err("measure out of range".to_string())
        }
    }
}

impl Default for PetAppearance {
    fn default() -> Self {
        Self::from_json(DEFAULT_PROFILE).expect("embedded cat profile is valid")
    }
}
