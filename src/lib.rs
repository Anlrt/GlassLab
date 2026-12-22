//! Shared, window-independent glass materials and interruption-safe transitions.
//! Disable default features to use this crate with an existing wgpu renderer.
pub use liquid_rust as optics;
use optics::{Animated, Color, Material, Rect, Shadow, Spring, Tone};
use serde::{Deserialize, Serialize};
use std::io::{self, Read};
pub use wgpu;

#[cfg(feature = "drawing")]
pub mod view;

/// Values are in points or normalized fractions. The schema travels with the preset.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub schema: u8,
    pub frosted: bool,
    pub refraction: f32,
    pub depth: f32,
    pub frost: f32,
    pub dispersion: f32,
    pub specular: f32,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            schema: 1,
            frosted: false,
            refraction: 0.80,
            depth: 48.,
            frost: 0.6,
            dispersion: 0.32,
            specular: 0.64,
        }
    }
}
impl Profile {
    pub fn matte() -> Self {
        Self {
            frosted: true,
            refraction: 0.62,
            depth: 29.,
            frost: 19.,
            dispersion: 0.12,
            specular: 0.38,
            ..Self::default()
        }
    }
    fn checked(self) -> io::Result<Self> {
        if self.schema != 1
            || ![self.refraction, self.dispersion, self.specular]
                .iter()
                .all(|v| (0.0..=1.0).contains(v))
            || !(1.0..=80.0).contains(&self.depth)
            || !(0.0..=40.0).contains(&self.frost)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unsupported glass profile or invalid range",
            ));
        }
        Ok(self)
    }
    pub fn read(reader: impl Read) -> io::Result<Self> {
        let mut bytes = Vec::new();
        reader.take(8193).read_to_end(&mut bytes)?;
        if bytes.len() > 8192 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Glass profile too large",
            ));
        }
        serde_json::from_slice::<Self>(&bytes)?.checked()
    }
    pub fn to_json(self) -> io::Result<String> {
        Ok(serde_json::to_string_pretty(&self.checked()?)? + "\n")
    }

    /// The clear layer is colourless. The tinted base is intended for legible labels.
    pub fn material(&self) -> Material {
        let mut m = Material::clear();
        m.hairline = 0.;
        m.edge = 0.;
        m.rim = 0.105;
        m.rim_shade = 0.075;
        m.light_tone = Tone::NONE;
        m.dark_tone = Tone::NONE;
        m.shadow = Shadow {
            offset_y: 10.,
            blur: 19.,
            opacity: 0.18,
        };
        m.splay = 0.34;
        if self.frosted {
            m.dim = 0.31;
            m.tint = Some(Color::hex(0x162f52).with_alpha(0.36));
        }
        m.refraction = self.refraction;
        m.specular = self.specular;
        m.dispersion = self.dispersion;
        m.depth = self.depth;
        m.frost = self.frost;
        m
    }
}

/// Shape, opacity and content inertia for the same reversible transition.
#[derive(Clone, Copy, Debug)]
pub struct Reveal {
    body: Animated,
    ink: Animated,
}
impl Default for Reveal {
    fn default() -> Self {
        Self {
            body: Animated::new(0., Spring::SNAPPY),
            ink: Animated::new(0., Spring::SNAPPY),
        }
    }
}
impl Reveal {
    pub fn open(&self) -> bool {
        self.body.target == 1.
    }
    pub fn set(&mut self, open: bool) {
        let t = if open { 1. } else { 0. };
        self.body
            .animate_to(t, Spring::new(if open { 0.42 } else { 0.32 }, 0.21));
        self.ink
            .animate_to(t, Spring::new(if open { 0.54 } else { 0.27 }, 0.24));
    }
    pub fn advance(&mut self, dt: f32) -> bool {
        self.body.step(dt) | self.ink.step(dt)
    }
    pub fn progress(&self) -> f32 {
        self.body.value.max(0.)
    }
    pub fn opacity(&self) -> f32 {
        let k = self.ink.value.clamp(0., 1.);
        k * k * (3. - 2. * k)
    }
    pub fn lag(&self) -> f32 {
        self.body.value - self.ink.value
    }
    pub fn frame(&self, from: Rect, to: Rect) -> Rect {
        let k = self.progress();
        let mix = |a: f32, b: f32| a + (b - a) * k;
        Rect::new(
            mix(from.x, to.x),
            mix(from.y, to.y),
            mix(from.width, to.width).max(1.),
            mix(from.height, to.height).max(1.),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_roundtrip() {
        for p in [Profile::default(), Profile::matte()] {
            assert_eq!(Profile::read(p.to_json().unwrap().as_bytes()).unwrap(), p);
        }
        for p in [
            Profile {
                schema: 2,
                ..Profile::default()
            },
            Profile {
                depth: 0.,
                ..Profile::default()
            },
            Profile {
                frost: f32::NAN,
                ..Profile::default()
            },
        ] {
            assert!(p.to_json().is_err());
        }
        assert!(Profile::read(&[32u8; 8193][..]).is_err());
    }
    #[test]
    fn interruption_preserves_progress() {
        let mut motion = Reveal::default();
        motion.set(true);
        motion.advance(0.09);
        let before = motion.progress();
        assert!(before > 0. && before < 1. && motion.opacity() > 0. && motion.lag() > 0.);
        motion.set(false);
        assert_eq!(motion.progress(), before);
        for _ in 0..180 {
            motion.advance(1. / 60.);
        }
        assert_eq!(motion.progress(), 0.);
        assert_eq!(motion.opacity(), 0.);
    }
}
