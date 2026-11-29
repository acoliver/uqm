//! SDL2 input driver and resource-backed control configuration.
//!
//! This is the SDL boundary of input: it polls SDL, feeds the events to the
//! registered `InputControls` and keeps the configured gesture of every
//! control so the setup menu can show, clear and rebind them.

use std::ffi::{CStr, CString};

use super::session::InputSession;
use super::text::CharacterBuffer;
use crate::host::HostEvent;

use super::controls::InputControls;
use super::frames::{Target, FLIGHT_KEYS, MENU_KEYS, TEMPLATES};
use super::gesture::Gesture;
use super::keynames::{key_name, sdl2_keys};
use super::templates::bounded_template_name;
use crate::{io::Dir, resource::settings::Bindings};

pub(super) const ALTERNATES: usize = 2;
const MENU_NAMES: [&str; MENU_KEYS] = [
    "pause",
    "exit",
    "abort",
    "debug",
    "fullscreen",
    "up",
    "down",
    "left",
    "right",
    "select",
    "cancel",
    "special",
    "pageup",
    "pagedown",
    "home",
    "end",
    "zoomin",
    "zoomout",
    "delete",
    "backspace",
    "editcancel",
    "search",
    "next",
    "any",
];
const FLIGHT_NAMES: [&str; FLIGHT_KEYS] =
    ["up", "down", "left", "right", "weapon", "special", "escape"];

/// The longest gesture text a resource value holds.
const GESTURE_TEXT_MAX: usize = 38;

pub fn input_templates(input: &InputSession) -> [CString; TEMPLATES] {
    input
        .driver
        .borrow()
        .names
        .clone()
        .map(|name| CString::new(name).unwrap_or_else(|_| unreachable!("template NUL")))
}

pub fn rename_template(input: &InputSession, index: usize, name: &CStr) -> CString {
    let name = bounded_template_name(name);
    input.driver.borrow_mut().names[index] = name.to_string_lossy().into_owned();
    name
}

pub(super) struct DriverState {
    /// The controls the SDL events drive; set between init and uninit.
    initialized: bool,
    /// The gesture configured for each template, control and alternate.
    pub(super) configured: Vec<Option<Gesture>>,
    pub(super) devices: super::devices::Devices,
    pub(super) menu: super::menu_binding::MenuBindings,
    names: [String; TEMPLATES],
    mouse_button_down: bool,
    character_mode: bool,
    applied_character_mode: bool,
    characters: CharacterBuffer,
}

impl Default for DriverState {
    fn default() -> Self {
        Self::new()
    }
}

fn flight_target(template: usize, control: usize) -> Target {
    Target::Flight {
        template,
        key: control,
    }
}

fn resource_key(mut key: String) -> CString {
    key.truncate(GESTURE_TEXT_MAX);
    CString::new(key).unwrap_or_else(|_| panic!("control resource keys contain no NUL"))
}

fn flight_key(template: usize, name: &str, alternate: usize) -> CString {
    resource_key(format!("keys.{}.{name}.{}", template + 1, alternate + 1))
}

/// The gesture text of a resource string, if the resource exists.
fn resource_gesture(bindings: &Bindings, key: &CStr) -> Option<Option<Gesture>> {
    let spec = bindings.string(key.to_str().ok()?)?;
    Some(Gesture::parse(&spec))
}

impl DriverState {
    fn new() -> Self {
        Self {
            initialized: false,
            configured: Vec::new(),
            menu: Default::default(),
            devices: Default::default(),
            names: [const { String::new() }; TEMPLATES],
            mouse_button_down: false,
            character_mode: false,
            applied_character_mode: false,
            characters: CharacterBuffer::new(),
        }
    }

    fn control_index(template: i32, control: i32, alternate: i32) -> Option<usize> {
        let in_range =
            |value: i32, limit: usize| usize::try_from(value).ok().filter(|v| *v < limit);
        Some(
            (in_range(template, TEMPLATES)? * FLIGHT_KEYS + in_range(control, FLIGHT_KEYS)?)
                * ALTERNATES
                + in_range(alternate, ALTERNATES)?,
        )
    }

