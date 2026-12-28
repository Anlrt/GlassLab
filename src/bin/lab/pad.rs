//! Bind physical gamepad buttons to the standalone lab's commands.
#[path = "../../../support/gamepad.rs"]
mod gamepad;
use gamepad::Action as Key;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Left,
    Right,
    Up,
    Down,
    Confirm,
    Back,
    Prev,
    Next,
    Reset,
    Toggle,
    Freeze,
    Step,
    ToggleLayers,
    ToggleOptics,
    Move(f32, f32),
}

impl From<Key> for Action {
    fn from(button: Key) -> Self {
        match button {
            Key::Left => Self::Left,
            Key::Right => Self::Right,
            Key::Up => Self::Up,
            Key::Down => Self::Down,
            Key::South => Self::Confirm,
            Key::East => Self::Back,
            Key::LeftShoulder => Self::Prev,
            Key::RightShoulder => Self::Next,
            Key::West => Self::Reset,
            Key::North => Self::Toggle,
            Key::RightStick => Self::Freeze,
            Key::LeftStick => Self::Step,
            Key::View => Self::ToggleLayers,
            Key::Menu => Self::ToggleOptics,
            Key::Move(x, y) => Self::Move(x, y),
        }
    }
}

#[derive(Default)]
pub struct Pad(gamepad::Pad);

impl Pad {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn connected(&self) -> bool {
        self.0.connected()
    }

    pub fn poll(&mut self, active: bool) -> Vec<Action> {
        self.0.poll(active).into_iter().map(Action::from).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_maps_physical_buttons_to_lab_commands() {
        assert_eq!(Action::from(Key::Menu), Action::ToggleOptics);
        assert_eq!(Action::from(Key::View), Action::ToggleLayers);
        assert_eq!(Action::from(Key::LeftStick), Action::Step);
        assert_eq!(Action::from(Key::RightStick), Action::Freeze);
        assert_eq!(Action::from(Key::South), Action::Confirm);
        assert_eq!(Action::from(Key::East), Action::Back);
        assert_eq!(Action::from(Key::Move(-0.2, 0.6)), Action::Move(-0.2, 0.6));
    }
}
