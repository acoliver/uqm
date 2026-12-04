//! Owned setup session and persistent options, ported from uqm/setupmenu.c.
use crate::ui::getchar::{edit_text, TextEntryCallbacks, TextEntryView};
use std::ffi::{CStr, CString};
use uqm_engine::{battle::Cx, input::InputSession, observe::Io};
use uqm_engine::{
    configuration::runtime::RuntimeSettings,
    input_port::{sdl_input, templates},
    resource::settings::{Bindings, Settings},
};

mod drawing;
mod fields;
use fields::{Choice, Choices};
mod gamma;
mod options;
mod strings;
mod widgets;
pub use drawing::SetupResources;
use drawing::View;
pub use gamma::GammaRange;
pub use options::{get_global_options, set_global_options, GlobalOptions};
#[cfg(test)]
use strings::split_lines;
use widgets::{Action, Event, MenuState};

const FRAME: u32 = 840 / 20;

pub struct SetupConfiguration<'a> {
    pub input: InputSession,
    pub runtime: RuntimeSettings,
    pub settings: &'a mut Settings,
    pub bindings: &'a mut Bindings,
    pub directory: uqm_engine::io::Dir,
    pub names: [CString; 6],
}

#[derive(Clone, Default)]
struct NameEntry {
    text: CString,
    cursor: usize,
    editing: bool,
    block: bool,
}

struct SetupSession<'a> {
    configuration: SetupConfiguration<'a>,
    resources: SetupResources,
    menu: MenuState,
    gamma: GammaRange,
    names: [CString; 6],
    controls: [[CString; 2]; 7],
    entry: NameEntry,
    next_time: u32,
    initialized: bool,
    transition: bool,
    done: bool,
}

impl<'a> SetupSession<'a> {
    fn new(configuration: SetupConfiguration<'a>, resources: SetupResources) -> Self {
        let mut gamma = GammaRange {
            min: 0.4,
            max: 2.5,
            min_x: 0.0,
            max_x: 0.0,
        };
        let names = configuration.names.clone();
        let options = get_global_options(
            &configuration.input,
            configuration.runtime.display,
            configuration.runtime.audio,
            configuration.settings.boolean("config.alwaysgl"),
            &mut gamma,
        );
        let mut counts =
            Choices::from_fn(|choice| resources.strings.choices[choice.text_index()].options.len());
        counts.res = if uqm_engine::graphics::present::supports_hardware_scaling() {
            6
        } else {
            2
        };
        counts.res += usize::from(options.res == 6);
        let mut menu = MenuState::new(counts);
        menu.choices = options.choices();
        menu.sliders = options.sliders();
        Self {
            configuration,
            resources,
            menu,
            gamma,
            names,
            controls: std::array::from_fn(|_| std::array::from_fn(|_| CString::default())),
            entry: NameEntry::default(),
            next_time: 0,
            initialized: false,
            transition: true,
            done: false,
        }
    }