    fn register_flight_controls(&mut self, bindings: &Bindings, controls: &InputControls) {
        for template in 0..TEMPLATES {
            let key = resource_key(format!("keys.{}.name", template + 1));
            let name = resource_gesture_name(bindings, &key);
            self.names[template] = bounded_template_name(&name).to_string_lossy().into_owned();
            for (control, name) in FLIGHT_NAMES.iter().enumerate() {
                for alternate in 0..ALTERNATES {
                    let key = flight_key(template, name, alternate);
                    let index = (template * FLIGHT_KEYS + control) * ALTERNATES + alternate;
                    let Some(gesture) = resource_gesture(bindings, &key) else {
                        self.configured[index] = None;
                        continue;
                    };
                    self.configured[index] = gesture;
                    if let Some(gesture) = gesture {
                        controls.vcontrol(|vc| vc.bind(gesture, flight_target(template, control)));
                    }
                }
            }
        }
    }
}

/// The value of a string resource, empty when it is absent.
fn resource_gesture_name(bindings: &Bindings, key: &CStr) -> CString {
    key.to_str()
        .ok()
        .and_then(|key| bindings.string(key))
        .map_or_else(CString::default, |name| {
            CString::new(name).unwrap_or_else(|_| panic!("resource string contains NUL"))
        })
}

/// Why the input driver could not start.
#[derive(Debug)]
pub struct InputInitError(pub String);

impl std::fmt::Display for InputInitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for InputInitError {}

/// Start the driver: bring up SDL's joystick subsystem, load the configured
/// gestures and bind them to `controls`.
pub fn init_input(
    platform: &dyn crate::host::Platform,
    input: &InputSession,
    bindings: &mut Bindings,
    content: Option<&Dir>,
    config: Option<&Dir>,
) -> Result<(), InputInitError> {
    assert!(
        !input.driver.borrow().initialized,
        "input session already initialized"
    );
    let devices = platform.joysticks().map_err(InputInitError)?;
    let names = devices.names().map_err(InputInitError)?;
    install_controls(input, bindings, content, config);
    input.driver.borrow_mut().devices.subsystem = Some(devices);
    for index in 0..names.len() {
        if let Err(error) = input.attach_device(index as u32) {
            uninit_input(input, platform);
            return Err(error);
        }
    }
    Ok(())
}

fn install_controls(
    input: &InputSession,
    bindings: &mut Bindings,
    content: Option<&Dir>,
    config: Option<&Dir>,
) {
    input.start_callbacks();
    let controls = input.controls();
    let mut state = input.driver.borrow_mut();
    state.character_mode = false;
    controls.vcontrol(|vc| vc.init());
    state.configured = vec![None; TEMPLATES * FLIGHT_KEYS * ALTERNATES];
    load_index(bindings, content, c"menu.key", c"menu.");
    load_index(bindings, config, c"override.cfg", c"menu.");
    state.menu = super::menu_binding::MenuBindings::load(bindings, &MENU_NAMES);
    state.menu.register(controls);
    load_index(bindings, config, c"flight.cfg", c"keys.");
    if !bindings.has_key("keys.1.name") {
        load_index(bindings, content, c"uqm.key", c"keys.");
    }
    state.register_flight_controls(bindings, controls);
    controls.vcontrol(|vc| vc.reset_states());
    state.initialized = true;
}

/// Load a resource index from `dir`; an absent directory loads nothing.
fn load_index(bindings: &mut Bindings, dir: Option<&Dir>, file: &CStr, prefix: &CStr) {
    if let Some(dir) = dir {
        bindings.load_index(dir, file, Some(prefix));
    }
}

