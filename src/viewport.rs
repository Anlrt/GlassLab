use crate::optics::{Rect, Vec2};

/// One pixel grid for the host, drawing, and pointer input. Coordinates start
/// at the top left of the render target. Use the actual target dimensions,
/// including DPI scaling, once. A minimized window has no viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pixels: (u32, u32),
    scale: f32,
}

impl Viewport {
    /// An explicit number of physical pixels per logical point, e.g. monitor DPI.
    pub fn new(pixels: (u32, u32), scale: f32) -> Option<Self> {
        (pixels.0 != 0 && pixels.1 != 0 && scale.is_finite() && scale >= 0.001)
            .then_some(Self { pixels, scale })
    }

    /// Uniformly fit a minimum layout, extending the longer axis to fill the target.
    /// Extremely small targets use the compositor's minimum scale of 0.001.
    pub fn fit(pixels: (u32, u32), layout: Vec2) -> Option<Self> {
        if !layout.is_finite() || layout.min_element() <= 0. {
            return None;
        }
        let scale = (pixels.0 as f32 / layout.x).min(pixels.1 as f32 / layout.y);
        Self::new(pixels, scale.max(0.001))
    }

    pub fn pixels(self) -> (u32, u32) {
        self.pixels
    }
    pub fn scale(self) -> f32 {
        self.scale
    }

    /// Logical bounds for layout and clipping.
    pub fn bounds(self) -> Rect {
        let extent = self.logical(Vec2::new(self.pixels.0 as f32, self.pixels.1 as f32));
        Rect::new(0., 0., extent.x, extent.y)
    }

    /// Convert a physical cursor position or pixel delta without rounding.
    pub fn logical(self, pixels: Vec2) -> Vec2 {
        pixels / self.scale
    }

    /// Convert a layout position or delta to physical pixels.
    pub fn physical(self, points: Vec2) -> Vec2 {
        points * self.scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn points_round_trip_after_resize_and_fractional_dpi() {
        for viewport in [
            Viewport::new((1919, 1079), 1.25).unwrap(),
            Viewport::fit((900, 1600), Vec2::new(1136., 810.)).unwrap(),
        ] {
            let p = viewport.bounds().center();
            assert!(viewport.logical(viewport.physical(p)).distance(p) < 0.001);
            let (w, h) = viewport.pixels();
            assert!(
                viewport
                    .physical(p)
                    .distance(Vec2::new(w as f32, h as f32) * 0.5)
                    < 0.001
            );
        }
        assert!(Viewport::fit((0, 100), Vec2::ONE).is_none());
        assert!(Viewport::fit((1, 1), Vec2::ZERO).is_none());
        assert!(Viewport::new((1, 1), f32::NAN).is_none());
        assert!(Viewport::new((1, 1), 0.).is_none());
    }
}
