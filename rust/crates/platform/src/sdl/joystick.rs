//! SDL joystick registrations, confined to the SDL owner thread.
use uqm_engine::host::{JoystickDevice, JoystickInfo};

struct Device {
    _handle: sdl2::joystick::Joystick,
    info: JoystickInfo,
    owner: uqm_engine::threading::affinity::ThreadAffinity,
}

impl JoystickDevice for Device {
    fn info(&self) -> &JoystickInfo {
        &self.info
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        assert!(self.owner.is_current(), "joystick retired off owner thread");
    }
}

struct Subsystem(sdl2::JoystickSubsystem);

pub fn start() -> Result<Box<dyn uqm_engine::host::Joysticks>, String> {
    let subsystem = sdl2::init()?.joystick()?;
    subsystem.set_event_state(true);
    Ok(Box::new(Subsystem(subsystem)))
}
impl uqm_engine::host::Joysticks for Subsystem {
    fn names(&self) -> Result<Vec<String>, String> {
        (0..self.0.num_joysticks()?)
            .map(|index| {
                self.0
                    .name_for_index(index)
                    .map_err(|error| error.to_string())
            })
            .collect()
    }
    fn open(&self, index: u32) -> Result<Box<dyn JoystickDevice>, String> {
        let handle = self.0.open(index).map_err(|error| error.to_string())?;
        let info = JoystickInfo {
            instance: handle.instance_id(),
            name: handle.name(),
            axes: handle.num_axes() as i32,
            buttons: handle.num_buttons() as i32,
            hats: handle.num_hats() as i32,
        };
        Ok(Box::new(Device {
            _handle: handle,
            info,
            owner: uqm_engine::threading::affinity::ThreadAffinity::current(),
        }))
    }
}

#[cfg(test)]
#[path = "joystick_tests.rs"]
mod tests;
