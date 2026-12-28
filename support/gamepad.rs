//! Optional Windows input shared by desktop hosts, independent of the UI library.
//! Keep one instance on the window thread. SDL owns no window in this app.
#[cfg(any(windows, test))]
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Action {
    Left,
    Right,
    Up,
    Down,
    South,
    East,
    LeftShoulder,
    RightShoulder,
    West,
    North,
    RightStick,
    LeftStick,
    View,
    Menu,
    Move(f32, f32),
}

// SDL_GamepadButton index, XINPUT_GAMEPAD_* mask, and physical control.
#[cfg(any(windows, test))]
const BUTTONS: &[(u8, u16, Action)] = &[
    (11, 1, Action::Up),
    (12, 2, Action::Down),
    (13, 4, Action::Left),
    (14, 8, Action::Right),
    (6, 0x10, Action::Menu),       // Start / Menu
    (4, 0x20, Action::View),       // View / Create
    (7, 0x40, Action::LeftStick),  // Left stick click
    (8, 0x80, Action::RightStick), // Right stick click
    (9, 0x100, Action::LeftShoulder),
    (10, 0x200, Action::RightShoulder),
    (0, 0x1000, Action::South),
    (1, 0x2000, Action::East),
    (2, 0x4000, Action::West),
    (3, 0x8000, Action::North),
];

#[cfg(any(windows, test))]
#[derive(Default)]
struct Keys {
    held: u16,
    taps: u16,
    axes: [i16; 4],
    repeat: Option<Instant>,
    armed: bool,
}

#[cfg(any(windows, test))]
impl Keys {
    fn set(&mut self, held: u16) {
        self.taps |= held & !self.held;
        self.held = held;
    }

    fn sample(
        &mut self,
        active: bool,
        now: Instant,
        out: &mut Vec<Action>,
        motion: &mut (f32, f32),
    ) {
        let mut taps = std::mem::take(&mut self.taps);
        let [lx, ly, rx, ry] = self.axes;
        let sticks = [stick(lx, ly), stick(rx, ry)];
        // Wait for a neutral sample on connection and after losing focus.
        if !active || !self.armed {
            self.armed = active && self.held == 0 && sticks == [(0., 0.); 2];
            self.repeat = None;
            return;
        }
        let directions = self.held & 15;
        if directions == 0 {
            self.repeat = None;
        } else if taps & directions != 0 {
            self.repeat = Some(now + Duration::from_millis(365));
        } else if self.repeat.is_some_and(|t| t <= now) {
            taps |= directions;
            self.repeat = Some(now + Duration::from_millis(90));
        }
        for &(_, mask, action) in BUTTONS {
            if taps & mask != 0 {
                out.push(action);
            }
        }
        // One cursor even with several pads. Never sum their speeds.
        for (x, y) in sticks {
            if x * x + y * y > motion.0 * motion.0 + motion.1 * motion.1 {
                *motion = (x, y);
            }
        }
    }
}

#[cfg(any(windows, test))]
fn stick(x: i16, y: i16) -> (f32, f32) {
    const DEAD: f32 = 0.21;
    // The entire square lies inside the radial dead zone, including its
    // corners. Leave the exact hypot test in place near the boundary.
    if x.unsigned_abs() <= 4096 && y.unsigned_abs() <= 4096 {
        return (0., 0.);
    }
    let (x, y) = (x as f32 / 32767., y as f32 / 32767.);
    let radius = x.hypot(y);
    if radius <= DEAD {
        return (0., 0.);
    }
    let gain = (radius.min(1.) - DEAD) / (1. - DEAD) / radius;
    (x * gain, y * gain)
}

pub struct Pad {
    #[cfg(windows)]
    backend: windows::Backend,
}

impl Default for Pad {
    fn default() -> Self {
        Self::new()
    }
}

