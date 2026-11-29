use sdl2::sys;
use uqm_engine::{
    host::Platform,
    input::{frames::*, InputSession},
    input_port::sdl_input::{init_input, process_input_event, uninit_input},
    resource::settings::Bindings,
};

struct VirtualPad {
    index: i32,
    handle: *mut sys::SDL_Joystick,
    detached: bool,
}
impl VirtualPad {
    fn attach() -> Self {
        // SAFETY: this fixture holds SDL_TEST_LOCK and the SDL joystick subsystem.
        let index = unsafe {
            sys::SDL_JoystickAttachVirtual(
                sys::SDL_JoystickType::SDL_JOYSTICK_TYPE_GAMECONTROLLER,
                2,
                2,
                1,
            )
        };
        assert!(index >= 0, "virtual joystick: {}", sdl2::get_error());
        // SAFETY: attachment returned an available index on the SDL owner thread.
        let handle = unsafe { sys::SDL_JoystickOpen(index) };
        assert!(
            !handle.is_null(),
            "open virtual joystick: {}",
            sdl2::get_error()
        );
        Self {
            index,
            handle,
            detached: false,
        }
    }
    fn axis(&self, value: i16) {
        assert_eq!(
            // SAFETY: the fixture owns this open virtual joystick on its SDL thread.
            unsafe { sys::SDL_JoystickSetVirtualAxis(self.handle, 0, value) },
            0
        );
    }
    fn up_and_fire(&self) {
        assert_eq!(
            // SAFETY: the fixture owns this open virtual joystick on its SDL thread.
            unsafe { sys::SDL_JoystickSetVirtualHat(self.handle, 0, 1) },
            0
        );
        assert_eq!(
            // SAFETY: the fixture owns this open virtual joystick on its SDL thread.
            unsafe { sys::SDL_JoystickSetVirtualButton(self.handle, 0, 1) },
            0
        );
    }
    fn detach(&mut self) {
        // SAFETY: this index is still attached and the fixture holds SDL_TEST_LOCK.
        assert_eq!(unsafe { sys::SDL_JoystickDetachVirtual(self.index) }, 0);
        self.detached = true;
    }
}
impl Drop for VirtualPad {
    fn drop(&mut self) {
        if !self.detached {
            self.detach();
        }
        // SAFETY: close the fixture's one open reference, including after detach.
        unsafe { sys::SDL_JoystickClose(self.handle) };
    }
}

fn sample(platform: &dyn Platform, input: &InputSession, tick: u32) -> InputState {
    for event in platform.poll_input() {
        process_input_event(input, platform, &event);
    }
    let before = input.immediate();
    input.begin_input_frame();
    input.advance(before, input.immediate(), tick);
    input.current()
}

#[test]
fn native_virtual_devices_route_shipped_axes_hats_buttons_and_release_on_detach() {
    let _lock = crate::SDL_TEST_LOCK.lock();
    std::env::set_var("SDL_VIDEODRIVER", "dummy");
    std::env::set_var("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1");
    let sdl = sdl2::init().unwrap();
    let _video = sdl.video().unwrap();
    let _joysticks = sdl.joystick().unwrap();
    // Make live instance IDs differ from the persisted slot numbers.
    let mut disposable = VirtualPad::attach();
    disposable.detach();
    drop(disposable);
    let platform = crate::host::new(false);
    let files = uqm_engine::io::Vfs::new();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../sc2/content");
    files.mount_dir("/", &root, uqm_engine::io::Placement::Top, false);
    let content = files.open_dir(std::path::Path::new("/"));
    let input = InputSession::default();
    let mut bindings = Bindings::default();
    init_input(
        platform.as_ref(),
        &input,
        &mut bindings,
        Some(&content),
        None,
    )
    .unwrap();
    let mut pad = VirtualPad::attach();
    // SAFETY: pad owns a live open joystick and SDL_TEST_LOCK is held.
    let instance = unsafe { sys::SDL_JoystickInstanceID(pad.handle) };
    assert!(instance > 0);
    sample(platform.as_ref(), &input, 0);
    pad.axis(25000);
    let frame = sample(platform.as_ref(), &input, 1);
    assert_eq!(
        frame.key[4][KEY_RIGHT as usize], 1,
        "instance {instance}, configured slot 0"
    );
    pad.axis(0);
    assert_eq!(
        sample(platform.as_ref(), &input, 2).key[4][KEY_RIGHT as usize],
        0
    );
    pad.up_and_fire();
    let held = sample(platform.as_ref(), &input, 3);
    assert_eq!(held.key[4][KEY_UP as usize], 1);
    assert_eq!(held.key[4][KEY_WEAPON as usize], 1);
    pad.detach();
    let released = sample(platform.as_ref(), &input, 4);
    assert_eq!(released.key[4][KEY_UP as usize], 0);
    assert_eq!(released.key[4][KEY_WEAPON as usize], 0);
    assert_eq!(input.pulsed().key[4][KEY_WEAPON as usize], 0);
    drop(pad);
    let replacement = VirtualPad::attach();
    assert_eq!(
        sample(platform.as_ref(), &input, 5).key[4],
        [0; FLIGHT_KEYS]
    );
    replacement.axis(25000);
    assert_eq!(
        sample(platform.as_ref(), &input, 6).key[4][KEY_RIGHT as usize],
        1
    );
    uninit_input(&input, platform.as_ref());
    // Enumeration follows the same registration path when a device predates init.
    init_input(
        platform.as_ref(),
        &input,
        &mut bindings,
        Some(&content),
        None,
    )
    .unwrap();
    replacement.axis(0);
    sample(platform.as_ref(), &input, 7);
    replacement.axis(25000);
    assert_eq!(
        sample(platform.as_ref(), &input, 8).key[4][KEY_RIGHT as usize],
        1
    );
    uninit_input(&input, platform.as_ref());
}