pub fn uninit_input(input: &InputSession, platform: &dyn crate::host::Platform) {
    input.retire_callbacks();
    if input.driver.borrow().applied_character_mode {
        platform.set_text_input(false);
    }
    input.reset_controls();
    input.controls().retire();
    *input.pacing_stats.borrow_mut() = Default::default();
    *input.driver.borrow_mut() = DriverState::new();
}

impl InputSession {
    pub fn enter_character_mode(&self) {
        let mut state = self.driver.borrow_mut();
        state.characters.clear();
        state.character_mode = true;
        self.vcontrol(|vc| vc.reset_states());
    }

    pub fn exit_character_mode(&self) {
        self.vcontrol(|vc| vc.reset_states());
        let mut state = self.driver.borrow_mut();
        state.character_mode = false;
        state.characters.clear();
    }

    pub fn next_character(&self) -> u32 {
        self.driver.borrow_mut().characters.next()
    }
    pub fn last_character(&self) -> u32 {
        self.driver.borrow().characters.last
    }
    pub fn mouse_button_down(&self) -> bool {
        self.driver.borrow().mouse_button_down
    }

    pub fn reset_controls(&self) {
        self.vcontrol(|vc| vc.reset_states());
        self.driver.borrow_mut().characters.clear();
    }

    pub fn begin_input_frame(&self) {
        self.vcontrol(|vc| vc.begin_frame());
    }
}

/// Keypad digits typed with NumLock on are characters, not controls, while
/// text is being entered.
fn is_numpad_character(event: &HostEvent, character_mode: bool) -> bool {
    match *event {
        HostEvent::KeyDown { key, numlock, .. } | HostEvent::KeyUp { key, numlock } => {
            character_mode
                && numlock
                && (sdl2_keys::SDLK_KP_1..=sdl2_keys::SDLK_KP_PERIOD).contains(&key)
        }
        _ => false,
    }
}

fn sync_text_input(state: &mut DriverState, platform: &dyn crate::host::Platform) {
    if state.character_mode && !state.applied_character_mode {
        state.applied_character_mode = true;
        platform.set_text_input(true);
    }
    if !state.character_mode && state.applied_character_mode {
        state.applied_character_mode = false;
        platform.set_text_input(false);
    }
}

/// Deliver one platform event to the registered controls.
pub fn process_input_event(
    input: &InputSession,
    platform: &dyn crate::host::Platform,
    event: &HostEvent,
) {
    if !input.driver.borrow().initialized {
        return;
    }
    let Some(event) = input.route_device_event(event) else {
        return;
    };
    let event = &event;
    let mut state = input.driver.borrow_mut();
    let controls = input.controls();
    if let HostEvent::MouseButton { down } = *event {
        state.mouse_button_down = down;
    }
    sync_text_input(&mut state, platform);
    if !is_numpad_character(event, state.character_mode) {
        controls.vcontrol(|vc| apply_event(vc, event));
    }
    if let HostEvent::TextInput(text) = event {
        state.characters.text_input(text.as_bytes());
    }
}

/// Apply one event to the bindings and remember the gestures worth rebinding.
fn apply_event(vc: &mut super::vcontrol::VControl, event: &HostEvent) {
    match *event {
        HostEvent::KeyDown {
            key, repeat: false, ..
        } => {
            vc.handle_key_down(key);
            vc.set_last_gesture(Gesture::Key(key));
        }
        HostEvent::KeyUp { key, .. } => vc.handle_key_up(key),
        HostEvent::JoyAxis { port, axis, value } => {
            vc.handle_joy_axis(port, axis, value);
            // Only a deliberate push is a gesture.
            if !(-15000..=15000).contains(&value) {
                vc.set_last_gesture(Gesture::JoyAxis {
                    port,
                    axis,
                    polarity: if value < 0 { -1 } else { 1 },
                });
            }
        }
        HostEvent::JoyHat { port, hat, state } => {
            vc.handle_joy_hat(port, hat, state);
            vc.set_last_gesture(Gesture::JoyHat {
                port,
                hat,
                dir: state,
            });
        }
        HostEvent::JoyButton {
            port,
            button,
            down: true,
        } => {
            vc.handle_joy_button(port, button, true);
            vc.set_last_gesture(Gesture::JoyButton { port, button });
        }
        HostEvent::JoyButton {
            port,
            button,
            down: false,
        } => vc.handle_joy_button(port, button, false),
        _ => {}
    }
}