impl Pad {
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            backend: windows::Backend::new(),
        }
    }
    pub fn connected(&self) -> bool {
        #[cfg(windows)]
        {
            self.backend.connected()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
    pub fn poll(&mut self, active: bool) -> Vec<Action> {
        #[cfg(windows)]
        {
            self.backend.poll(active)
        }
        #[cfg(not(windows))]
        {
            let _ = active;
            Vec::new()
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ffi::{c_char, c_void};
    use std::ptr::null_mut;
    type Handle = *mut c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(name: *const u16, file: Handle, flags: u32) -> Handle;
        fn GetProcAddress(module: Handle, name: *const c_char) -> Handle;
        fn FreeLibrary(module: Handle) -> i32;
    }
    #[link(name = "xinput")]
    unsafe extern "system" {
        fn XInputGetState(slot: u32, state: *mut XState) -> u32;
    }
    #[repr(C)]
    #[derive(Default)]
    struct XState {
        packet: u32,
        buttons: u16,
        triggers: [u8; 2],
        lx: i16,
        ly: i16,
        rx: i16,
        ry: i16,
    }
    struct Library(Handle);
    impl Drop for Library {
        fn drop(&mut self) {
            // SAFETY: constructed only for a successful LoadLibraryExW.
            unsafe {
                FreeLibrary(self.0);
            }
        }
    }

    // SDL3 SDL_Event is a 128-byte union. Read only the fields of the current event.
    #[repr(C, align(8))]
    struct Event {
        kind: u32,
        reserved: u32,
        timestamp: u64,
        id: u32,
        control: u8,
        pad: [u8; 3],
        axis_value: i16,
        unused: [u8; 102],
    }
    const _: () = assert!(size_of::<Event>() == 128 && size_of::<XState>() == 16);
    const INIT_GAMEPAD: u32 = 0x2000;
    struct Sdl {
        _library: Library,
        poll: unsafe extern "C" fn(*mut Event) -> bool,
        open: unsafe extern "C" fn(u32) -> Handle,
        close: unsafe extern "C" fn(Handle),
        quit: unsafe extern "C" fn(u32),
    }
    impl Sdl {
        fn load() -> Option<Self> {
            let file: Vec<_> = "SDL3.dll\0".encode_utf16().collect();
            // SAFETY: restrict loading to the application directory and System32.
            // Resolve every SDL3 symbol and pin its module until all devices close.
            unsafe {
                let module = LoadLibraryExW(file.as_ptr(), null_mut(), 0x200 | 0x800);
                if module.is_null() {
                    return None;
                }
                let library = Library(module);
                macro_rules! function {
                    ($name:literal,$ty:ty) => {{
                        let ptr = GetProcAddress(module, $name.as_ptr());
                        if ptr.is_null() {
                            return None;
                        }
                        std::mem::transmute::<Handle, $ty>(ptr)
                    }};
                }
                let ready = function!(c"SDL_SetMainReady", unsafe extern "C" fn());
                let init = function!(c"SDL_InitSubSystem", unsafe extern "C" fn(u32) -> bool);
                let hint = function!(
                    c"SDL_SetHint",
                    unsafe extern "C" fn(*const c_char, *const c_char) -> bool
                );
                let api = Self {
                    _library: library,
                    poll: function!(c"SDL_PollEvent", unsafe extern "C" fn(*mut Event) -> bool),
                    open: function!(c"SDL_OpenGamepad", unsafe extern "C" fn(u32) -> Handle),
                    close: function!(c"SDL_CloseGamepad", unsafe extern "C" fn(Handle)),
                    quit: function!(c"SDL_QuitSubSystem", unsafe extern "C" fn(u32)),
                };
                ready();
                // winit drives the Win32 message loop.
                hint(c"SDL_WINDOWS_ENABLE_MESSAGELOOP".as_ptr(), c"0".as_ptr());
                if init(INIT_GAMEPAD) { Some(api) } else { None }
            }
        }
    }
    pub(super) struct Backend {
        sdl: Option<Sdl>,
        devices: Vec<(u32, Handle, Keys)>,
        scan: Instant,
    }
    impl Backend {
        pub(super) fn new() -> Self {
            Self {
                sdl: Sdl::load(),
                devices: Vec::new(),
                scan: Instant::now(),
            }
        }
        pub(super) fn connected(&self) -> bool {
            !self.devices.is_empty()
        }
        pub(super) fn poll(&mut self, active: bool) -> Vec<Action> {
            let now = Instant::now();
            let mut out = Vec::new();
            let mut motion = (0., 0.);
            if let Some(api) = &self.sdl {
                // SAFETY: SDL fills the tagged union. All accesses are limited
                // to the current tag, all handles belong to this SDL instance.
                unsafe {
                    let mut e: Event = std::mem::zeroed();
                    while (api.poll)(&mut e) {
                        if !(0x650..=0x654).contains(&e.kind) {
                            continue;
                        }
                        let slot = self.devices.iter().position(|dev| dev.0 == e.id);
                        if e.kind == 0x653 && slot.is_none() {
                            let handle = (api.open)(e.id);
                            if !handle.is_null() {
                                self.devices.push((e.id, handle, Keys::default()));
                            }
                        } else if let Some(i) = slot {
                            let keys = &mut self.devices[i].2;
                            match e.kind {
                                0x650 if e.control < 4 => {
                                    keys.axes[e.control as usize] = e.axis_value
                                }
                                0x651 | 0x652 => {
                                    if let Some(&(_, mask, _)) =
                                        BUTTONS.iter().find(|b| b.0 == e.control)
                                    {
                                        keys.set(if e.kind == 0x651 {
                                            keys.held | mask
                                        } else {
                                            keys.held & !mask
                                        });
                                    }
                                }
                                0x654 => (api.close)(self.devices.swap_remove(i).1),
                                _ => {}
                            }
                        }
                    }
                }
            } else {
                // XInput queries for unused slots are relatively costly.
                let button_mask = BUTTONS.iter().fold(0, |mask, b| mask | b.1);
                for id in 0..4 {
                    let slot = self.devices.iter().position(|dev| dev.0 == id);
                    if slot.is_none() && now < self.scan {
                        continue;
                    }
                    let mut s = XState::default();
                    // SAFETY: valid user index and writable XINPUT_STATE.
                    if unsafe { XInputGetState(id, &mut s) } == 0 {
                        let i = slot.unwrap_or_else(|| {
                            self.devices.push((id, null_mut(), Keys::default()));
                            self.devices.len() - 1
                        });
                        let keys = &mut self.devices[i].2;
                        keys.set(s.buttons & button_mask);
                        keys.axes = [s.lx, s.ly.saturating_neg(), s.rx, s.ry.saturating_neg()];
                    } else if let Some(i) = slot {
                        self.devices.swap_remove(i);
                    }
                }
                if now >= self.scan {
                    self.scan = now + Duration::from_millis(500);
                }
            }
            for (_, _, keys) in &mut self.devices {
                keys.sample(active, now, &mut out, &mut motion);
            }
            if motion != (0., 0.) {
                out.push(Action::Move(motion.0, motion.1));
            }
            out
        }
    }
    impl Drop for Backend {
        fn drop(&mut self) {
            if let Some(api) = &self.sdl {
                // SAFETY: Close each remaining handle once, then release the
                // gamepad subsystem before the library unloads.
                unsafe {
                    for (_, handle, _) in self.devices.drain(..) {
                        (api.close)(handle);
                    }
                    (api.quit)(INIT_GAMEPAD);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edge_repeat_and_focus() {
        let mut keys = Keys::default();
        let start = Instant::now();
        let mut poll = |mask, active, ms| {
            let mut out = vec![];
            keys.set(mask);
            keys.sample(
                active,
                start + Duration::from_millis(ms),
                &mut out,
                &mut (0., 0.),
            );
            out
        };
        assert!(poll(0, true, 0).is_empty());
        assert_eq!(poll(0x1001, true, 1), [Action::Up, Action::South]);
        assert!(poll(0x1001, true, 360).is_empty());
        assert_eq!(poll(0x1001, true, 370), [Action::Up]);
        assert!(poll(0x1001, true, 459).is_empty());
        assert_eq!(poll(0x1001, true, 460), [Action::Up]);
        assert!(poll(0x4000, false, 470).is_empty());
        assert!(poll(0x4000, true, 480).is_empty());
        assert!(poll(0, true, 490).is_empty());
        assert_eq!(poll(0x4000, true, 500), [Action::West]);
        assert_eq!(poll(0x80, true, 1010), [Action::RightStick]);
        assert_eq!(poll(0x40, true, 1020), [Action::LeftStick]);
        assert!(poll(0x40, true, 1470).is_empty());
        assert!(BUTTONS.contains(&(6, 0x10, Action::Menu)));
        assert_eq!(poll(0x10, true, 1480), [Action::Menu]);
        assert!(poll(0x10, true, 2000).is_empty());
    }

    #[test]
    fn quick_tap_and_stick() {
        let mut keys = Keys {
            armed: true,
            ..Keys::default()
        };
        keys.set(0x200);
        keys.set(0);
        keys.axes = [-3000, 3500, 32767, 32767];
        let mut out = vec![];
        let mut motion = (0., 0.);
        keys.sample(true, Instant::now(), &mut out, &mut motion);
        assert_eq!(out, [Action::RightShoulder]);
        assert_eq!(stick(3000, 3500), (0., 0.));
        assert!((motion.0 - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.0001);
        assert_eq!(motion.0, motion.1);
        assert_eq!(stick(i16::MIN, 0), (-1., 0.));
    }
}
