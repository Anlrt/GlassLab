use crate::controls::Event;

/// Deliver an input to exactly one layer. Discard `Blocked` without retrying
/// another layer, even if a dialog closed during dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputLayer<M> {
    Base,
    Modal(M),
    Blocked,
}

/// Identifies one exit animation within its originating [ModalStack].
/// A completion from an interrupted close cannot pop a reopened dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloseToken(u64);

/// The layer revealed by a completed close and its validated focus target.
/// A missing key means the revealed layer should have no focused control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusRestore<M, K> {
    pub layer: InputLayer<M>,
    pub key: Option<K>,
}

struct Frame<M, K> {
    id: M,
    opener: Option<K>,
}

#[derive(Default, PartialEq)]
enum Pointer {
    #[default]
    Idle,
    Pressed,
    Suppressed,
}

/// Host-owned single-pointer gate above a base screen and nested dialogs.
/// Each frame remembers the stable focus key in the layer immediately below.
/// Animations, geometry, controls and their capture state belong to the host.
///
/// On each successful open or close request, cancel **local** gestures in the
/// departing layer (e.g. send [Event::Cancel] to its router). Keep feeding
/// physical events to this stack, including releases outside the dialog.
///
/// ```
/// use glass_lab::{controls::Event, optics::Vec2, routing::{ModalStack, InputLayer}};
/// let mut stack = ModalStack::default();
/// let p = Vec2::ZERO;
/// assert_eq!(stack.route(Event::Press(p)), InputLayer::Base);
/// assert!(stack.open("details", Some(42)));
/// // Cancel the base controls here. The old release cannot click the dialog.
/// assert_eq!(stack.route(Event::Release(p)), InputLayer::Blocked);
/// let close = stack.begin_close().unwrap();
/// assert_eq!(stack.owner(), InputLayer::Blocked);
/// // At the end of the animation, or immediately for reduced motion.
/// let restore = stack.finish_close(close, |k| [1, 42].contains(&k), Some(1)).unwrap();
/// assert_eq!(restore.layer, InputLayer::Base);
/// assert_eq!(restore.key, Some(42));
/// ```
pub struct ModalStack<M, K> {
    frames: Vec<Frame<M, K>>,
    closing: Option<CloseToken>,
    serial: u64,
    pointer: Pointer,
}

impl<M, K> Default for ModalStack<M, K> {
    fn default() -> Self {
        Self {
            frames: Vec::new(),
            closing: None,
            serial: 0,
            pointer: Pointer::Idle,
        }
    }
}

impl<M: Copy + Eq, K: Copy> ModalStack<M, K> {
    /// Topmost frame to paint, including an outgoing dialog.
    pub fn top(&self) -> Option<M> {
        self.frames.last().map(|frame| frame.id)
    }

    /// Layer whose model should supply focus candidates to [Self::finish_close].
    /// Returns `None` if there is no dialog.
    pub fn parent(&self) -> Option<InputLayer<M>> {
        let (_, below) = self.frames.split_last()?;
        Some(
            below
                .last()
                .map_or(InputLayer::Base, |frame| InputLayer::Modal(frame.id)),
        )
    }

    /// The current exit, if any. Hosts with asynchronous completions should
    /// retain the token returned by [Self::begin_close] with that animation.
    pub fn closing(&self) -> Option<CloseToken> {
        self.closing
    }

    /// Destination for commands such as keyboard, gamepad and scroll actions.
    /// The opening dialog owns input immediately. An exiting one shields
    /// everything below until [Self::finish_close] accepts its token.
    pub fn owner(&self) -> InputLayer<M> {
        if self.closing.is_some() {
            InputLayer::Blocked
        } else {
            self.top().map_or(InputLayer::Base, InputLayer::Modal)
        }
    }

    /// Push a unique dialog, or reverse its exit without changing its opener.
    /// While closing, only the same dialog may reopen.
    #[must_use = "cancel local capture and focus the dialog when open succeeds"]
    pub fn open(&mut self, id: M, opener: Option<K>) -> bool {
        if self.closing.is_some() {
            if self.top() != Some(id) {
                return false;
            }
            self.closing = None;
        } else {
            if self.frames.iter().any(|frame| frame.id == id) {
                return false;
            }
            self.frames.push(Frame { id, opener });
        }
        self.suppress_press();
        true
    }

    /// Start closing the top dialog. Repeated requests and an empty stack
    /// return `None`. Cancel the dialog's local capture on success.
    #[must_use = "cancel local capture and finish this close when the exit settles"]
    pub fn begin_close(&mut self) -> Option<CloseToken> {
        if self.frames.is_empty() || self.closing.is_some() {
            return None;
        }
        self.suppress_press();
        self.serial = self.serial.wrapping_add(1);
        self.closing = Some(CloseToken(self.serial));
        self.closing
    }

    /// Pop once for the matching exit. Validate the original opener against
    /// the revealed layer's current model, then try the host's fallback key
    /// (e.g. [crate::collection::Collection::focused]). If neither survives,
    /// return an empty focus. A stale completion returns `None` with no change.
    pub fn finish_close(
        &mut self,
        token: CloseToken,
        mut available: impl FnMut(K) -> bool,
        fallback: Option<K>,
    ) -> Option<FocusRestore<M, K>> {
        if self.closing != Some(token) {
            return None;
        }
        let opener = self.frames.pop()?.opener;
        self.closing = None;
        Some(FocusRestore {
            layer: self.owner(),
            key: opener.into_iter().chain(fallback).find(|&k| available(k)),
        })
    }

