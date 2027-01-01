//! Shared, window-independent glass materials and interruption-safe transitions.
//! Disable default features to use this crate with an existing wgpu renderer.
pub mod collection;
pub mod controls;
pub mod fluid;
pub mod keyed;
pub use keyed::{KeyedMotion, Pose};
pub mod layout;
mod motion;
pub mod optics;
pub mod routing;
mod segment;
pub use segment::SegmentedMotion;
pub mod semantics;
pub mod transition;
pub mod ui;
mod viewport;
#[cfg(test)]
use optics::Rect;
use optics::{Color, Material};
use serde::{Deserialize, Serialize};
use std::io::{self, Read};
/// The original name for [Transition], retained for existing applications.
pub use transition::Transition as Reveal;
pub use transition::{
    ContentMotion, KeyedContent, Morph, MotionGroup, Transition, TransitionProfile,
};
pub use viewport::Viewport;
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
        Material {
            dim: if self.frosted { 0.31 } else { 0.0 },
            tint: self.frosted.then(|| Color::hex(0x162f52).with_alpha(0.36)),
            refraction: self.refraction,
            specular: self.specular,
            dispersion: self.dispersion,
            depth: self.depth,
            frost: self.frost,
            ..Material::clear()
        }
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
    fn reveal_has_independent_edges_and_preserves_a_reversal() {
        let small = Rect::new(-40., 60., 80., 80.);
        let big = Rect::new(-180., -140., 360., 280.);
        let mut r = Reveal::default();
        r.set(true);
        r.advance(0.10);
        let lifted = r.frame(small, big);
        assert!((lifted.height - 80.) / 200. > (lifted.width - 80.) / 280. + 0.08);
        assert_eq!(lifted.center().x, 0.);
        r.set(false);
        assert_eq!(lifted, r.frame(small, big));
        r.advance(1. / 120.);
        assert!(r.frame(small, big).height > lifted.height);
        r.advance(3.);
        assert_eq!(r.frame(small, big), small);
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
