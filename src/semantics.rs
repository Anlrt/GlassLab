//! Logical descriptions for a host accessibility adapter or headless tests.
//! Project the current input layer on demand. Keep a request's key and
//! action across frames, then check both against the latest projection.

use crate::optics::Rect;
use std::borrow::Cow;

/// Meaning and current value, independent of the visual material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Card,
    Button,
    Switch { on: bool },
    Slider { value: f32, min: f32, max: f32 },
    Dialog,
}

/// A host maps these requests to its ordinary input commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Focus,
    Activate,
    Increment,
    Decrement,
    Dismiss,
}

/// One entry in a flat snapshot. Use unique presentation keys for visible
/// nodes and point children at their containing dialog, if present.
/// Bounds are logical screen points in the same space as pointer input.
#[derive(Clone, Debug, PartialEq)]
pub struct Node<'a, K> {
    pub key: K,
    pub parent: Option<K>,
    pub role: Role,
    pub bounds: Rect,
    pub name: Cow<'a, str>,
    pub focused: bool,
    pub enabled: bool,
}

impl<'a, K> Node<'a, K> {
    pub fn new(key: K, role: Role, bounds: Rect, name: impl Into<Cow<'a, str>>) -> Self {
        Self {
            key,
            parent: None,
            role,
            bounds,
            name: name.into(),
            focused: false,
            enabled: true,
        }
    }

    /// Retain the visible part of a hit region. Empty, invalid and overscan
    /// regions are omitted, including those touching only the clip edge.
    pub fn clipped(mut self, clip: Rect) -> Option<Self> {
        let r = self.bounds;
        for b in [r, clip] {
            if !b.x.is_finite()
                || !b.y.is_finite()
                || !(b.x + b.width).is_finite()
                || !(b.y + b.height).is_finite()
            {
                return None;
            }
        }
        let x = r.x.max(clip.x);
        let y = r.y.max(clip.y);
        let width = (r.x + r.width).min(clip.x + clip.width) - x;
        let height = (r.y + r.height).min(clip.y + clip.height) - y;
        self.bounds = Rect::new(x, y, width, height);
        (width > 0. && height > 0.).then_some(self)
    }

    /// Disabled controls remain discoverable. Sliders advertise only the
    /// directions available at their current value.
    pub fn actions(&self) -> &'static [Action] {
        use Action::*;
        if !self.enabled {
            return &[];
        }
        match self.role {
            Role::Dialog => &[Dismiss],
            Role::Card | Role::Button | Role::Switch { .. } => &[Focus, Activate],
            Role::Slider { value, min, max } => {
                if !min.is_finite()
                    || !max.is_finite()
                    || min >= max
                    || !(min..=max).contains(&value)
                {
                    &[]
                } else if value == min {
                    &[Focus, Increment]
                } else if value == max {
                    &[Focus, Decrement]
                } else {
                    &[Focus, Increment, Decrement]
                }
            }
        }
    }
}