    fn suppress_press(&mut self) {
        if self.pointer == Pointer::Pressed {
            self.pointer = Pointer::Suppressed;
        }
    }

    /// Call once per physical event, before hit testing or mapping coordinates.
    /// A press that crosses an ownership change, or starts during an exit, is
    /// suppressed through release. Send [Event::Cancel] on physical capture
    /// loss or `Event::Focus(false)` on deactivation to reset the sequence.
    pub fn route(&mut self, event: Event) -> InputLayer<M> {
        let owner = self.owner();
        match event {
            Event::Cancel | Event::Focus(false) => self.pointer = Pointer::Idle,
            Event::Press(_) if self.pointer != Pointer::Idle => return InputLayer::Blocked,
            Event::Press(_) => {
                self.pointer = if owner == InputLayer::Blocked {
                    Pointer::Suppressed
                } else {
                    Pointer::Pressed
                };
            }
            Event::Move(_) if self.pointer == Pointer::Suppressed => return InputLayer::Blocked,
            Event::Release(_) => {
                let Pointer::Pressed = std::mem::take(&mut self.pointer) else {
                    return InputLayer::Blocked;
                };
            }
            _ => {}
        }
        owner
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::optics::Vec2;
    use InputLayer::*;

    #[test]
    fn nested_exits_restore_one_layer_at_a_time_by_stable_key() {
        let mut stack = ModalStack::default();
        assert!(stack.begin_close().is_none());
        assert_eq!(stack.parent(), None);
        assert!(stack.open(1, Some("tile")));
        assert!(stack.open(2, Some("edit")));
        assert_eq!(stack.parent(), Some(Modal(1)));
        assert!(!stack.open(1, None));
        assert_eq!(stack.route(Event::Activate), Modal(2));
        let second = stack.begin_close().unwrap();
        assert_eq!(stack.top(), Some(2));
        assert_eq!(stack.route(Event::Step(1)), Blocked);
        assert!(!stack.open(3, None));
        assert!(stack.begin_close().is_none());
        assert_eq!(
            stack.finish_close(second, |k| ["cancel", "edit"].contains(&k), Some("cancel")),
            Some(FocusRestore {
                layer: Modal(1),
                key: Some("edit"),
            })
        );
        assert_eq!(stack.owner(), Modal(1));
        assert_eq!(stack.parent(), Some(Base));
        let first = stack.begin_close().unwrap();
        assert_eq!(
            stack.finish_close(first, |k| k == "nearby", Some("nearby")),
            Some(FocusRestore {
                layer: Base,
                key: Some("nearby"),
            })
        );
        assert_eq!(stack.owner(), Base);
        assert!(stack.finish_close(first, |_| true, None).is_none());
    }

    #[test]
    fn reversed_exit_preserves_opener_and_rejects_late_completion() {
        let mut stack = ModalStack::default();
        assert!(stack.open("audio", Some(7)));
        let interrupted = stack.begin_close().unwrap();
        assert!(stack.open("audio", Some(1)));
        assert_eq!(stack.owner(), Modal("audio"));
        let current = stack.begin_close().unwrap();
        assert!(stack.finish_close(interrupted, |_| true, None).is_none());
        assert_eq!(stack.owner(), Blocked);
        let restored = stack.finish_close(current, |_| true, Some(1)).unwrap();
        assert_eq!(restored.key, Some(7));

        assert!(stack.open("audio", Some(7)));
        let token = stack.begin_close().unwrap();
        let restored = stack.finish_close(token, |_| false, Some(1)).unwrap();
        assert_eq!(restored.key, None);
    }

    #[test]
    fn no_pointer_sequence_can_change_layers_even_across_instant_motion() {
        let mut stack = ModalStack::<_, usize>::default();
        let p = Vec2::ZERO;
        assert_eq!(stack.route(Event::Press(p)), Base);
        assert!(stack.open(1, None));
        assert_eq!(stack.route(Event::Move(p)), Blocked);
        assert_eq!(stack.route(Event::Release(p)), Blocked);
        assert_eq!(stack.route(Event::Press(p)), Modal(1));
        let close = stack.begin_close().unwrap();
        assert!(stack.open(1, None));
        assert!(stack.finish_close(close, |_| true, None).is_none());
        assert_eq!(stack.route(Event::Release(p)), Blocked);
        let close = stack.begin_close().unwrap();
        assert_eq!(stack.route(Event::Press(p)), Blocked);
        stack.finish_close(close, |_| false, None).unwrap();
        assert_eq!(stack.route(Event::Move(p)), Blocked);
        assert_eq!(stack.route(Event::Release(p)), Blocked);
        for cancel in [Event::Cancel, Event::Focus(false)] {
            assert_eq!(stack.route(Event::Press(p)), Base);
            assert_eq!(stack.route(cancel), Base);
            assert_eq!(stack.route(Event::Release(p)), Blocked);
        }
        assert_eq!(stack.route(Event::Press(p)), Base);
        assert_eq!(stack.route(Event::Release(p)), Base);
    }
}
