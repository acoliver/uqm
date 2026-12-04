use super::{
    records::PresentationState,
    script::{Command, Ink, Wait},
    *,
};
use uqm_engine::graphics::{
    font::LoadedFont,
    geometry::{Extent, Point},
};

pub(super) enum Step {
    Input(bool),
    Call(CString),
}

pub(super) fn advance(cx: &mut Cx<'_>, io: &mut Io<'_>, state: &mut PresentationState) -> Step {
    while let Some(command) = state.script.get(state.oper_index).cloned() {
        state.oper_index += 1;
        if let Some(step) = execute(cx, state, command) {
            return step;
        }
    }
    if state.ending {
        io.observer
            .checkpoint(&CheckpointView::PresentationCompleted);
    }
    Step::Input(false)
}

fn execute(cx: &mut Cx<'_>, state: &mut PresentationState, command: Command) -> Option<Step> {
    match command {
        Command::Wait(kind, msecs) => return wait(cx, state, kind, msecs),
        Command::Fade(kind, msecs) => {
            state.unbatch(cx, true);
            if let Some(msecs) = msecs {
                state.time_out = state
                    .context
                    .fade_screen(u32::from(kind), ticks(msecs) as i16)
                    .wrapping_add(ONE_SECOND / 10);
                state.time_out_on_skip = false;
            }
            return Some(Step::Input(true));
        }
        Command::Movie { fps, first, last } => {
            state.unbatch(cx, true);
            state.movie_frame = first;
            state.movie_end_frame = last;
            state.interframe_delay = ONE_SECOND as i32 / fps;
            state.time_out = cx.kernel.input_runtime().now();
            state.time_out_on_skip = true;
            return Some(Step::Input(true));
        }
        Command::Resync => {
            state.start_time = cx.kernel.input_runtime().now();
            state.last_sync_time = state.start_time;
        }
        Command::Font(index, path) => set_font(cx, state, index, path),
        Command::Text(at, line) => {
            render::text(state, &line, at, state.text_color, state.text_back_color)
        }
        Command::TextIn(lines) => text_in(cx, state, lines),
        Command::TextOut => {
            state.unbatch(cx, true);
            render::text_transition(
                cx.kernel.input_runtime().input(),
                state,
                state.text_fade_color,
                state.text_fade_color,
            );
        }
        Command::Color(ink, color) => match ink {
            Ink::Foreground => state.text_color = color,
            Ink::Background => state.text_back_color = color,
            Ink::Fade => state.text_fade_color = color,
        },
        Command::TextPosition(position) => state.text_vpos = position,
        Command::TextEffect(effect) => state.text_effect = effect,
        other => return graphics(cx, state, other),
    }
    None
}

fn ticks(msecs: i32) -> u32 {
    (msecs * ONE_SECOND as i32 / 1000) as u32
}

fn wait(
    cx: &mut Cx<'_>,
    state: &mut PresentationState,
    kind: Wait,
    msecs: Option<i32>,
) -> Option<Step> {
    state.unbatch(cx, true);
    let ticks = ticks(msecs?);
    state.time_out = match kind {
        Wait::Relative => cx.kernel.input_runtime().now().wrapping_add(ticks),
        Wait::FromStart => {
            state.last_sync_time = state.start_time.wrapping_add(ticks);
            state.last_sync_time
        }
        Wait::FromSync => state.last_sync_time.wrapping_add(ticks),
    };
    state.time_out_on_skip = matches!(kind, Wait::Relative);
    Some(Step::Input(true))
}

fn set_font(cx: &Cx<'_>, state: &mut PresentationState, index: usize, path: Option<CString>) {
    let font = &mut state.fonts[index];
    if let Some(path) = path {
        drop(font.take());
        *font = LoadedFont::load_file(&cx.kernel.renderer, cx.kernel.content().files(), &path).ok();
    }
    state
        .context
        .replace_font(font.as_ref().map(LoadedFont::lease));
}

fn text_in(cx: &mut Cx<'_>, state: &mut PresentationState, lines: Vec<Vec<u8>>) {
    state.lines = lines
        .into_iter()
        .map(|text| text::TextLine {
            text,
            baseline: Point { x: 0, y: 0 },
        })
        .collect();
    state.unbatch(cx, true);
    let leading = state.context.font_lease().map_or(0, |font| font.leading());
    state.fade = text::position_lines(
        &mut state.lines,
        state.clip,
        leading,
        i32::from(state.text_vpos),
        state.context.screen_dimensions().0,
    );
    render::text_lines(state, state.text_fade_color, state.text_fade_color);
    render::text_transition(
        cx.kernel.input_runtime().input(),
        state,
        state.text_color,
        state.text_back_color,
    );
}

fn graphics(cx: &mut Cx<'_>, state: &mut PresentationState, command: Command) -> Option<Step> {
    match command {
        Command::Dimensions(width, height) => {
            let (screen_width, screen_height) = state.context.screen_dimensions();
            state.clip = Rect {
                corner: Point {
                    x: ((screen_width - width) / 2) as i16,
                    y: ((screen_height - height) / 2) as i16,
                },
                extent: Extent {
                    width: width as i16,
                    height: height as i16,
                },
            };
            state.context.set_clip(state.clip);
        }
        Command::Animation(path) => {
            drop(state.frame.take());
            state.frame = LoadedDrawable::load_file(
                state.context.renderer(),
                cx.kernel.content().files(),
                &path,
            )
            .ok();
        }
        Command::Line(from, to) => state.context.draw_line(state.text_color, from, to),
        Command::Music(path) => set_music(cx, state, &path),
        Command::Draw(stamp) => render::draw(cx, state, stamp),
        Command::Batch => {
            if state.batched.is_none() {
                state.batched = Some(state.context.batch());
            }
        }
        Command::Unbatch => state.unbatch(cx, false),
        Command::Clear => {
            state.unbatch(cx, true);
            state.context.clear();
        }
        Command::Call(path) => {
            state.unbatch(cx, true);
            return Some(Step::Call(path));
        }
        Command::SaveBackground => state.context.save_screen_region(state.clip),
        Command::RestoreBackground => state.context.restore_screen_region(state.clip),
        _ => unreachable!(),
    }
    None
}

fn set_music(cx: &Cx<'_>, state: &mut PresentationState, path: &CStr) {
    if state.music.is_some() {
        music::stop_requested_music();
        drop(state.music.take());
    }
    state.music = LoadedMusic::load_file(cx.kernel.content().files(), path).ok();
    music::remember_music(
        state
            .music
            .as_ref()
            .map_or(music::MusicRequest::Absent, |music| {
                music::MusicRequest::Track(music.playback())
            }),
        false,
        1,
        cx.world.data.game.glob_flags & 8 == 0,
    );
}
