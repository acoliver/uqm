//! Immutable graphics identity survives storage retirement and allocator reuse.
use super::{Fields, Journal};

impl Journal {
    pub(in crate::automation) fn retire_drawable(&mut self, address: usize) {
        let owner = self.resource(address);
        self.retired_drawables.insert(owner.clone());
        self.events.push(format!("drawable-free {owner}"));
        self.resources.remove(&address);
    }

    pub(in crate::automation) fn register_frame(
        &mut self,
        address: usize,
        owner: usize,
        index: u16,
    ) {
        self.frames.insert(address, (self.resource(owner), index));
    }

    pub(in crate::automation) fn register_frame_set(
        &mut self,
        address: usize,
        frames: Vec<usize>,
        role: String,
    ) {
        self.frame_sets.insert(address, frames);
        self.frame_roles.insert(address, role);
    }

    pub(super) fn frame_role(&self, address: usize) -> String {
        self.frame_roles
            .get(&address)
            .unwrap_or_else(|| panic!("unregistered frame set at {address:#x}"))
            .clone()
    }

    pub(in crate::automation) fn frame_set(&self, address: usize) -> Option<&[usize]> {
        self.frame_sets.get(&address).map(Vec::as_slice)
    }

    pub(in crate::automation) fn write_frame(
        &self,
        address: usize,
        fields: &mut Fields,
        prefix: &str,
    ) {
        self.write_frame_identity(&self.frame_identity(address), fields, prefix);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_identity_remains_readable_after_retirement_without_storage() -> std::io::Result<()> {
        let directory = crate::automation::parity_state::test_directory();
        let mut journal = Journal::create(directory.path())?;
        let owner = journal.register_resource(100, "drawable");
        journal.register_frame(200, 100, 7);
        journal.register_frame_set(300, vec![200, 0, 200], "set".into());
        assert_eq!(journal.frame_set(300), Some([200, 0, 200].as_slice()));
        let mut fields = Fields::new();
        journal.write_frame(200, &mut fields, "frame");
        assert_eq!(fields["frame.owner"], owner);
        assert_eq!(fields["frame.index"], "7");
        assert_eq!(fields["frame.retired"], "false");
        journal.retire_drawable(100);
        let strings = journal.register_resource(100, "strings");
        let fresh = journal.register_resource(999, "strings");
        assert!(strings.starts_with("strings:"));
        assert_ne!(strings, owner);
        assert!(fresh.starts_with("strings:"));
        journal.write_frame(200, &mut fields, "frame");
        assert_eq!(fields["frame.owner"], owner);
        assert_eq!(fields["frame.retired"], "true");
        journal.write_frame(0, &mut fields, "null");
        assert_eq!(fields["null.owner"], "none");
        assert_eq!(fields["null.retired"], "false");
        Ok(())
    }

    #[test]
    fn group_and_icon_slot_numbered_alike_keep_separate_identities() -> std::io::Result<()> {
        let directory = crate::automation::parity_state::test_directory();
        let mut journal = Journal::create(directory.path())?;
        let group = uqm_engine::collections::observation::SlotKey::fixture(u64::MAX, 17);
        journal.register_parent(group, "group:1".into());
        journal.register_frame_set(17, vec![0], "frame-single:none".into());
        assert_eq!(journal.parent(Some(group)), "group:1");
        assert_eq!(journal.frame_set(17), Some([0].as_slice()));
        assert_eq!(journal.frame_role(17), "frame-single:none");
        Ok(())
    }

    #[test]
    #[should_panic(expected = "unobserved frame allocation")]
    fn unknown_nonnull_frame_is_not_fabricated() {
        let directory = crate::automation::parity_state::test_directory();
        let journal =
            Journal::create(directory.path()).unwrap_or_else(|error| panic!("journal: {error}"));
        journal.write_frame(123, &mut Fields::new(), "bad");
    }
}
