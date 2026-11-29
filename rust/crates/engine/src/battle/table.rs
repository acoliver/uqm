//! Fixed-capacity element ownership and queue order on the game thread.

use super::super::super::battle::record::ElementRecord;
use crate::collections::pool::{Id, OrderedPool, SlotKey};
use std::ops::Index;

const CAPACITY: usize = 150;

/// A live element. Within one table IDs compare by slot, then generation.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ElementId {
    id: Id<ElementRecord>,
}
impl PartialOrd for ElementId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ElementId {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        slot_order(self.id).cmp(&slot_order(other.id))
    }
}
fn slot_order<T>(id: Id<T>) -> (usize, u32, u64) {
    (id.index(), id.generation(), id.owner())
}
impl std::fmt::Debug for ElementId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ElementId")
            .field("slot", &self.id.index())
            .field("gen", &self.id.generation())
            .finish()
    }
}

/// A live ship of one side. IDs compare by side, slot, then generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShipId {
    pub(super) side: u8,
    pub(super) id: Id<super::record::ShipRecord>,
}
impl PartialOrd for ShipId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ShipId {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.side, slot_order(self.id)).cmp(&(other.side, slot_order(other.id)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parent {
    None,
    Ship(ShipId),
    IpGroup(super::link_queue::LinkId<super::super::super::world::queues::Group>),
}

pub struct ElementTable {
    pool: OrderedPool<ElementRecord, CAPACITY>,
}

impl ElementTable {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            pool: OrderedPool::with_capacity(capacity),
        }
    }

    #[inline]
    pub fn id_at(&self, slot: usize) -> Option<ElementId> {
        self.pool.id_at(slot).map(|id| ElementId { id })
    }

    pub(super) fn pair_mut(
        &mut self,
        left: ElementId,
        right: ElementId,
    ) -> (&mut ElementRecord, &mut ElementRecord) {
        self.pool.get_pair_mut(left.id, right.id)
    }

    #[inline]
    pub fn contains(&self, id: ElementId) -> bool {
        self.pool.contains(id.id)
    }

    #[inline]
    pub fn head(&self) -> Option<ElementId> {
        self.pool.head().map(|id| ElementId { id })
    }
    #[inline]
    pub fn tail(&self) -> Option<ElementId> {
        self.pool.tail().map(|id| ElementId { id })
    }
    #[inline]
    pub fn succ(&self, id: ElementId) -> Option<ElementId> {
        self.pool.succ(id.id).map(|id| ElementId { id })
    }
    #[inline]
    pub fn pred(&self, id: ElementId) -> Option<ElementId> {
        self.pool.pred(id.id).map(|id| ElementId { id })
    }
    #[inline]
    pub fn linked(&self, id: ElementId) -> bool {
        self.pool.linked(id.id)
    }
    /// Linked elements in visit order.
    pub fn ids(&self) -> impl Iterator<Item = ElementId> + '_ {
        self.pool.iter().map(|id| ElementId { id })
    }
    pub fn alloc(&mut self) -> Option<ElementId> {
        self.pool
            .alloc(ElementRecord::default())
            .map(|id| ElementId { id })
    }
    pub fn free(&mut self, id: ElementId) {
        self.pool.free(id.id);
    }
    pub fn put(&mut self, id: ElementId) {
        self.insert_before(id, None);
    }
    pub fn insert_before(&mut self, id: ElementId, before: Option<ElementId>) {
        self.pool.insert_before(id.id, before.map(|other| other.id));
    }
    pub fn remove(&mut self, id: ElementId) {
        self.pool.remove(id.id);
    }
    pub fn reset_capacity(&mut self, capacity: usize) {
        self.pool.reset_capacity(capacity);
    }
    pub fn reinit(&mut self) {
        self.pool.reinit();
    }
    pub(super) fn record_mut(&mut self, id: ElementId) -> &mut ElementRecord {
        self.pool.get_mut(id.id)
    }

    /// The live element named by a positional-sound token, if it still exists.
    pub fn sound_source(&self, token: usize) -> Option<ElementId> {
        let packed = u64::try_from(token).ok()?.checked_sub(1)?;
        if packed >> SOUND_OWNER_SHIFT != self.pool.storage_identity() {
            return None;
        }
        let slot = usize::from((packed & 0xff) as u8);
        let generation = (packed >> 8) as u32;
        self.id_at(slot).filter(|id| id.generation() == generation)
    }
}

impl Index<ElementId> for ElementTable {
    type Output = ElementRecord;
    #[inline]
    fn index(&self, id: ElementId) -> &ElementRecord {
        self.pool.get(id.id)
    }
}

/// Bits below the pool serial in a sound token: generation, then slot.
const SOUND_OWNER_SHIFT: u32 = 40;

