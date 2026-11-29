#![forbid(unsafe_code)]
#[path = "support/battle.rs"]
mod battle;
#[path = "support/battle_context.rs"]
mod battle_context;

use uqm_engine::collections::observation::{self, ElementImage, Event};
use uqm_engine::species::species_id::SPECIES_ID_EARTHLING_ID;

#[test]
fn projected_images_record_provenance_by_element_field() {
    battle_context::run(|_| {
        let pool = battle::Battle::new(8);
        {
            let source = battle::Ship::new(&pool, SPECIES_ID_EARTHLING_ID, 0);
            let destination = battle::Object::new(&pool);
            observation::enable();
            observation::drain();
            crate::battle_context::with(|cx| {
                let visual = cx.element(source.id).current;
                cx.copy_image_to_current(destination.id, visual.image.clone());
                cx.copy_visual_to_next(destination.id, visual);
            });
            let events = observation::drain();
            assert!(
                events
                    .iter()
                    .all(|event| !matches!(event, Event::ElementCopy { .. })),
                "a projected value has no retained source element to copy provenance from"
            );
            for target in [ElementImage::CurrentFrame, ElementImage::NextFrame] {
                assert!(
                    events.iter().any(|event| matches!(event,
                        Event::ElementFrame { element, image, .. }
                            if *element == destination.id.slot_key() && *image == target
                    )),
                    "frame provenance missing for projected image {target:?}"
                );
            }
        }
    });
}
