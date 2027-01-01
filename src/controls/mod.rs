//! Host-driven controls in logical points. Input and motion work without
//! the drawing feature. The application owns focus, routing and timing.
//! Use [Surface] to add the same input and press response to custom content.
//!
//! Feed pointer events in the same local coordinates as the control bounds.
//! Forward moves and releases while pressed even outside those bounds.
//! On focus loss send `Event::Focus(false)`. Use `Event::Cancel` for
//! capture loss. Redraw after events, then while `step(seconds)` returns true.
//! The last step also needs painting. An interaction returns a value only
//! when committed. Use `preview()` for live feedback during a drag.
//! See `docs/controls.md` in the source tree for batched rendering and
//! host integration with an existing application.
//!
//! ```
//! use glass_lab::{controls::{Event, GlassSwitch}, optics::Rect};
//! let bounds = Rect::new(0., 0., 90., 32.);
//! let mut wifi = GlassSwitch::new(false);
//! wifi.interact(bounds, Event::Focus(true));
//! // The host can map both Space and the gamepad's confirm button here.
//! assert_eq!(wifi.interact(bounds, Event::Activate), Some(true));
//! assert!(wifi.value());
//! ```

use crate::optics::Vec2;

/// One logical action for one control. Keyboard and gamepad repeat policy
/// belongs to the host. Emit Activate once per click, Step for each repeat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Focus(bool),
    Move(Vec2),
    Press(Vec2),
    Release(Vec2),
    Cancel,
    Step(i32),
    Activate,
}

impl Event {
    /// Position in the host's local coordinate space, if this is a pointer event.
    pub fn position(self) -> Option<Vec2> {
        match self {
            Self::Move(p) | Self::Press(p) | Self::Release(p) => Some(p),
            _ => None,
        }
    }

    /// Convert a pointer event into a translated group's local coordinates.
    pub fn local(self, origin: Vec2) -> Self {
        match self {
            Self::Move(p) => Self::Move(p - origin),
            Self::Press(p) => Self::Press(p - origin),
            Self::Release(p) => Self::Release(p - origin),
            other => other,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Interaction {
    disabled: bool,
    focus: bool,
    hover: bool,
    captured: bool,
    reduced: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Gesture {
    Press(Vec2),
    Drag(Vec2),
    Release(Vec2),
    Cancel,
    Step(i32),
    Activate,
    None,
}

impl Interaction {
    fn enabled(&self) -> bool {
        !self.disabled
    }
    fn reduced_motion(&self) -> bool {
        self.reduced
    }
    fn focused(&self) -> bool {
        self.focus
    }
    fn hovered(&self) -> bool {
        self.hover
    }
    fn pressed(&self) -> bool {
        self.captured
    }

    fn route(&mut self, event: Event, hit: bool) -> Gesture {
        if self.disabled {
            return Gesture::None;
        }
        if let Some(p) = event.position() {
            if !p.is_finite() {
                return self.route(Event::Cancel, false);
            }
            self.hover = hit;
        }
        match event {
            Event::Focus(false) | Event::Cancel => {
                if event == Event::Focus(false) {
                    self.focus = false;
                }
                self.hover = false;
                if std::mem::take(&mut self.captured) {
                    Gesture::Cancel
                } else {
                    Gesture::None
                }
            }
            Event::Focus(true) => {
                self.focus = true;
                Gesture::None
            }
            Event::Press(p) if hit && !self.captured => {
                self.captured = true;
                Gesture::Press(p)
            }
            Event::Move(p) if self.captured => Gesture::Drag(p),
            Event::Release(p) if self.captured => {
                self.captured = false;
                Gesture::Release(p)
            }
            Event::Step(n) if self.focus && !self.captured && n != 0 => Gesture::Step(n),
            Event::Activate if self.focus && !self.captured => Gesture::Activate,
            _ => Gesture::None,
        }
    }
}

// Common accessors are inherent so a consumer only needs the component
// and Event. Cancellation goes through the same path as capture loss.
macro_rules! control_input {
    () => {
        pub fn enabled(&self) -> bool {
            self.input.enabled()
        }
        pub fn focused(&self) -> bool {
            self.input.focused()
        }
        pub fn hovered(&self) -> bool {
            self.input.hovered()
        }
        pub fn pressed(&self) -> bool {
            self.input.pressed()
        }
        pub fn reduced_motion(&self) -> bool {
            self.input.reduced_motion()
        }

        /// Disabling a control clears focus and cancels any in-flight drag.
        pub fn set_enabled(&mut self, enabled: bool) {
            if self.enabled() == enabled {
                return;
            }
            if !enabled {
                let _ = self.interact(
                    $crate::optics::Rect::new(0., 0., 0., 0.),
                    $crate::controls::Event::Cancel,
                );
                self.input.focus = false;
                self.settle();
            }
            self.input.disabled = !enabled;
        }

        /// Remove interpolation without changing the value or committing a drag.
        pub fn set_reduced_motion(&mut self, reduced: bool) {
            self.input.reduced = reduced;
            if reduced {
                self.settle();
            }
        }
    };
}

mod button;
mod menu;
mod panel;
mod segmented;
mod slider;
mod surface;
mod switch;
mod tile;
pub use button::{GlassButton, GlassPanel};
pub use menu::{GlassMenu, MenuMarker};
pub use panel::{PanelPart, PanelRail, PanelStyle};
pub use segmented::{SegmentTrack, SegmentedControl};
pub use slider::{GlassSlider, Slider, SliderControl};
pub use surface::Surface;
pub use switch::GlassSwitch;
pub use tile::GlassTile;

#[cfg(feature = "drawing")]
pub(crate) mod paint;
#[cfg(feature = "drawing")]
pub use paint::{Paint, paint_controls};
