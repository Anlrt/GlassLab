//! An ordered, device-independent description of a frame.
use super::{Canvas, Drawing, Size};
use crate::optics::{Appearance, Glass, Scene, Vec2};

/// Builds glass and ordinary content in painter's order, in logical points.
///
/// Adjacent glass shapes sample one common backdrop. Painting content and
/// then adding glass creates a new optical pass so the glass sees that content.
/// Use [Group::overlay] for an explicit boundary between glass-only groups.
/// The result can be replayed as long as needed, including on a different GPU.
///
/// ```
/// use glass_lab::{optics::{Glass, Rect, Vec2}, view::{Composition, Ink}};
/// let mut frame = Composition::new((1280, 720), 1.0);
/// frame.root().group(Vec2::new(240., 140.), |ui| {
///     ui.surface(Glass::new(Rect::new(0., 0., 500., 200.)), |panel| {
///         panel.content(|c| c.fill(Rect::new(40., 96., 420., 8.), 4., Ink(0x33daca, 1.)));
///         panel.glass(Glass::new(Rect::new(180., 74., 70., 52.)));
///         panel.content(|c| c.text("40%", [215., 100.], 16., Ink(0xffffff, 1.), true, 0.5));
///     });
/// });
/// assert_eq!(frame.pass_count(), 2);
/// ```
pub struct Composition {
    frame: Drawing,
    current: usize,
    occupied: bool,
    boundary: bool,
    light: f32,
}

impl Composition {
    /// Physical output dimensions and the number of pixels per logical point.
    /// [super::Compositor::encode] validates both against the host textures.
    pub fn new(size: Size, scale: f32) -> Self {
        let frame = Drawing::new(size, scale, 0);
        let light = frame.scene.light_degrees;
        Self {
            frame,
            current: 0,
            occupied: false,
            boundary: false,
            light,
        }
    }

    /// Begin an empty frame, reusing the two main planes' CPU buffers and
    /// per-lens geometry. Appearance is retained across frames. Extra overlays,
    /// labels and previous paint commands are discarded.
    pub fn reset(&mut self, size: Size, scale: f32) {
        self.current = 0;
        self.occupied = false;
        self.boundary = false;
        self.frame.size = size;
        self.frame.scale = scale;
        self.frame.backdrop = 0;
        self.frame.scene.reset();
        self.frame.accents.reset();
        self.light = self.frame.scene.light_degrees;
        self.frame.underlay.reset();
        self.frame.ink.reset();
        self.frame.layers.clear();
    }

    /// Apply presentation preferences before painting controls, including
    /// those in nested groups and declarative forms. No input event is sent.
    ///
    /// ```
    /// use glass_lab::{optics::Appearance, view::Composition};
    /// let mut frame = Composition::new((1280, 720), 1.);
    /// frame.set_appearance(Appearance {
    ///     increase_contrast: true,
    ///     ..Default::default()
    /// });
    /// assert!(frame.root().appearance().increase_contrast);
    /// ```
    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.frame.set_appearance(appearance);
    }

    pub fn appearance(&self) -> Appearance {
        self.frame.appearance()
    }

    /// Choose a built-in [super::Studio] background for this frame.
    /// [super::Compositor] always uses the supplied host texture.
    pub fn set_backdrop(&mut self, backdrop: u32) {
        self.frame.backdrop = backdrop;
    }

    /// Set the light on all existing and subsequent optical passes.
    pub fn set_light_angle(&mut self, degrees: f32) {
        self.frame.scene.set_light_angle(degrees);
        self.light = self.frame.scene.light_degrees;
        self.frame.accents.set_light_angle(self.light);
        for layer in &mut self.frame.layers {
            layer.scene.set_light_angle(self.light);
        }
    }

    /// Apply [Scene::set_reflection_shift] to all existing and subsequent
    /// passes, including nested overlays. [Self::reset] clears the shift.
    pub fn set_reflection_shift(&mut self, shift: Vec2) {
        self.frame.scene.set_reflection_shift(shift);
        self.frame.accents.set_reflection_shift(shift);
        for layer in &mut self.frame.layers {
            layer.scene.set_reflection_shift(shift);
        }
    }

    /// Continue painting at the top level, preserving earlier calls.
    pub fn root(&mut self) -> Group<'_> {
        Group {
            composition: self,
            origin: Vec2::ZERO,
        }
    }

    /// Borrow the immutable frame for [super::Compositor] or [super::Studio].
    pub fn drawing(&self) -> &Drawing {
        &self.frame
    }

    /// Transfer the generated planes to a lower-level renderer without copying.
    pub fn into_drawing(self) -> Drawing {
        self.frame
    }

    /// Number of planned optical passes, including the initial background copy.
    /// Retained prefixes can make the actual number of draws lower.
    pub fn pass_count(&self) -> usize {
        self.current + 1
    }

    fn barrier(&mut self) {
        self.boundary |= self.occupied;
    }

    fn next_glass(&mut self) -> &mut Scene {
        if self.boundary {
            self.current += 1;
            if self.current > 1 {
                let shift = self.frame.scene.reflection_shift();
                let scene = &mut self.frame.push_layer().scene;
                scene.set_light_angle(self.light);
                scene.set_reflection_shift(shift);
            }
            self.boundary = false;
        }
        self.occupied = true;
        match self.current {
            0 => &mut self.frame.scene,
            1 => &mut self.frame.accents,
            n => &mut self.frame.layers[n - 2].scene,
        }
    }

    fn ink(&mut self) -> &mut Canvas {
        match self.current {
            0 => &mut self.frame.underlay,
            1 => &mut self.frame.ink,
            n => &mut self.frame.layers[n - 2].ink,
        }
    }
}

