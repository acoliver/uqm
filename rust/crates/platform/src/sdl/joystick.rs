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

pub fn open(index: u32) -> Result<Box<dyn JoystickDevice>, String> {
    let handle = sdl2::init()?
        .joystick()?
        .open(index)
        .map_err(|error| error.to_string())?;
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
