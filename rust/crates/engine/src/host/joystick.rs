//! A device registration retained and retired by its input session.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoystickInfo {
    pub instance: u32,
    pub name: String,
    pub axes: i32,
    pub buttons: i32,
    pub hats: i32,
}

/// Not `Send`: the adapter must close the device on the acquiring thread.
pub trait JoystickDevice {
    fn info(&self) -> &JoystickInfo;
}

/// The game-thread subsystem that owns enumeration and opens registrations.
pub trait Joysticks {
    fn names(&self) -> Result<Vec<String>, String>;
    fn open(&self, index: u32) -> Result<Box<dyn JoystickDevice>, String>;
}
pub(super) struct NoJoysticks;
impl Joysticks for NoJoysticks {
    fn names(&self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    fn open(&self, index: u32) -> Result<Box<dyn JoystickDevice>, String> {
        Err(format!("joystick {index} is unavailable"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_without_joysticks_enumerates_empty_and_rejects_every_slot() {
        let devices: Box<dyn Joysticks> = Box::new(NoJoysticks);
        assert!(devices.names().unwrap().is_empty());
        for index in [0, 1, u32::MAX] {
            let error = match devices.open(index) {
                Ok(_) => panic!("unavailable host opened joystick {index}"),
                Err(error) => error,
            };
            assert_eq!(error, format!("joystick {index} is unavailable"));
            assert!(devices.names().unwrap().is_empty());
        }
        drop(devices);
        assert!(NoJoysticks.names().unwrap().is_empty());
    }
}