/// A temporary local coordinate system. Groups translate positions only.
/// Children may intentionally extend beyond their parent, e.g. a popup.
/// The group creates no GPU resources and owns no input or layout state.
pub struct Group<'a> {
    composition: &'a mut Composition,
    origin: Vec2,
}

impl Group<'_> {
    /// Use the same preferences as the built-in controls for custom content.
    pub fn appearance(&self) -> Appearance {
        self.composition.appearance()
    }

    /// Absolute top-left in logical points, useful for host hit targets.
    pub fn origin(&self) -> Vec2 {
        self.origin
    }

    /// Compose a component at a relative offset, without forcing a pass.
    pub fn group(&mut self, offset: Vec2, paint: impl FnOnce(&mut Group<'_>)) {
        paint(&mut Group {
            composition: self.composition,
            origin: self.origin + offset,
        });
    }

    /// Add flat shapes, text and animated labels in the current group.
    pub fn content(&mut self, paint: impl FnOnce(&mut Canvas)) {
        if self.composition.ink().local(self.origin, paint) {
            self.composition.occupied = true;
            self.composition.barrier();
        }
    }

    fn place(&self, glass: Glass) -> Option<Glass> {
        let g = glass.placed(self.origin);
        let r = g.rect;
        (r.width > 0. && r.height > 0. && r.center().is_finite()).then_some(g)
    }

    /// Add a peer. Z order applies within its pass. Use [Self::fuse] for
    /// linked shapes, since container IDs belong to a specific scene.
    pub fn glass(&mut self, glass: Glass) {
        if let Some(g) = self.place(glass) {
            self.composition.next_glass().add(g);
        }
    }

    /// Fuse a collection of shapes with the first visible part's material.
    pub fn fuse(&mut self, spacing: f32, z: i32, parts: impl IntoIterator<Item = Glass>) {
        let mut group = None;
        for glass in parts {
            if let Some(g) = self.place(glass) {
                let scene = self.composition.next_glass();
                let id = *group.get_or_insert_with(|| scene.add_container(spacing, z));
                scene.add(g.container(id));
            }
        }
    }

    /// Place subsequent glass above everything already drawn. Repeated
    /// boundaries cost no extra passes until another glass surface is added.
    pub fn overlay(&mut self, paint: impl FnOnce(&mut Group<'_>)) {
        let boundary = self.composition.boundary;
        self.composition.barrier();
        let occupied = std::mem::take(&mut self.composition.occupied);
        paint(self);
        if self.composition.occupied {
            self.composition.barrier();
        } else {
            // An empty (possibly nested) overlay must not change refraction
            // between the peers surrounding it.
            self.composition.occupied = occupied;
            self.composition.boundary = boundary;
        }
    }

    /// Start a glass sheet and paint its children relative to its top-left.
    /// Nested glass sees the parent and any content already drawn on it.
    /// A collapsed surface omits the entire subtree.
    pub fn surface(&mut self, glass: Glass, paint: impl FnOnce(&mut Group<'_>)) {
        let Some(g) = self.place(glass) else { return };
        self.composition.next_glass().add(g);
        self.composition.barrier();
        paint(&mut Group {
            composition: self.composition,
            origin: Vec2::new(g.rect.x, g.rect.y),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{optics::Rect, view::Ink};

    fn lens(x: f32) -> Glass {
        Glass::new(Rect::new(x, 6., 24., 20.))
    }

    #[test]
    fn reflection_shift_reaches_existing_and_future_overlays_and_resets() {
        let mut f = Composition::new((320, 240), 1.);
        assert_eq!(f.drawing().scene.reflection_shift(), Vec2::ZERO);
        f.set_reflection_shift(Vec2::new(0.5, 0.25));
        f.root().surface(lens(0.), |panel| {
            panel.surface(lens(1.), |child| child.glass(lens(2.)));
        });
        assert_eq!(f.pass_count(), 3);
        assert_eq!(
            f.drawing().layers[0].scene.reflection_shift(),
            Vec2::new(0.5, 0.25)
        );
        f.set_reflection_shift(Vec2::new(2., -3.));
        f.set_reflection_shift(Vec2::new(f32::NAN, 0.));
        f.set_reflection_shift(Vec2::new(0., f32::INFINITY));
        f.root().overlay(|top| top.glass(lens(3.)));
        assert_eq!(f.pass_count(), 4);
        for (scene, _) in f.drawing().planes() {
            assert_eq!(scene.reflection_shift(), Vec2::new(1., -1.));
        }
        f.reset((640, 480), 2.);
        for (scene, _) in f.drawing().planes() {
            assert_eq!(scene.reflection_shift(), Vec2::ZERO);
        }
    }

    #[test]
    fn reset_reuses_parts_and_removes_inactive_passes_and_masks() {
        let mut scene = Composition::new((320, 240), 1.);
        scene.set_light_angle(17.);
        scene.set_backdrop(2);
        let mut ui = scene.root();
        ui.glass(lens(8.));
        ui.glass(lens(40.));
        ui.content(|c| {
            c.tint_through(&lens(8.), Ink(0xff0000, 1.), |c| {
                c.dot(12., 16., 3., Ink(0xffffff, 1.))
            })
        });
        ui.glass(lens(72.));
        ui.overlay(|g| g.glass(lens(100.)));
        assert_eq!(scene.pass_count(), 3);
        let parts = scene.drawing().scene.layers()[0].parts.as_ptr();
        scene.reset((640, 480), 2.);
        let frame = scene.drawing();
        assert_eq!(
            (frame.size, frame.scale, frame.backdrop),
            ((640, 480), 2., 0)
        );
        assert!(frame.scene.is_empty() && !frame.is_layered());
        assert!(frame.layers.is_empty());
        assert_eq!(frame.scene.light_degrees, Scene::new().light_degrees);
        scene.root().glass(lens(20.));
        assert_eq!(scene.pass_count(), 1);
        let active = scene.drawing().scene.layers();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].parts.as_ptr(), parts);
        assert_eq!(active[0].parts[0].rect, lens(20.).rect);
        scene.reset((320, 240), 1.);
        scene.root().fuse(14., 1, [lens(3.), lens(6.)]);
        let active = scene.drawing().scene.layers();
        assert_eq!(
            (active[0].z, active[0].spacing, active[0].parts.len()),
            (1, 14., 2)
        );
    }

    #[test]
    fn peers_batch_and_refracting_children_get_the_parent_origin() {
        let mut f = Composition::new((600, 400), 1.5);
        let mut ui = f.root();
        ui.group(Vec2::new(25., 35.), |g| {
            g.glass(lens(0.));
            g.content(|_| {});
            g.surface(lens(60.), |panel| {
                assert_eq!(panel.origin(), Vec2::new(85., 41.));
                panel.content(|c| c.dot(4., 4., 2., Ink(0, 1.)));
                panel.fuse(10., 2, [lens(1.), lens(8.)]);
            });
        });
        ui.overlay(|g| g.glass(lens(90.)));
        ui.content(|c| c.dot(1., 1., 1., Ink(0, 0.5)));
        f.set_light_angle(17.);
        assert_eq!(f.pass_count(), 3);
        let d = f.drawing();
        assert_eq!(d.scene.layers().len(), 2);
        let fused = d.accents.layers();
        assert_eq!(fused.len(), 1);
        assert_eq!(fused[0].parts.len(), 2);
        assert_eq!(fused[0].parts[0].rect, Rect::new(86., 47., 24., 20.));
        assert_eq!(d.layers[0].scene.light_degrees, 17.);
        assert_eq!(d.layers[0].scene.layers()[0].parts[0].rect, lens(90.).rect);
    }

    #[test]
    fn empty_content_and_collapsed_children_do_not_allocate_passes() {
        let mut f = Composition::new((150, 100), 1.);
        f.root().overlay(|g| g.overlay(|_| {}));
        f.root()
            .surface(Glass::new(Rect::new(0., 0., 0., 1.)), |_| panic!());
        f.root().fuse(10., 0, []);
        f.root().glass(lens(0.));
        f.root().overlay(|o| o.overlay(|g| g.content(|_| {})));
        f.root().content(|_| {});
        f.root().glass(lens(12.));
        assert_eq!(f.pass_count(), 1);
        assert!(!f.drawing().is_layered());
    }
}
