//! Parse a legacy string table before admitting any presentation frames.
use super::{args::Arguments, bounded, parse_rgb};
use std::ffi::CString;
use uqm_engine::graphics::{
    geometry::{Color, Point},
    state::GSCALE_IDENTITY,
};
use uqm_engine::strings::owned_table::LoadedTextTable;

#[derive(Clone, Copy)]
pub(super) enum Wait {
    Relative,
    FromStart,
    FromSync,
}

#[derive(Clone, Copy)]
pub(super) enum Ink {
    Foreground,
    Background,
    Fade,
}

#[derive(Clone, Copy)]
pub(super) struct Stamp {
    pub sis: bool,
    pub frame: u16,
    pub at: Point,
    pub scale: i32,
    pub angle: i32,
}

#[derive(Clone)]
pub(super) enum Command {
    Wait(Wait, Option<i32>),
    Fade(u8, Option<i32>),
    Movie { fps: i32, first: i32, last: i32 },
    Resync,
    Font(usize, Option<CString>),
    Text(Point, Vec<u8>),
    TextIn(Vec<Vec<u8>>),
    TextOut,
    Color(Ink, Color),
    TextPosition(u8),
    TextEffect(u8),
    Dimensions(i32, i32),
    Animation(CString),
    Line(Point, Point),
    Music(CString),
    Draw(Stamp),
    Batch,
    Unbatch,
    Clear,
    Call(CString),
    SaveBackground,
    RestoreBackground,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ParseIssue {
    pub entry: usize,
    pub opcode: String,
}

pub(super) fn parse(table: &LoadedTextTable) -> (Vec<Command>, Vec<ParseIssue>) {
    let mut commands = Vec::new();
    let mut issues = Vec::new();
    for entry in 0..usize::from(table.len() as u16) {
        let source = table.text(entry).unwrap_or_default();
        let Some(opcode) = Arguments::new(source).word(15) else {
            continue;
        };
        let upper = opcode.to_ascii_uppercase();
        // Shipped ship spins say `FE TRACED` in place of `TE TRACED`.
        // The legacy interpreter ignored FE and its arguments.
        if upper == b"FE" {
            continue;
        }
        // Legacy argument scanning starts one byte after the bounded opcode.
        let source = &source[(opcode.len() + 1).min(source.len())..];
        match parse_command(&upper, source) {
            Some(command) => commands.push(command),
            None => issues.push(ParseIssue {
                entry: entry + 1,
                opcode: String::from_utf8_lossy(opcode).into_owned(),
            }),
        }
    }
    (commands, issues)
}

fn parse_command(opcode: &[u8], source: &[u8]) -> Option<Command> {
    let mut args = Arguments::new(source);
    Some(match opcode {
        b"WAIT" => Command::Wait(Wait::Relative, args.integer()),
        b"SYNC" => Command::Wait(Wait::FromStart, args.integer()),
        b"DSYNC" => Command::Wait(Wait::FromSync, args.integer()),
        b"FTC" => Command::Fade(253, args.integer()),
        b"FTB" => Command::Fade(252, args.integer()),
        b"FTW" => Command::Fade(250, args.integer()),
        b"MOVIE" => return parse_movie(&mut args),
        b"RESYNC" => Command::Resync,
        b"DIMS" => Command::Dimensions(args.integer()?, args.integer()?),
        b"ANI" => Command::Animation(bounded(source, 511)),
        b"LINE" => Command::Line(point(&mut args)?, point(&mut args)?),
        b"MUSIC" => Command::Music(bounded(source, 511)),
        b"DRAW" => return parse_stamp(source).map(Command::Draw),
        b"BATCH" => Command::Batch,
        b"UNBATCH" => Command::Unbatch,
        b"CLS" => Command::Clear,
        b"CALL" => Command::Call(bounded(source, 511)),
        b"SAVEBG" => Command::SaveBackground,
        b"RESTBG" => Command::RestoreBackground,
        _ => return parse_text_command(opcode, source),
    })
}

fn parse_movie(args: &mut Arguments<'_>) -> Option<Command> {
    let fps = args.integer().filter(|&fps| fps > 0)?;
    let first = args.integer().filter(|&first| first >= 0)?;
    let last = args.integer().filter(|&last| last >= first)?;
    Some(Command::Movie { fps, first, last })
}

fn parse_text_command(opcode: &[u8], source: &[u8]) -> Option<Command> {
    let mut args = Arguments::new(source);
    let first = || source.first().copied().unwrap_or(0).to_ascii_uppercase();
    Some(match opcode {
        b"FONT" => Command::Font(
            args.integer().filter(|index| (0..5).contains(index))? as usize,
            args.line(255).map(|path| bounded(path, 255)),
        ),
        b"TEXT" => Command::Text(point(&mut args)?, args.line(255)?.to_vec()),
        b"TFI" => Command::TextIn(
            super::text::lines(&source[..source.len().min(511)], 15)
                .map(<[u8]>::to_vec)
                .collect(),
        ),
        b"TFO" => Command::TextOut,
        b"TC" => Command::Color(Ink::Foreground, parse_rgb(source)?),
        b"TBC" => Command::Color(Ink::Background, parse_rgb(source)?),
        b"TFC" => Command::Color(Ink::Fade, parse_rgb(source)?),
        b"TVA" => Command::TextPosition(first()),
        b"TE" => Command::TextEffect(first()),
        _ => return None,
    })
}

fn point(args: &mut Arguments<'_>) -> Option<Point> {
    Some(Point {
        x: args.integer()? as i16,
        y: args.integer()? as i16,
    })
}

pub(super) fn parse_stamp(source: &[u8]) -> Option<Stamp> {
    let sis = Arguments::new(source)
        .word(15)
        .is_some_and(|word| word.eq_ignore_ascii_case(b"SIS"));
    let mut args = Arguments::new(source);
    let frame = if sis {
        args.word(usize::MAX);
        0
    } else {
        args.integer()? as u16
    };
    let Some(at) = point(&mut args) else {
        return Some(Stamp {
            sis,
            frame,
            at: Point { x: 0, y: 0 },
            scale: GSCALE_IDENTITY,
            angle: 0,
        });
    };
    let scale = args.integer().unwrap_or(GSCALE_IDENTITY);
    let angle = args.integer().unwrap_or(0);
    Some(Stamp {
        sis,
        frame,
        at,
        scale,
        angle,
    })
}
