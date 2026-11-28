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
