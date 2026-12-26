//! Scene layout and input mapping only. The physics lives in the public library.
use super::model::{Hit, TRAVEL};
use glass_lab::{
    fluid::{Cluster, Droplet},
    optics::{Glass, Vec2},
};

const SIDES: [(Vec2, f32); 2] = [(Vec2::new(-204., 34.), 84.), (Vec2::new(198., -47.), 75.)];
const RADIUS: f32 = 108.;
pub const SPACING: f32 = 54.;
pub const THUMB: Vec2 = Vec2::new(228., 198.);

pub struct Fluid {
    drops: Cluster<2>,
    thumb: Droplet,
}

impl Default for Fluid {
    fn default() -> Self {
        Self {
            drops: Cluster::new(SPACING, SIDES).expect("valid demo geometry"),
            thumb: Droplet::default(),
        }
    }
}

fn radius(merge: f32) -> f32 {
    151. + (RADIUS - 151.) * merge
}

impl Fluid {
    pub fn grip_lens(&mut self, delta: Vec2, merge: f32) {
        self.drops
            .set_grip((delta - self.drops.offset()) / radius(merge));
    }

    pub fn grip_thumb(&mut self, delta: Vec2) {
        self.thumb.set_grip(2. * delta / THUMB);
    }

    pub fn surface(&self, glass: Glass, menu: f32, slide: f32, lift: Vec2) -> Glass {
        let mut lens = self.drops.sample();
        lens.strain *= 1. - 0.70 * menu;
        lens.flow *= (1. - menu).powi(2);
        lens.flow += lift * menu;
        // Keep the text baseline steady as the lens becomes a menu.
        lens.scale += (1. - lens.scale) * menu;
        let mut thumb = self.thumb.sample();
        thumb.strain *= 0.83;
        thumb.flow *= 0.83;
        lens.lerp(thumb, slide).apply(glass)
    }
    pub fn offset(&self) -> Vec2 {
        self.drops.offset()
    }
    pub fn satellites(&self, merge: f32, center: Vec2) -> [Glass; 2] {
        self.drops.satellites(merge, center)
    }
    pub fn diameter(&self, merge: f32, relative: Vec2) -> f32 {
        2. * self.drops.merged_radius(radius(merge), merge, relative)
    }

    pub fn advance(
        &mut self,
        dt: f32,
        relative: Vec2,
        velocity: Vec2,
        merge: f32,
        switch_speed: f32,
        pressed: Option<Hit>,
    ) -> bool {
        self.thumb.step(
            dt,
            THUMB,
            Vec2::X * (2. * TRAVEL * switch_speed),
            (pressed == Some(Hit::Switch)) as u8 as f32,
        ) | self.drops.step(
            dt,
            radius(merge),
            relative,
            velocity,
            merge,
            (pressed == Some(Hit::Lens)) as u8 as f32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fully_absorbed_drop_returns_its_area_to_the_lens() {
        let fluid = Fluid::default();
        assert_eq!(fluid.diameter(1., Vec2::ZERO), 2. * RADIUS);
        for (center, radius) in SIDES {
            let merged = fluid.diameter(1., center) * 0.5;
            assert!((merged - RADIUS.hypot(radius)).abs() < 0.001);
        }
    }
}
