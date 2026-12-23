//! Game controllers and joysticks for the `input` module: read once a frame
//! into the game's state, with their buttons in the standard layout's order
//! (A, B, X, Y, LB, RB, LT, RT, Back, Start, LS, RS, Up, Down, Left, Right,
//! Home) and their axes LX, LY, RX, RY (-1 to 1, down positive, as on the
//! web). A joystick's other buttons and axes come after those.

use crate::game::{Pad, STATE};

/// Read every controller now, keeping the last frame's buttons.
pub fn read() {
    let pads = now();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.pads_before = s.pads.iter().map(|p| p.buttons.clone()).collect();
        s.pads = pads;
    });
}

/// On this computer: gilrs (XInput and DirectInput on Windows, evdev on
/// Linux, IOKit on macOS), which maps known controllers to the standard layout.
#[cfg(all(not(target_arch = "wasm32"), feature = "game"))]
fn now() -> Vec<Pad> {
    use gilrs::{Axis, Button, Gilrs};
    use std::cell::RefCell;
    thread_local! {
        // None when the system has no controller support (it's tried once).
        static GILRS: RefCell<Option<Gilrs>> = RefCell::new(Gilrs::new().ok());
    }
    const BUTTONS: [Button; 17] = [
        Button::South,
        Button::East,
        Button::West,
        Button::North,
        Button::LeftTrigger,
        Button::RightTrigger,
        Button::LeftTrigger2,
        Button::RightTrigger2,
        Button::Select,
        Button::Start,
        Button::LeftThumb,
        Button::RightThumb,
        Button::DPadUp,
        Button::DPadDown,
        Button::DPadLeft,
        Button::DPadRight,
        Button::Mode,
    ];
    GILRS.with(|g| {
        let mut g = g.borrow_mut();
        let Some(g) = g.as_mut() else { return Vec::new() };
        // The events bring its state up to date.
        while g.next_event().is_some() {}
        g.gamepads()
            .filter(|(_, p)| p.is_connected())
            .map(|(_, p)| {
                let buttons = BUTTONS.iter().map(|b| p.button_data(*b).map_or(0.0, |d| d.value() as f64)).collect();
                // Up is negative on the web; gilrs has up positive.
                let axes = [(Axis::LeftStickX, 1.0), (Axis::LeftStickY, -1.0), (Axis::RightStickX, 1.0), (Axis::RightStickY, -1.0)]
                    .iter()
                    .map(|(a, sign)| p.axis_data(*a).map_or(0.0, |d| d.value() as f64 * sign))
                    .collect();
                Pad { name: p.name().to_string(), buttons, axes }
            })
            .collect()
    })
}

/// In a browser: the page's Gamepad API, as the JavaScript runtime reads it.
#[cfg(target_arch = "wasm32")]
fn now() -> Vec<Pad> {
    let Some(nav) = web_sys::window().map(|w| w.navigator()) else { return Vec::new() };
    let Ok(list) = nav.get_gamepads() else { return Vec::new() };
    let mut pads = Vec::new();
    for item in list.iter() {
        let Ok(p) = wasm_bindgen::JsCast::dyn_into::<web_sys::Gamepad>(item) else { continue };
        if !p.connected() {
            continue;
        }
        let buttons = p
            .buttons()
            .iter()
            .filter_map(|b| wasm_bindgen::JsCast::dyn_into::<web_sys::GamepadButton>(b).ok())
            .map(|b| b.value())
            .collect();
        let axes = p.axes().iter().map(|a| a.as_f64().unwrap_or(0.0)).collect();
        pads.push(Pad { name: p.id(), buttons, axes });
    }
    pads
}

/// A build with neither (no controllers to read).
#[cfg(all(not(target_arch = "wasm32"), not(feature = "game")))]
fn now() -> Vec<Pad> {
    Vec::new()
}
