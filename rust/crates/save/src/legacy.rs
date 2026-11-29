//! Pre-UMS (`starcon2.NN`) saves, read straight into the save records.
//!
//! The 0.5 layout is the 32-bit in-memory image of the C structures: the
//! summary carries two alignment bytes, queue entries carry list links and
//! padding, several fields are one byte narrower than in UMS, and the story
//! bits predate the 0.6 renumbering. Every count and size comes from the file,
//! so each read is checked against the bytes the payload declares.

use std::fmt;
use std::io::{self, Read};

use super::decode::summary_from_fixed;
use super::error::SaveFormatError;
use super::format::SUMMARY_FIXED_BYTES;
use super::types::*;

/// The pre-UMS summary: the UMS summary body plus two alignment bytes after
/// the flagship record and two after the device list.
pub const LEGACY_SUMMARY_BYTES: usize = 164;
/// The pre-UMS story bits occupy as many bytes as the UMS ones.
pub const LEGACY_STATE_BYTES: usize = 155;

/// A decoded pre-UMS save and the state-file images it carries.
pub struct LegacySave {
    pub save: SaveFile,
    pub battle_group_ref: u32,
    /// STARINFO, DEFGRPINFO, RANDGRPINFO, in the original stream order.
    pub state_files: [Vec<u8>; 3],
}

/// Why a pre-UMS payload could not be read.
#[derive(Debug)]
pub enum LegacyError {
    /// The payload ended before a field, or the reader failed.
    Read(io::Error),
    /// The queue that this save's activity does not use is not empty.
    UnusedQueue { count: u16 },
}

impl fmt::Display for LegacyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(error) => write!(f, "legacy save payload: {error}"),
            Self::UnusedQueue { count } => {
                write!(
                    f,
                    "legacy save's unused queue is not empty ({count} entries)"
                )
            }
        }
    }
}

impl std::error::Error for LegacyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read(error) => Some(error),
            Self::UnusedQueue { .. } => None,
        }
    }
}

impl From<io::Error> for LegacyError {
    fn from(error: io::Error) -> Self {
        Self::Read(error)
    }
}

/// Decode the pre-UMS summary. It has no save name.
pub fn decode_legacy_summary(
    bytes: &[u8; LEGACY_SUMMARY_BYTES],
) -> Result<Summary, SaveFormatError> {
    let mut fixed = [0; SUMMARY_FIXED_BYTES as usize];
    fixed[..122].copy_from_slice(&bytes[..122]);
    fixed[122..].copy_from_slice(&bytes[124..162]);
    summary_from_fixed(SUMMARY_FIXED_BYTES, &fixed, &[])
}

/// Story bit ranges that keep their meaning, as (first, last, new first).
const STORY_RANGES: [(usize, usize, usize); 5] = [
    (0, 51, 0),
    (404, 450, 52),
    (483, 878, 99),
    (911, 930, 495),
    (963, 1237, 515),
];
/// Old bit positions of the 14 defined-group offsets, in their new order.
const GROUP_OFFSETS: [usize; 14] = [
    52, 84, 116, 148, 180, 212, 244, 276, 308, 340, 372, 451, 879, 931,
];
/// New bit position of the first defined-group offset.
const FIRST_GROUP_OFFSET: usize = 790;

fn bit(bytes: &[u8], index: usize) -> u8 {
    (bytes[index / 8] >> (index % 8)) & 1
}

fn set_bit(bytes: &mut [u8], index: usize, value: u8) {
    bytes[index / 8] |= value << (index % 8);
}

/// Move the pre-0.6 story bits and 32-bit group offsets to their UMS places.
pub fn transpose_state(old: &[u8; LEGACY_STATE_BYTES]) -> [u8; GAME_STATE_BYTES] {
    let mut state = [0; GAME_STATE_BYTES];
    for (first, last, target) in STORY_RANGES {
        for offset in 0..=last - first {
            set_bit(&mut state, target + offset, bit(old, first + offset));
        }
    }
    for (slot, old_start) in GROUP_OFFSETS.into_iter().enumerate() {
        let new_start = FIRST_GROUP_OFFSET + 32 * slot;
        for offset in 0..32 {
            set_bit(&mut state, new_start + offset, bit(old, old_start + offset));
        }
    }
    state
}

/// The `len` declared payload bytes of `input`.
struct Payload<R> {
    input: R,
    left: u32,
}

