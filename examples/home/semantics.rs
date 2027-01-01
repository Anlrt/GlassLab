//! On-demand snapshot of the active shelf or the topmost dialog.
use super::{
    AUDIO_ROWS, Action, GlassButton, GlassSlider, Home, Input, InputLayer, Overlay, Vec2, art,
};
use glass_lab::semantics::{Action as Request, Node, Role};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Card { library: bool, id: usize },
    Dialog(Overlay),
    Control(Overlay, Action),
}

impl Home {
    pub(super) fn semantics(&self) -> Vec<Node<'static, Target>> {
        let overlay = match self.modals.owner() {
            InputLayer::Blocked => return Vec::new(),
            InputLayer::Base => {
                let list = &self.active().list;
                return list
                    .visible()
                    .filter_map(|(id, rect)| {
                        let key = Target::Card {
                            library: self.library,
                            id,
                        };
                        let mut node = Node::new(key, Role::Card, rect, art::title(id));
                        node.focused = self.selected() == Some(id);
                        node.enabled = !self.dragging_shelf && self.header.captured().is_none();
                        node.clipped(list.viewport())
                    })
                    .collect();
            }
            InputLayer::Modal(overlay) => overlay,
        };

        let name = match overlay {
            Overlay::Audio => "Звук".into(),
            Overlay::Details(id) => art::title(id),
            Overlay::Quit => "Закрыть приложение?".into(),
        };
        let parent = Target::Dialog(overlay);
        let panel = self.overlay_bounds();
        let Some(dialog) = Node::new(parent, Role::Dialog, panel, name).clipped(self.screen())
        else {
            return Vec::new();
        };
        let clip = dialog.bounds;
        let mut nodes = vec![dialog];
        if !self.controls_visible() {
            return nodes;
        }
        let target = self.overlay_target();
        let origin = panel.center() - 0.5 * Vec2::new(target.width, target.height);
        for action in (0..AUDIO_ROWS.len())
            .map(Action::Channel)
            .chain([Action::Dismiss, Action::Accept])
        {
            let Some(mut rect) = self.popup.bounds(action) else {
                continue;
            };
            rect.x += origin.x;
            rect.y += origin.y;
            let (name, role, enabled) = if let Some(button) = self.popup.get::<GlassButton>(action)
            {
                (button.label(), Role::Button, button.enabled())
            } else if let Action::Channel(i) = action
                && let Some(s) = self.popup.get::<GlassSlider>(action)
            {
                (
                    AUDIO_ROWS[i],
                    Role::Slider {
                        value: s.preview(),
                        min: 0.,
                        max: 1.,
                    },
                    s.enabled(),
                )
            } else {
                continue;
            };
            let mut node = Node::new(Target::Control(overlay, action), role, rect, name);
            node.parent = Some(parent);
            node.focused = self.popup.focused() == Some(action);
            node.enabled = enabled && self.popup.captured().is_none();
            nodes.extend(node.clipped(clip));
        }
        nodes
    }

    /// Verify the key and permission again before dispatch. In particular,
    /// Accept on a favorite dialog can never accept the quit dialog.
    pub(super) fn perform_semantic(&mut self, key: Target, request: Request) -> bool {
        if !self
            .semantics()
            .iter()
            .any(|n| n.key == key && n.actions().contains(&request))
        {
            return false;
        }
        match key {
            Target::Card { id, .. } => {
                if !self.active_mut().list.focus(id) {
                    return false;
                }
            }
            Target::Control(_, action) => {
                self.popup.focus(Some(action));
                if self.popup.focused() != Some(action) {
                    return false;
                }
            }
            Target::Dialog(_) => {}
        }
        self.input(match request {
            Request::Focus => return true,
            Request::Activate => Input::Confirm,
            Request::Increment => Input::Right,
            Request::Decrement => Input::Left,
            Request::Dismiss => Input::Back,
        });
        true
    }
}