impl ElementId {
    #[inline]
    pub fn slot(self) -> u8 {
        self.id.index() as u8
    }
    #[inline]
    pub fn generation(self) -> u32 {
        self.id.generation()
    }
    /// The journal key of this element's slot; it outlives the element.
    pub fn slot_key(self) -> SlotKey {
        self.id.slot_key()
    }
    /// The handle the audio adapter stores for a positional source; zero is none.
    pub fn sound_token(self) -> usize {
        let owner = self.id.owner();
        assert!(
            owner < 1 << (63 - SOUND_OWNER_SHIFT),
            "element pool serial exceeds the sound token"
        );
        let packed = owner << SOUND_OWNER_SHIFT
            | u64::from(self.id.generation()) << 8
            | u64::from(self.slot());
        usize::try_from(packed + 1)
            .unwrap_or_else(|_| panic!("element token exceeds native handle"))
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn fixture(slot: u8, gen: u32) -> Self {
        Self {
            id: Id::detached(u16::from(slot), gen),
        }
    }
}
impl ShipId {
    #[inline]
    pub fn side(self) -> u8 {
        self.side
    }
    #[inline]
    pub fn slot(self) -> u8 {
        self.id.index() as u8
    }
    #[inline]
    pub fn generation(self) -> u32 {
        self.id.generation()
    }
    /// The journal key of this ship's slot; it outlives the ship.
    pub fn slot_key(self) -> SlotKey {
        self.id.slot_key()
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn fixture(side: u8, slot: u8, gen: u32) -> Self {
        Self {
            side,
            id: Id::detached(u16::from(slot), gen),
        }
    }
}

impl ElementTable {
    #[cfg(any(test, feature = "test-support"))]
    pub fn fixture_record_mut(&mut self, id: ElementId) -> &mut ElementRecord {
        self.record_mut(id)
    }
}
#[cfg(any(test, feature = "test-support"))]
impl super::super::super::Kernel {
    pub fn fixture_elements(&mut self) -> &mut ElementTable {
        &mut self.elements
    }
    pub fn fixture_ship_mut(&mut self, id: ShipId) -> &mut super::record::ShipRecord {
        self.races[usize::from(id.side)].ship_mut(id)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::super::battle::ElementTable;

    #[test]
    fn paired_elements_mutate_the_checked_owner_in_argument_order() {
        let mut elements = ElementTable::with_capacity(2);
        let a = elements.alloc().unwrap();
        let b = elements.alloc().unwrap();
        let (right, left) = elements.pair_mut(b, a);
        right.state.hits = 7;
        left.state.hits = 9;
        assert_eq!((elements[a].state.hits, elements[b].state.hits), (9, 7));
    }

    #[test]
    fn element_order_keeps_slot_then_generation_after_reuse() {
        let mut elements = ElementTable::with_capacity(2);
        let first = elements.alloc().unwrap();
        let second = elements.alloc().unwrap();
        elements.free(first);
        let replacement = elements.alloc().unwrap();
        assert!(first < replacement);
        assert!(replacement < second);
    }

    #[test]
    fn journal_keys_name_the_slot_across_retirement_reuse_and_reset() {
        let mut elements = ElementTable::with_capacity(2);
        let retired = elements.alloc().unwrap();
        let other = elements.alloc().unwrap();
        let key = retired.slot_key();
        assert_ne!(key, other.slot_key());
        elements.free(retired);
        let replacement = elements.alloc().unwrap();
        assert_ne!(retired, replacement);
        assert_eq!(replacement.slot_key(), key);
        elements.reinit();
        assert_eq!(elements.alloc().unwrap().slot_key(), key);
        let mut foreign = ElementTable::with_capacity(1);
        assert_ne!(foreign.alloc().unwrap().slot_key(), key);
    }

    #[test]
    fn sound_tokens_resolve_only_their_live_generation_in_their_own_table() {
        let mut elements = ElementTable::with_capacity(2);
        assert_eq!(elements.sound_source(0), None);
        let first = elements.alloc().unwrap();
        let second = elements.alloc().unwrap();
        assert_ne!(first.sound_token(), second.sound_token());
        assert_eq!(elements.sound_source(first.sound_token()), Some(first));
        assert_eq!(elements.sound_source(second.sound_token()), Some(second));
        elements.free(first);
        assert_eq!(elements.sound_source(first.sound_token()), None);
        let replacement = elements.alloc().unwrap();
        assert_eq!(replacement.slot(), first.slot());
        assert_eq!(elements.sound_source(first.sound_token()), None);
        assert_eq!(
            elements.sound_source(replacement.sound_token()),
            Some(replacement)
        );
        assert_eq!(elements.sound_source(usize::MAX), None);
    }

    #[test]
    fn ids_visit_linked_elements_in_order_and_skip_detached_ones() {
        let mut elements = ElementTable::with_capacity(3);
        let a = elements.alloc().unwrap();
        let b = elements.alloc().unwrap();
        let detached = elements.alloc().unwrap();
        elements.put(b);
        elements.insert_before(a, Some(b));
        assert_eq!(elements.ids().collect::<Vec<_>>(), [a, b]);
        elements.remove(a);
        assert_eq!(elements.ids().collect::<Vec<_>>(), [b]);
        assert_eq!(elements.succ(a), Some(b));
        assert!(!elements.linked(detached));
    }
}

#[cfg(test)]
mod owner_tests {
    use super::*;
    #[test]
    fn foreign_element_tables_never_accept_matching_slot_generations() {
        let mut a = ElementTable::with_capacity(1);
        let mut b = ElementTable::with_capacity(1);
        let foreign = a.alloc().unwrap();
        let local = b.alloc().unwrap();
        assert_eq!(foreign.slot(), local.slot());
        assert_eq!(foreign.generation(), local.generation());
        assert_ne!(foreign, local);
        assert!(!b.contains(foreign));
        assert_eq!(b.sound_source(foreign.sound_token()), None);
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| &b[foreign])).is_err());
        assert_ne!(foreign.slot_key(), local.slot_key());
    }
}