    fn view(&self) -> View<'_> {
        View {
            menu: &self.menu,
            names: &self.names,
            controls: &self.controls,
            entry: &self.entry,
            gamma: self.gamma.slider_to_gamma(self.menu.sliders.gamma),
        }
    }

    fn draw(&self) {
        self.resources.draw(&self.view());
    }

    fn populate_keys(&mut self) {
        let template = self.menu.choices.edit_template;
        self.entry.text = self.names[template].clone();
        self.controls = std::array::from_fn(|control| {
            std::array::from_fn(|alternate| {
                let name = sdl_input::control_name(
                    &self.configuration.input,
                    template as i32,
                    control as i32,
                    alternate as i32,
                );
                CString::new(name).unwrap_or_else(|_| panic!("binding description contains NUL"))
            })
        });
    }

    fn act(&mut self, action: Action, cx: &mut Cx<'_>, io: &mut Io<'_>) {
        match action {
            Action::None => (),
            Action::Finish => self.done = true,
            Action::Enter(menu, down) => {
                self.menu.enter(menu, down);
                self.transition = true;
            }
            Action::EditKeys => {
                self.menu.choices.edit_template = 0;
                self.populate_keys();
                self.menu.enter(7, true);
                self.transition = true;
            }
            Action::ChoiceChanged(Choice::EditTemplate) => self.populate_keys(),
            Action::ChoiceChanged(_) => (),
            Action::GammaStep(direction) => {
                self.gamma
                    .step(&mut self.menu.sliders.gamma, direction, |gamma| {
                        uqm_engine::graphics::present::set_gamma(gamma)
                    })
            }
            Action::EditText => self.edit(cx, io),
            Action::Rebind(control) => {
                let runtime = cx.kernel.input_runtime();
                runtime.flush();
                self.resources.binding_prompt();
                let input = self.configuration.input.clone();
                sdl_input::rebind_input_state(
                    &self.configuration.input,
                    self.configuration.bindings,
                    self.menu.choices.edit_template as i32,
                    control as i32,
                    self.menu.binding_column as i32,
                    || {
                        runtime.yield_poll(cx);
                        !cx.kernel.renderer.quit_posted()
                            && cx.world.activity() & 0x4000 == 0
                            && input.immediate().menu
                                [uqm_engine::input::frames::KEY_MENU_CANCEL as usize]
                                == 0
                    },
                );
                self.populate_keys();
                runtime.flush();
            }
            Action::Clear(control) => {
                sdl_input::remove_input_state(
                    &self.configuration.input,
                    self.configuration.bindings,
                    self.menu.choices.edit_template as i32,
                    control as i32,
                    self.menu.binding_column as i32,
                );
                self.populate_keys();
            }
        }
    }

    fn edit(&mut self, cx: &mut Cx<'_>, io: &mut Io<'_>) {
        let saved = self.entry.clone();
        let mut buffer = [0u8; 50];
        let bytes = saved.text.as_bytes_with_nul();
        buffer[..bytes.len()].copy_from_slice(bytes);
        self.entry.cursor = saved.text.to_string_lossy().chars().count();
        self.entry.editing = true;
        self.entry.block = false;
        self.draw();
        let cursor = self.entry.cursor;
        let input = self.configuration.input.clone();
        input.set_menu_sounds(0, 1 << 4);
        let mut callbacks = SetupEditor {
            session: self,
            next_time: input.now().0.wrapping_add(FRAME),
        };
        let accepted = edit_text(cx, io, &input, 49, &mut buffer, cursor, &mut callbacks);
        self.entry = saved;
        if accepted {
            self.entry.text = CStr::from_bytes_until_nul(&buffer)
                .unwrap_or_else(|_| panic!("edited template not terminated"))
                .to_owned();
            let template = self.menu.choices.edit_template;
            self.names[template] = templates::rename_template(&input, template, &self.entry.text);
        }
        input.set_menu_sounds(15, 1 << 4);
        self.draw();
    }

    fn finish(&mut self) {
        let input = &self.configuration.input;
        let settings = &mut *self.configuration.settings;
        let options = GlobalOptions::from_widgets(&self.menu.choices, self.menu.sliders);
        let current = RuntimeSettings::capture(&self.resources.context);
        let display = options::prepare_display(&options, current.display, settings);
        if display != current.display {
            RuntimeSettings::apply(&self.resources.context, Some(display), None);
        }
        let gamma = self.gamma.slider_to_gamma(options.gamma);
        if input.preferences().gamma != 1.0 || gamma != 1.0 {
            if uqm_engine::graphics::present::set_gamma(gamma) {
                log::info!("Gamma correction set to {gamma:.4}.");
            } else {
                log::warn!("Unable to set gamma correction.");
            }
        }
        set_global_options(input, &options, &self.gamma, settings);
        RuntimeSettings::apply(
            &self.resources.context,
            None,
            Some([
                options.musicvol as f32 / 100.0,
                options.sfxvol as f32 / 100.0,
                options.speechvol as f32 / 100.0,
            ]),
        );
        for (index, name) in self.names.iter().enumerate() {
            self.configuration.bindings.put_string(
                &format!("keys.{}.name", index + 1),
                name.to_str().unwrap_or_else(|_| panic!("template UTF-8")),
            );
        }
        if let Err(error) = settings.save(&self.configuration.directory, c"uqm.cfg", "config.") {
            log::warn!("Could not save uqm.cfg: {error}");
        }
        if let Err(error) =
            self.configuration
                .bindings
                .save(&self.configuration.directory, c"flight.cfg", "keys.")
        {
            log::warn!("Could not save flight.cfg: {error}");
        }
    }
}

struct SetupEditor<'a, 'settings> {
    session: &'a mut SetupSession<'settings>,
    next_time: u32,
}
impl TextEntryCallbacks for SetupEditor<'_, '_> {
    fn changed(
        &mut self,
        entry: TextEntryView<'_>,
        _cx: &mut Cx<'_>,
        _input: &InputSession,
    ) -> bool {
        self.session.entry.text = CString::new(entry.text)
            .unwrap_or_else(|error| panic!("edited template name: {error}"));
        self.session.entry.cursor = entry.cursor;
        self.session.entry.block = entry.joystick;
        true
    }
    fn frame(
        &mut self,
        _entry: TextEntryView<'_>,
        cx: &mut Cx<'_>,
        _io: &mut Io<'_>,
        _input: &InputSession,
    ) -> bool {
        self.session.draw();
        cx.kernel.input_runtime().sleep_until(cx, self.next_time);
        self.next_time = _input.now().0.wrapping_add(FRAME);
        true
    }
}

fn do_setup_menu(state: &mut SetupSession<'_>, cx: &mut Cx<'_>, io: &mut Io<'_>) -> bool {
    state.configuration.input.set_paused(false);
    if !state.initialized {
        state.configuration.input.configure_repeat(
            70,
            420,
            70,
            false,
            state.configuration.input.now().0,
        );
        state.next_time = state.configuration.input.now().0;
        state.initialized = true;
    }
    let context = &state.resources.context;
    if state.transition {
        context.transition_source(None);
    }
    context.with_batch(|| {
        state.draw();
        if state.transition {
            context.transition(&state.configuration.input, None);
        }
    });
    state.transition = false;
    if let Some(event) = Event::direction(&state.configuration.input) {
        let action = state.menu.event(event);
        state.act(action, cx, io);
    }
    for (key, event) in [(9, Event::Select), (10, Event::Cancel), (18, Event::Delete)] {
        if state.configuration.input.pulsed().menu[key] != 0 {
            let action = state.menu.event(event);
            state.act(action, cx, io);
        }
    }
    cx.kernel
        .input_runtime()
        .sleep_until(cx, state.next_time.wrapping_add(FRAME));
    state.next_time = state.configuration.input.now().0;
    !state.done && cx.world.activity() & 0x4000 == 0
}

pub fn setup_menu(
    cx: &mut Cx<'_>,
    io: &mut Io<'_>,
    configuration: SetupConfiguration<'_>,
    resources: SetupResources,
) {
    configuration.input.set_menu_sounds(15, 1 << 4);
    let mut session = SetupSession::new(configuration, resources);
    cx.run_input(io, true, |cx, io| do_setup_menu(&mut session, cx, io));
    cx.world.set_activity(cx.world.activity() & !0x4000);
    session.finish();
}

pub mod runtime {
    pub use super::{get_global_options, set_global_options, setup_menu};
}

#[cfg(test)]
mod tests;
