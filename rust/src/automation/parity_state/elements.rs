//! Scalar element observation, shared by the live journal and checksum.
use super::{value, Fields};
use crate::automation::parity::Journal;
use uqm_engine::battle::access::observe::ElementObservation;
use uqm_modes::battle::velocity::VelocityDesc;

pub(super) fn element(
    fields: &mut Fields,
    prefix: &str,
    e: &ElementObservation,
    journal: &Journal,
    hooks: &[(usize, &'static str)],
) {
    for (name, element) in [
        ("identity", Some(e.identity)),
        ("pred", e.pred),
        ("succ", e.succ),
    ] {
        value(fields, prefix, name, journal.identity(element));
    }
    value(fields, prefix, "parent", journal.parent(e.parent));
    for (name, number) in [
        ("side", i64::from(e.player)),
        ("flags", i64::from(e.flags)),
        ("life_span", i64::from(e.life)),
        ("crew_or_hp", i64::from(e.hits)),
        ("mass", i64::from(e.mass)),
        ("turn_wait", i64::from(e.turn)),
        ("thrust_or_blast", i64::from(e.thrust)),
        ("color_cycle", i64::from(e.color_cycle)),
        ("primitive", i64::from(e.primitive)),
    ] {
        value(fields, prefix, name, number);
    }
    value(fields, prefix, "target", journal.identity(e.target));
    velocity(fields, prefix, &e.velocity);
    for (name, address) in [
        ("preprocess", e.pre.map_or(0, |f| f.address())),
        ("postprocess", e.post.map_or(0, |f| f.address())),
        ("collision", e.collide.map_or(0, |f| f.address())),
        ("death", e.death.map_or(0, |f| f.address())),
    ] {
        value(
            fields,
            prefix,
            name,
            uqm_modes::battle::hook_registry::name_for_species(
                hooks,
                address,
                journal.species(e.parent),
            ),
        );
    }
    positions(fields, prefix, e);
}

fn positions(fields: &mut Fields, prefix: &str, e: &ElementObservation) {
    for (name, point) in [
        ("current", e.current.location),
        ("next", e.next.location),
        ("intersect.origin", e.intersect.intersect_stamp.origin),
        ("intersect.end", e.intersect.end_point),
    ] {
        value(fields, prefix, &format!("{name}.x"), point.x);
        value(fields, prefix, &format!("{name}.y"), point.y);
    }
    value(fields, prefix, "intersect.time", e.intersect.last_time_val);
}

pub(super) fn velocity(fields: &mut Fields, prefix: &str, v: &VelocityDesc) {
    value(fields, prefix, "velocity.angle", v.travel_angle);
    for (name, extent) in [
        ("vector", v.vector),
        ("fract", v.fract),
        ("error", v.error),
        ("incr", v.incr),
    ] {
        value(
            fields,
            prefix,
            &format!("velocity.{name}.width"),
            extent.width,
        );
        value(
            fields,
            prefix,
            &format!("velocity.{name}.height"),
            extent.height,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uqm_engine::battle::ElementTable;

    #[test]
    fn links_and_targets_keep_their_element_identity_domain() {
        let directory = super::super::test_directory();
        let mut journal = Journal::create(directory.path())
            .unwrap_or_else(|error| panic!("create element test journal: {error}"));
        let mut elements = ElementTable::with_capacity(2);
        let first = elements.alloc().unwrap();
        let second = elements.alloc().unwrap();
        elements.put(first);
        elements.put(second);
        journal.allocate(Some(first.slot_key()));
        journal.allocate(Some(second.slot_key()));
        let owner = uqm_engine::collections::observation::SlotKey::fixture(u64::MAX, 3);
        journal.register_parent(owner, "ship:0:3:5".into());
        elements.fixture_record_mut(first).target = Some(second);
        elements
            .fixture_record_mut(first)
            .state
            .velocity
            .error
            .width = -23;
        elements
            .fixture_record_mut(first)
            .intersect_control
            .last_time_val = 19;
        let mut view = uqm_engine::battle::access::observe::element(&elements, first, Some(owner));
        let mut fields = Fields::new();
        element(&mut fields, "first", &view, &journal, &[]);
        assert_eq!(fields["first.identity"], "0:1");
        assert_eq!(fields["first.succ"], "1:1");
        assert_eq!(fields["first.target"], "1:1");
        assert_eq!(fields["first.parent"], "ship:0:3:5");
        assert_eq!(fields["first.velocity.error.width"], "-23");
        assert_eq!(fields["first.intersect.time"], "19");
        let second_view = uqm_engine::battle::access::observe::element(&elements, second, None);
        element(&mut fields, "second", &second_view, &journal, &[]);
        assert_eq!(fields["second.pred"], "0:1");
        assert_eq!(fields["second.parent"], "none");
        view.target = None;
        element(&mut fields, "first", &view, &journal, &[]);
        assert_eq!(fields["first.target"], journal.identity(None));
        assert!(!fields.values().any(|value| value.contains("0x")));
    }
}
