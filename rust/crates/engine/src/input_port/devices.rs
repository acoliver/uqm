//! Resolve transient platform instance IDs to persisted binding slots.
use super::{
    frames::{Target, FLIGHT_KEYS},
    sdl_input::ALTERNATES,
    session::InputSession,
    vcontrol::VControl,
};
use crate::host::{HostEvent, JoystickDevice, Joysticks};

pub(super) struct Devices {
    slots: Vec<Option<Box<dyn JoystickDevice>>>,
    pub(super) subsystem: Option<Box<dyn Joysticks>>,
}

impl Default for Devices {
    fn default() -> Self {
        Self {
            slots: (0..VControl::MAX_JOYSTICKS).map(|_| None).collect(),
            subsystem: None,
        }
    }
}

impl Devices {
    fn slot(&self, instance: u32) -> Option<u32> {
        self.slots
            .iter()
            .position(|device| {
                device
                    .as_ref()
                    .is_some_and(|device| device.info().instance == instance)
            })
            .map(|slot| slot as u32)
    }
}

impl InputSession {
    pub(super) fn attach_device(&self, index: u32) -> Result<(), super::sdl_input::InputInitError> {
        let device = self
            .driver
            .borrow()
            .devices
            .subsystem
            .as_ref()
            .unwrap_or_else(|| panic!("joystick subsystem not acquired"))
            .open(index)
            .map_err(super::sdl_input::InputInitError)?;
        self.register_device(device);
        Ok(())
    }

    pub(super) fn register_device(&self, device: Box<dyn JoystickDevice>) {
        let info = device.info();
        let mut state = self.driver.borrow_mut();
        if state.devices.slot(info.instance).is_some() {
            return;
        }
        let Some(slot) = state.devices.slots.iter().position(Option::is_none) else {
            return;
        };
        self.vcontrol(|vc| {
            vc.init_joystick(
                slot as u32,
                info.name.clone(),
                info.axes,
                info.buttons,
                info.hats,
            )
        })
        .unwrap_or_else(|error| panic!("registered joystick: {error}"));
        state.devices.slots[slot] = Some(device);
        // Configured gestures remain parsed even when their device is unplugged.
        state.menu.register(self.controls());
        self.vcontrol(|vc| {
            for (index, gesture) in state.configured.iter().enumerate() {
                if let Some(gesture) = gesture {
                    vc.bind(
                        *gesture,
                        Target::Flight {
                            template: index / (FLIGHT_KEYS * ALTERNATES),
                            key: index / ALTERNATES % FLIGHT_KEYS,
                        },
                    );
                }
            }
        });
    }

    pub(super) fn route_device_event(&self, event: &HostEvent) -> Option<HostEvent> {
        match *event {
            HostEvent::JoyAdded { index } => {
                if let Err(error) = self.attach_device(index) {
                    crate::log_abi::log_message(
                        crate::logging::LogLevel::Warning,
                        &format!("Joystick attach: {error}"),
                    );
                }
                None
            }
            HostEvent::JoyRemoved { instance } => {
                let mut state = self.driver.borrow_mut();
                if let Some(slot) = state.devices.slot(instance) {
                    self.vcontrol(|vc| vc.uninit_joystick(slot))
                        .unwrap_or_else(|error| panic!("registered joystick removal: {error}"));
                    state.devices.slots[slot as usize] = None;
                }
                None
            }
            HostEvent::JoyAxis { port, axis, value } => Some(HostEvent::JoyAxis {
                port: self.driver.borrow().devices.slot(port)?,
                axis,
                value,
            }),
            HostEvent::JoyHat { port, hat, state } => Some(HostEvent::JoyHat {
                port: self.driver.borrow().devices.slot(port)?,
                hat,
                state,
            }),
            HostEvent::JoyButton { port, button, down } => Some(HostEvent::JoyButton {
                port: self.driver.borrow().devices.slot(port)?,
                button,
                down,
            }),
            _ => Some(event.clone()),
        }
    }
}