impl<R: Read> Payload<R> {
    fn fill(&mut self, bytes: &mut [u8]) -> io::Result<()> {
        let len = u32::try_from(bytes.len())
            .ok()
            .filter(|&len| len <= self.left)
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        self.input.read_exact(bytes)?;
        self.left -= len;
        Ok(())
    }
    fn array<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.fill(&mut bytes)?;
        Ok(bytes)
    }
    fn skip(&mut self, mut len: usize) -> io::Result<()> {
        let mut scratch = [0; 32];
        while len > 0 {
            let step = len.min(scratch.len());
            self.fill(&mut scratch[..step])?;
            len -= step;
        }
        Ok(())
    }
    fn u8(&mut self) -> io::Result<u8> {
        self.array::<1>().map(|[byte]| byte)
    }
    /// A one-byte C field that UMS stores in 16 bits.
    fn widened(&mut self) -> io::Result<u16> {
        self.u8().map(u16::from)
    }
    fn u16(&mut self) -> io::Result<u16> {
        self.array().map(u16::from_le_bytes)
    }
    fn i16(&mut self) -> io::Result<i16> {
        self.array().map(i16::from_le_bytes)
    }
    fn u32(&mut self) -> io::Result<u32> {
        self.array().map(u32::from_le_bytes)
    }
    fn i32(&mut self) -> io::Result<i32> {
        self.array().map(i32::from_le_bytes)
    }
    fn point(&mut self) -> io::Result<Point> {
        Ok(Point {
            x: self.i16()?,
            y: self.i16()?,
        })
    }
    fn extent(&mut self) -> io::Result<Extent> {
        Ok(Extent {
            width: self.i16()?,
            height: self.i16()?,
        })
    }
    /// A state-file image with its 32-bit length. The image grows with the
    /// bytes the stream actually yields, so a declared length alone cannot
    /// reserve memory.
    fn image(&mut self) -> io::Result<Vec<u8>> {
        let len = self.u32()?;
        if len > self.left {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let mut image = Vec::new();
        self.input
            .by_ref()
            .take(u64::from(len))
            .read_to_end(&mut image)?;
        if image.len() != len as usize {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left -= len;
        Ok(image)
    }
    /// A 16-bit count, then that many entries. The vector grows with the
    /// entries actually read, not with the declared count.
    fn entries<T>(&mut self, entry: fn(&mut Self) -> io::Result<T>) -> io::Result<Vec<T>> {
        let count = self.u16()?;
        let mut entries = Vec::new();
        for _ in 0..count {
            entries.push(entry(self)?);
        }
        Ok(entries)
    }
}

/// The global record and the fields read around it.
struct Globals {
    global: GlobalState,
    battle_group_ref: u32,
    game_state: [u8; GAME_STATE_BYTES],
}

fn clock<R: Read>(r: &mut Payload<R>) -> io::Result<ClockState> {
    Ok(ClockState {
        day_index: r.u8()?,
        month_index: r.u8()?,
        year_index: r.u16()?,
        tick_count: r.i16()?,
        day_in_ticks: r.i16()?,
    })
}

fn velocity<R: Read>(r: &mut Payload<R>) -> io::Result<Velocity> {
    Ok(Velocity {
        travel_angle: r.u16()?,
        vector: r.extent()?,
        fract: r.extent()?,
        error: r.extent()?,
        incr: r.extent()?,
    })
}

fn global_state<R: Read>(r: &mut Payload<R>) -> io::Result<GlobalState> {
    r.skip(1)?;
    let glob_flags = r.u8()?;
    let crew_cost = r.u8()?;
    let fuel_cost = r.u8()?;
    let module_cost = r.array()?;
    let element_worth = r.array()?;
    r.skip(4)?;
    let current_activity = r.u16()?;
    r.skip(2)?;
    let clock = clock(r)?;
    r.skip(12 + 24)?;
    Ok(GlobalState {
        glob_flags,
        crew_cost,
        fuel_cost,
        module_cost,
        element_worth,
        current_activity,
        clock,
        autopilot: r.point()?,
        ip_location: r.point()?,
        ship_stamp_origin: r.point()?,
        ship_facing: r.u16()?,
        ip_planet: r.u8()?,
        in_orbit: r.u8()?,
        velocity: velocity(r)?,
    })
}

fn globals<R: Read>(r: &mut Payload<R>) -> io::Result<Globals> {
    let global = global_state(r)?;
    r.skip(2)?;
    let battle_group_ref = r.u32()?;
    r.skip(4 * 24)?;
    let game_state = transpose_state(&r.array()?);
    r.skip(1)?;
    Ok(Globals {
        global,
        battle_group_ref,
        game_state,
    })
}

fn star<R: Read>(r: &mut Payload<R>) -> io::Result<StarDesc> {
    Ok(StarDesc {
        star_pt: r.point()?,
        star_type: r.u8()?,
        index: r.u8()?,
        prefix: r.u8()?,
        postfix: r.u8()?,
    })
}

fn race<R: Read>(r: &mut Payload<R>) -> io::Result<RaceEntry> {
    let race = RaceEntry {
        index: r.u16()?,
        allied_state: r.u16()?,
        days_left: r.u8()?,
        growth_fract: r.u8()?,
        crew_level: r.widened()?,
        max_crew: r.widened()?,
        growth: r.u8()?,
        max_energy: r.u8()?,
        loc: r.point()?,
        actual_strength: r.u16()?,
        known_strength: r.u16()?,
        known_loc: r.point()?,
        growth_err_term: r.u8()?,
        func_index: r.u8()?,
        dest_loc: r.point()?,
    };
    r.skip(2)?;
    Ok(race)
}

fn ship<R: Read>(r: &mut Payload<R>) -> io::Result<ShipFragmentEntry> {
    let race_index = r.u16()?;
    r.skip(2)?;
    let captains_name_index = r.u8()?;
    r.skip(3)?;
    let ship = ShipFragmentEntry {
        race_index,
        captains_name_index,
        race_id: r.u8()?,
        index: r.u8()?,
        crew_level: r.widened()?,
        max_crew: r.widened()?,
        energy_level: r.u8()?,
        max_energy: r.u8()?,
    };
    r.skip(4)?;
    Ok(ship)
}

fn ip_group<R: Read>(r: &mut Payload<R>) -> io::Result<IpGroup> {
    r.skip(6)?;
    let group_counter = r.u16()?;
    let race_id = r.u8()?;
    let location = r.u8()?;
    let in_system = r.u8()?;
    r.skip(1)?;
    let destination = r.u8()?;
    Ok(IpGroup {
        group_counter,
        race_id,
        sys_loc: location & 15,
        task: location >> 4,
        in_system,
        dest_loc: destination & 15,
        orbit_pos: destination >> 4,
        group_id: r.u8()?,
        loc: r.point()?,
    })
}

fn event<R: Read>(r: &mut Payload<R>) -> io::Result<EventEntry> {
    r.skip(8)?;
    let event = EventEntry {
        day_index: r.u8()?,
        month_index: r.u8()?,
        year_index: r.u16()?,
        func_index: r.u8()?,
    };
    r.skip(3)?;
    Ok(event)
}

fn encounter<R: Read>(r: &mut Payload<R>) -> io::Result<EncounterEntry> {
    r.skip(12)?;
    let transition_state = r.i16()?;
    let origin = r.point()?;
    let radius = r.u16()?;
    let loc_pt = r.point()?;
    let race_id = r.u8()?;
    let packed = r.u8()?;
    r.skip(2)?;
    let mut ship_list = [BriefShipInfo::default(); MAX_HYPER_SHIPS];
    for ship in &mut ship_list {
        r.skip(2)?;
        let race_id = r.u8()?;
        r.skip(1)?;
        let crew_level = r.widened()?;
        let max_crew = r.widened()?;
        r.skip(1)?;
        *ship = BriefShipInfo {
            race_id,
            crew_level,
            max_crew,
            max_energy: r.u8()?,
        };
        r.skip(16)?;
    }
    Ok(EncounterEntry {
        transition_state,
        origin,
        radius,
        loc_pt,
        race_id,
        num_ships: packed & 15,
        flags: packed & 0xf0,
        ship_list,
        log_x: r.i32()?,
        log_y: r.i32()?,
    })
}

const IN_INTERPLANETARY: u16 = 4;
const START_ENCOUNTER: u16 = 0x400;
const START_INTERPLANETARY: u16 = 0x800;

/// Decode the `len`-byte decompressed payload that follows a pre-UMS summary.
pub fn decode_legacy_payload<R: Read>(
    summary: &Summary,
    input: R,
    len: u32,
) -> Result<LegacySave, LegacyError> {
    let mut r = Payload { input, left: len };
    let Globals {
        global,
        battle_group_ref,
        game_state,
    } = globals(&mut r)?;
    let race_queue = r.entries(race)?;
    let activity = global.current_activity;
    let mut npc_ship_queue = Vec::new();
    let mut ip_group_queue = Vec::new();
    if activity & START_INTERPLANETARY == 0 {
        if activity & START_ENCOUNTER != 0 {
            npc_ship_queue = r.entries(ship)?;
        } else if activity & 0xff == IN_INTERPLANETARY {
            ip_group_queue = r.entries(ip_group)?;
        } else {
            let count = r.u16()?;
            if count != 0 {
                return Err(LegacyError::UnusedQueue { count });
            }
        }
    }
    let ship_queue = r.entries(ship)?;
    let events = r.entries(event)?;
    let encounters = r.entries(encounter)?;
    let state_files = [r.image()?, r.image()?, r.image()?];
    let star = star(&mut r)?;
    Ok(LegacySave {
        save: SaveFile {
            summary: summary.clone(),
            global,
            game_state,
            race_queue,
            ip_group_queue,
            npc_ship_queue,
            ship_queue,
            events,
            encounters,
            scan: None,
            canned_nodes: Vec::new(),
            group_list: None,
            battle_groups: Vec::new(),
            star,
        },
        battle_group_ref,
        state_files,
    })
}
