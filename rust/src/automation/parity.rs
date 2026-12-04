//! Deterministic boundary journal. Host timing and pointer identities never enter its files.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use sha2::{Digest, Sha256};
use uqm_engine::collections::observation::{Sink, SlotKey};
mod bindings;
mod frames;

pub type Fields = BTreeMap<String, String>;

pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub struct Journal {
    trace: BufWriter<File>,
    fields: BufWriter<File>,
    step: u64,
    jitter: Option<u64>,
    slots: BTreeMap<SlotKey, (u64, u64)>,
    next_slot: u64,
    events: Vec<String>,
    generations: Vec<u64>,
    owners: BTreeMap<SlotKey, (i16, u32)>,
    parents: BTreeMap<SlotKey, String>,
    resources: BTreeMap<usize, String>,
    resource_groups: BTreeMap<usize, [usize; 3]>,
    next_resource: u64,
    spawn_count: [u64; 2],
    pub(super) space_active: bool,
    frames: BTreeMap<usize, (String, u16)>,
    frame_sets: BTreeMap<usize, Vec<usize>>,
    frame_roles: BTreeMap<usize, String>,
    retired_drawables: std::collections::BTreeSet<String>,
    bindings: bindings::Bindings,
    /// The run's event log, lent to the observed game.
    sink: Sink,
}