/// The text the setup menu shows for a configured control.
pub fn control_name(input: &InputSession, template: i32, control: i32, alternate: i32) -> String {
    let state = input.driver.borrow_mut();
    let Some(index) = DriverState::control_index(template, control, alternate) else {
        crate::log_abi::log_message(
            crate::logging::LogLevel::Warning,
            "InterrogateInputState(): invalid control index",
        );
        return String::new();
    };
    match state.configured.get(index).copied().flatten() {
        Some(Gesture::Key(key)) => key_name(key).to_owned(),
        Some(Gesture::JoyButton { port, button }) => format!("[J{} B{}]", port as i32, button + 1),
        Some(Gesture::JoyAxis {
            port,
            axis,
            polarity,
        }) => format!(
            "[J{} A{} {}]",
            port as i32,
            axis,
            if polarity > 0 { '+' } else { '-' }
        ),
        Some(Gesture::JoyHat { port, hat, dir }) => format!("[J{} H{} {}]", port as i32, hat, dir),
        None => String::new(),
    }
}

/// Unbind a flight control alternate and forget its configured resource.
pub fn remove_input_state(
    input: &InputSession,
    bindings: &mut Bindings,
    template: i32,
    control: i32,
    alternate: i32,
) {
    let mut state = input.driver.borrow_mut();
    let Some(index) = DriverState::control_index(template, control, alternate) else {
        crate::log_abi::log_message(
            crate::logging::LogLevel::Warning,
            "RemoveInputState(): invalid control index",
        );
        return;
    };
    let (template, control, alternate) = (template as usize, control as usize, alternate as usize);
    if let Some(gesture) = state.configured[index] {
        let controls = input.controls();
        controls.vcontrol(|vc| vc.unbind(gesture, flight_target(template, control)));
    }
    state.configured[index] = None;
    bindings.remove(&flight_key(template, FLIGHT_NAMES[control], alternate).to_string_lossy());
}

/// Wait for the player to make a gesture and bind it to a flight control
/// alternate. `poll` runs one frame of the caller's loop between checks.
pub fn rebind_input_state(
    input: &InputSession,
    bindings: &mut Bindings,
    template: i32,
    control: i32,
    alternate: i32,
    mut poll: impl FnMut() -> bool,
) -> bool {
    let Some(index) = DriverState::control_index(template, control, alternate) else {
        return false;
    };
    let controls = input.controls();
    controls.vcontrol(|vc| vc.clear_gesture());
    let gesture = loop {
        if let Some(gesture) = controls.vcontrol(|vc| vc.last_gesture()) {
            break gesture;
        }
        if !poll() {
            return false;
        }
    };
    let (template, control, alternate) = (template as usize, control as usize, alternate as usize);
    let previous = input.driver.borrow().configured[index];
    if previous != Some(gesture) {
        if !controls.vcontrol(|vc| vc.bind(gesture, flight_target(template, control))) {
            return false;
        }
        // Release the prompt gesture and any held old binding before forgetting it.
        input.reset_controls();
        if let Some(previous) = previous {
            controls.vcontrol(|vc| vc.unbind(previous, flight_target(template, control)));
        }
    }
    input.driver.borrow_mut().configured[index] = Some(gesture);
    let key = flight_key(template, FLIGHT_NAMES[control], alternate);
    bindings.put_string(&key.to_string_lossy(), &gesture.to_string());
    true
}

#[cfg(test)]
#[path = "sdl_input_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "session_input_tests.rs"]
mod session_input_tests;
