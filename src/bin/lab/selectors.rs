//! Layout and painting shared by the scene strip and the material selector.
use super::model::{Hit, Lab};
use glass_lab::{
    controls::SegmentTrack as Track,
    optics::{Rect, Vec2},
};

impl Lab {
    pub(super) fn tab_track(&self) -> Track {
        let extended = self.extended_nav || self.active == super::showcase::INDEX;
        let count = if extended {
            6
        } else if self.reference_layout && self.active != 4 {
            4
        } else {
            5
        };
        let width = if extended { 122. } else { 146. };
        Track {
            rect: Rect::centered(
                Vec2::new(self.layout.w * 0.5, 59.),
                Vec2::new(width * count as f32, 62.),
            ),
            count,
            inset: Vec2::new(1., 7.),
        }
    }

    pub(super) fn mode_track(&self) -> Track {
        let r = self.layout.panel;
        Track {
            rect: Rect::new(r.x + 28., r.y + 77., r.width - 56., 46.),
            count: 2,
            inset: Vec2::new(2.5, 3.),
        }
    }

    pub(super) fn selector_at(&self, p: Vec2) -> Option<Hit> {
        if self.hidden || self.help {
            return None;
        }
        if self.tab_track().lens(self.tab()).contains(p) {
            return Some(Hit::Tab(self.active));
        }
        if self.active != super::showcase::INDEX && self.mode_track().lens(self.mode()).contains(p)
        {
            return Some(Hit::Mode(self.profile.frosted));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{View, pad::Action};
    use glass_lab::SegmentedMotion;
    use winit::keyboard::KeyCode;

    fn setup() -> Lab {
        let mut lab = Lab::new((1600, 900));
        lab.extended_nav = true;
        lab.draw("DX12");
        lab
    }

    #[test]
    fn scene_grab_clamps_without_changing_scene_until_release() {
        let mut lab = setup();
        let track = lab.tab_track();
        let start = track.lens(lab.tab()).rect;
        lab.move_to(start.center() + Vec2::X * 32.);
        lab.press();
        lab.update(0.25);
        let held = track.lens(lab.tab()).rect;
        assert!(held.height > start.height * 1.50 && held.width > start.width * 1.37);
        lab.move_to(Vec2::new(track.center(3.35) + 32., 490.));
        lab.update(0.35);
        assert!((lab.tab().position() - 3.35).abs() < 0.001);
        assert_eq!(lab.active, 0);
        lab.release();
        assert_eq!(lab.active, 3);
        lab.update(0.4);
        lab.update(0.4);
        lab.move_to(track.lens(lab.tab()).rect.center());
        lab.press();
        lab.move_to(Vec2::new(9000., 0.));
        lab.release();
        assert_eq!(lab.active, 5);
        // Interactive Layers starts its live wallpaper on entry. Stop only
        // this independent clock when checking that the selectors settle.
        assert!(lab.auto);
        lab.auto = false;
        for _ in 0..120 {
            lab.update(1. / 60.);
        }
        assert!(!lab.update(1. / 60.));
    }

    #[test]
    fn quick_switches_stretch_within_both_tracks_and_can_reverse() {
        let mut lab = setup();
        for track in [lab.tab_track(), lab.mode_track()] {
            let mut motion = SegmentedMotion::new(0);
            let rest = track.lens(&motion).rect;
            motion.select(track.count - 1);
            let mut stretched = false;
            for i in 0..140 {
                if i == 15 {
                    motion.select(0);
                }
                motion.step(1. / 120.);
                let r = track.lens(&motion).rect;
                stretched |= r.width > rest.width * 1.05;
                assert!(r.x >= track.rect.x - 0.001 && r.y >= track.rect.y);
                assert!(r.x + r.width <= track.rect.x + track.rect.width + 0.001);
                assert!(r.y + r.height <= track.rect.y + track.rect.height);
            }
            assert!(stretched);
            assert_eq!(track.lens(&motion).rect, rest);
        }
        lab.move_to(Vec2::new(lab.tab_track().center(4.), 59.));
        lab.press();
        assert_eq!(lab.active, 4);
        assert!(lab.drag.is_none());
    }

    #[test]
    fn dragging_previews_material_and_cancel_preserves_both_presets() {
        let mut lab = setup();
        let track = lab.mode_track();
        let start = track.lens(lab.mode()).rect.center();
        let before = lab.profile;
        lab.move_to(start);
        lab.press();
        lab.move_to(track.rect.center());
        lab.update(0.3);
        assert!(lab.material().frost > before.frost && lab.material().frost < lab.presets[1].frost);
        assert_eq!(lab.profile, before);
        lab.cancel_drag();
        lab.update(0.4);
        lab.update(0.4);
        assert_eq!(lab.profile, before);
        assert_eq!(lab.material().frost, before.frost);
        lab.move_to(start);
        lab.press();
        lab.move_to(Vec2::new(track.center(1.), start.y));
        lab.release();
        assert!(lab.profile.frosted);
        assert_eq!(lab.presets[0], before);
    }

    #[test]
    fn keyboard_and_pointer_hide_the_gamepad_marker_without_changing_navigation() {
        let mut lab = setup();
        lab.activate(Hit::Tab(4));
        lab.pad_command(Action::Down);
        lab.update(0.3);
        assert!(!lab.draw("DX12").layers.is_empty());
        assert!(View::keyboard(&mut lab, KeyCode::ArrowUp, false));
        assert!(lab.draw("DX12").layers.is_empty());
        lab.update(0.1);
        lab.pad_command(Action::Down);
        lab.update(0.1);
        assert!(!lab.draw("DX12").layers.is_empty());
        assert!(lab.pointer_moved(Vec2::new(5., 30.)));
        assert!(lab.draw("DX12").layers.is_empty());
    }
}