impl Journal {
    pub fn create(directory: &Path) -> std::io::Result<Self> {
        let jitter = std::env::var("UQM_REPLAY_JITTER")
            .ok()
            .map(|value| {
                value.parse::<u64>().map_err(|error| {
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        format!("UQM_REPLAY_JITTER must be an integer: {error}"),
                    )
                })
            })
            .transpose()?;
        Ok(Self {
            trace: BufWriter::new(File::create(directory.join("parity.trace"))?),
            fields: BufWriter::new(File::create(directory.join("parity.fields"))?),
            step: 0,
            jitter,
            slots: BTreeMap::new(),
            next_slot: 0,
            events: Vec::new(),
            generations: Vec::new(),
            owners: BTreeMap::new(),
            parents: BTreeMap::new(),
            resources: BTreeMap::new(),
            resource_groups: BTreeMap::new(),
            next_resource: 0,
            spawn_count: [0; 2],
            space_active: false,
            frames: BTreeMap::new(),
            frame_sets: BTreeMap::new(),
            frame_roles: BTreeMap::new(),
            retired_drawables: std::collections::BTreeSet::new(),
            bindings: bindings::Bindings::default(),
            sink: Sink::recording(),
        })
    }

    #[cfg(test)]
    pub(super) fn reject_checkpoint_writes(&mut self, directory: &Path) -> std::io::Result<()> {
        let read_only = File::open(directory.join("parity.fields"))?;
        self.fields = BufWriter::with_capacity(0, read_only);
        Ok(())
    }

    /// The event log this journal reads; the observed game records into it.
    pub fn sink(&self) -> &Sink {
        &self.sink
    }

    fn boundary(&mut self) {
        if let Some(state) = &mut self.jitter {
            *state = state.wrapping_add(0x9e3779b97f4a7c15);
            let mut value = *state;
            value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
            value ^= value >> 31;
            std::thread::sleep(std::time::Duration::from_millis(value % 21));
        }
    }

    /// Count an allocation in a slot; `None` means the element table was full.
    pub fn allocate(&mut self, element: Option<SlotKey>) {
        let Some(element) = element else {
            self.events.push("pool-full".into());
            return;
        };
        self.forget_element_images(element);
        if let Some((slot, generation)) = self.slots.get_mut(&element) {
            self.generations[*slot as usize] += 1;
            *generation = self.generations[*slot as usize];
        } else {
            let slot = self.next_slot;
            self.next_slot += 1;
            if self.generations.len() == slot as usize {
                self.generations.push(0);
            }
            self.generations[slot as usize] += 1;
            self.slots
                .insert(element, (slot, self.generations[slot as usize]));
        }
    }

    pub fn reset_pool(&mut self) {
        self.bindings.clear_elements();
        self.slots.clear();
        self.next_slot = 0;
    }

    pub fn identity(&self, element: Option<SlotKey>) -> String {
        let Some(element) = element else {
            return "none".into();
        };
        let Some((slot, generation)) = self.slots.get(&element) else {
            panic!("unobserved element allocation {element:?}");
        };
        format!("{slot}:{generation}")
    }

    pub fn event(&mut self, event: String) {
        self.events.push(event);
    }

    pub fn parent(&self, parent: Option<SlotKey>) -> String {
        let Some(parent) = parent else {
            return "none".into();
        };
        match self.parents.get(&parent) {
            Some(name) => name.clone(),
            None => panic!("unregistered logical parent {parent:?}"),
        }
    }
    /// A snapshot may name an owner that already has a spawn identity.
    pub fn seed_parent(&mut self, parent: SlotKey, name: String) {
        self.parents.entry(parent).or_insert(name);
    }

    /// A group or frame-set observation identifies the current occupant.
    pub fn bind_parent(&mut self, parent: SlotKey, name: String) {
        self.parents.insert(parent, name);
    }

    pub fn resource(&self, address: usize) -> String {
        if address == 0 {
            return "none".into();
        }
        match self.resources.get(&address) {
            Some(name) => name.clone(),
            None => panic!("unobserved drawable allocation at {address:#x}"),
        }
    }

    pub fn register_resource_group(&mut self, descriptor: usize, assets: [usize; 3]) {
        self.resource_groups.insert(descriptor, assets);
    }

    fn release_resource_group(&mut self, descriptor: usize, icons: bool, battle: bool) {
        self.resources.remove(&descriptor);
        if let Some([strings, sounds, music]) = self.resource_groups.remove(&descriptor) {
            for (address, released) in [(strings, icons), (sounds, battle), (music, battle)] {
                if released {
                    self.resources.remove(&address);
                }
            }
        }
    }

    pub fn register_resource(&mut self, address: usize, kind: &str) -> String {
        if address == 0 {
            return "none".into();
        }
        self.resources
            .entry(address)
            .or_insert_with(|| {
                let identity = format!("{kind}:{}", self.next_resource);
                self.next_resource += 1;
                identity
            })
            .clone()
    }

    pub fn owner(&mut self, parent: SlotKey, side: i16, species: u32) {
        self.owners.entry(parent).or_insert((side, species));
    }

    pub fn drain_events(&mut self) {
        use uqm_engine::collections::observation::Event;
        for event in self.sink.drain() {
            match event {
                Event::Allocate(element) => self.allocate(element),
                Event::Free(element) => {
                    self.events
                        .push(format!("free {}", self.identity(Some(element))));
                    self.forget_element_images(element);
                }
                Event::ResetPool => self.reset_pool(),
                Event::SpaceActive(active) => {
                    self.space_active = active;
                    self.events.push(format!("space-active {active}"));
                }
                Event::ResourcesFree {
                    descriptor,
                    icons,
                    battle,
                } => {
                    self.release_resource_group(descriptor, icons, battle);
                }
                Event::Frame {
                    address,
                    owner,
                    index,
                } => self.register_frame(address, owner, index),
                event @ (Event::FrameSet { .. }
                | Event::ImageFrame { .. }
                | Event::ElementFrame { .. }
                | Event::ElementSet { .. }
                | Event::ElementCopy { .. }) => self.observe_image_event(event),
                Event::DrawableFree(address) => self.retire_drawable(address),
                Event::Drawable(address) => {
                    if address != 0 {
                        self.resources
                            .insert(address, format!("drawable:{}", self.next_resource));
                        self.next_resource += 1;
                    }
                }
                Event::Spawn {
                    ship,
                    side,
                    species,
                } => {
                    self.owners.insert(ship, (side, species));
                    let side_index = match side {
                        0 => 0,
                        1 => 1,
                        other => panic!("spawned ship has invalid side {other}"),
                    };
                    let count = &mut self.spawn_count[side_index];
                    *count += 1;
                    self.parents
                        .insert(ship, format!("ship:{side}:{count}:{species}"));
                    self.event(format!("spawn {side} {species}"));
                }
                Event::Hook { parent, callback } => {
                    let name = callback;
                    self.events
                        .push(format!("hook {} {name}", self.owner_species(parent).1));
                    if name.ends_with("::ship_death") {
                        let (side, species) = self.owner_species(parent);
                        self.events.push(format!("death {side} {species}"));
                    }
                }
            }
        }
    }

    fn owner_species(&self, parent: Option<SlotKey>) -> (i16, u32) {
        let Some(parent) = parent else {
            return (-1, 0);
        };
        match self.owners.get(&parent) {
            Some(owner) => *owner,
            None => panic!("hook owner was not observed {parent:?}"),
        }
    }

    pub fn input(&mut self, count: u64, activity: u16, keys: &str) -> std::io::Result<()> {
        self.boundary();
        writeln!(self.trace, "I {count} {activity} {keys}")
    }

    pub fn checkpoint(&mut self, activity: u16, crc: u32, fields: &Fields) -> std::io::Result<()> {
        self.boundary();
        self.step += 1;
        let bytes = serde_json::to_vec(fields)?;
        write!(
            self.trace,
            "S {} {activity} {crc:08x} {}",
            self.step,
            digest(&bytes)
        )?;
        for event in self.events.drain(..) {
            write!(self.trace, " [{event}]")?;
        }
        writeln!(self.trace)?;
        writeln!(
            self.fields,
            "{} {}",
            self.step,
            String::from_utf8_lossy(&bytes)
        )
    }

    pub fn present(
        &mut self,
        frame: &uqm_engine::graphics::presented_frame::PresentedFrame,
    ) -> std::io::Result<()> {
        self.boundary();
        writeln!(
            self.trace,
            "P {} {} {}",
            frame.count,
            frame.generation,
            digest(&frame.rgba)
        )
    }

    pub fn flush(&mut self) -> std::io::Result<()> {
        self.trace.flush()?;
        self.fields.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(slot: u16) -> SlotKey {
        SlotKey::fixture(u64::MAX, slot)
    }

    #[test]
    fn retired_descriptor_resources_do_not_depend_on_allocator_reuse(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let one = tempfile::tempdir()?;
        let two = tempfile::tempdir()?;
        let mut reused = Journal::create(one.path())?;
        let mut fresh = Journal::create(two.path())?;
        for journal in [&mut reused, &mut fresh] {
            for (address, kind) in [
                (10, "descriptor"),
                (20, "strings"),
                (30, "sounds"),
                (40, "music"),
            ] {
                journal.register_resource(address, kind);
            }
            journal.register_resource_group(10, [20, 30, 40]);
            journal.release_resource_group(10, true, true);
        }
        for ((old, new), kind) in [(10, 100), (20, 200), (30, 300), (40, 400)]
            .into_iter()
            .zip(["descriptor", "strings", "sounds", "music"])
        {
            assert_eq!(
                reused.register_resource(old, kind),
                fresh.register_resource(new, kind)
            );
        }
        reused.register_resource_group(10, [20, 30, 40]);
        let strings = reused.resource(20);
        reused.release_resource_group(10, false, true);
        assert_eq!(
            reused.resource(20),
            strings,
            "icons not released must retain identity"
        );
        Ok(())
    }

    #[test]
    fn boundaries_and_fields_are_stable_and_exclude_addresses(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut journal = Journal::create(directory.path())?;
        let (first, second) = (Some(key(4)), Some(key(9)));
        journal.allocate(first);
        journal.allocate(second);
        assert_eq!(journal.identity(None), "none");
        assert_eq!(journal.identity(first), "0:1");
        journal.allocate(first);
        assert_eq!(journal.identity(first), "0:2");
        assert_eq!(journal.identity(second), "1:1");
        let fields = Fields::from([("crew".into(), "12".into())]);
        journal.input(1, 512, "weapon")?;
        journal.event("spawn 0 7".into());
        journal.checkpoint(512, 0x1234, &fields)?;
        journal.present(&uqm_engine::graphics::presented_frame::PresentedFrame {
            count: 1,
            generation: 0,
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 255],
        })?;
        journal.flush()?;
        assert_eq!(
            std::fs::read_to_string(directory.path().join("parity.trace"))?,
            format!(
                "I 1 512 weapon\nS 1 512 00001234 {} [spawn 0 7]\nP 1 0 {}\n",
                digest(&serde_json::to_vec(&fields)?),
                digest(&[0, 0, 0, 255])
            )
        );
        assert_eq!(
            std::fs::read_to_string(directory.path().join("parity.fields"))?,
            "1 {\"crew\":\"12\"}\n"
        );
        assert_ne!(digest(b"crew=12"), digest(b"crew=11"));
        Ok(())
    }

    #[test]
    fn pool_reinitialization_numbers_slots_by_allocation_order_not_pool_slot(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let left = tempfile::tempdir()?;
        let right = tempfile::tempdir()?;
        let mut a = Journal::create(left.path())?;
        let mut b = Journal::create(right.path())?;
        a.allocate(Some(key(1)));
        b.allocate(Some(key(2)));
        a.reset_pool();
        b.reset_pool();
        a.allocate(Some(key(1)));
        b.allocate(Some(key(3)));
        assert_eq!(a.identity(Some(key(1))), "0:2");
        assert_eq!(a.identity(Some(key(1))), b.identity(Some(key(3))));
        a.allocate(None);
        assert_eq!(a.events, ["pool-full"]);
        Ok(())
    }

    #[test]
    #[should_panic(expected = "unobserved element allocation")]
    fn unknown_identity_fails() {
        let directory = tempfile::tempdir().unwrap();
        Journal::create(directory.path())
            .unwrap()
            .identity(Some(key(1)));
    }

    #[test]
    fn media_identity_distinguishes_loaded_handles_without_recording_addresses(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let left = tempfile::tempdir()?;
        let right = tempfile::tempdir()?;
        let mut a = Journal::create(left.path())?;
        let mut b = Journal::create(right.path())?;
        assert_eq!(a.register_resource(0, "music"), "none");
        assert_eq!(
            a.register_resource(10, "string-table"),
            b.register_resource(1000, "string-table")
        );
        assert_eq!(a.resource(10), a.register_resource(10, "string-table"));
        assert_ne!(a.resource(10), a.register_resource(20, "string-table"));
        assert_eq!(a.register_resource(30, "music"), "music:2");
        Ok(())
    }

    #[test]
    fn snapshot_owner_seeding_preserves_pending_old_spawn_events(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut journal = Journal::create(directory.path())?;
        journal.owner(key(17), 0, 3);
        journal.owner(key(17), 1, 8);
        assert_eq!(journal.owner_species(Some(key(17))), (0, 3));
        assert_eq!(journal.owner_species(None), (-1, 0));
        Ok(())
    }

    #[test]
    fn reused_group_address_refreshes_logical_identity_without_replacing_spawn_identity(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let mut journal = Journal::create(directory.path())?;
        let mut previous = BTreeMap::new();
        for (key, label, replace) in [
            (key(17), "group:31", true),
            (key(17), "group:32", true),
            (key(18), "ship:0:2:5", true),
            (key(18), "ships.0.0", false),
            (key(19), "frame-set:ship:0:1:5:ship", true),
            (key(19), "frame-set:ship:0:2:5:ship", true),
            (key(19), "frame-single:fallback", false),
        ] {
            if label.starts_with("group:")
                || label.starts_with("frame-set:")
                || label.starts_with("ship:")
            {
                previous.insert(key, label);
            } else {
                previous.entry(key).or_insert(label);
            }
            if replace {
                journal.bind_parent(key, label.into());
            } else {
                journal.seed_parent(key, label.into());
            }
            assert_eq!(journal.parent(Some(key)), previous[&key]);
        }
        assert_eq!(journal.parent(None), "none");
        Ok(())
    }
}
