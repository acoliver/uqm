//! Race callbacks used by the live battle engine.

use uqm_engine::species::Species;

pub mod androsynth_native;
pub mod arilou_native;
pub mod blackurq_native;
pub mod chenjesu_native;
pub mod chmmr_native;
pub mod druuge_native;
pub mod human_native;
pub mod ilwrath_native;
pub mod melnorme_native;
pub mod mmrnmhrm_native;
pub mod mycon_native;
pub mod orz_native;
pub mod pkunk_native;
pub(crate) mod probe_native;
pub mod shofixti_native;
pub mod sis_native;
pub mod slylandro_native;
pub mod spathi_native;
pub mod supox_native;
pub mod syreen_native;
pub mod thraddash_native;
pub mod umgah_native;
pub mod urquan_native;
pub mod utwig_native;
pub mod vux_native;
pub mod yehat_native;
pub mod zoqfot_native;

#[path = "samatra_native.rs"]
pub mod samatra;

/// The authored behavior of each species definition, in species-ID order.
static RACES: [&uqm_engine::battle::Race; 28] = [
    &arilou_native::engine::ARILOU,
    &chmmr_native::engine::CHMMR,
    &human_native::engine::HUMAN,
    &orz_native::engine::ORZ,
    &pkunk_native::engine::PKUNK,
    &shofixti_native::engine::SHOFIXTI,
    &spathi_native::engine::SPATHI,
    &supox_native::engine::SUPOX,
    &thraddash_native::engine::THRADDASH,
    &utwig_native::engine::UTWIG,
    &vux_native::engine::VUX,
    &yehat_native::engine::YEHAT,
    &melnorme_native::engine::MELNORME,
    &druuge_native::engine::DRUUGE,
    &ilwrath_native::engine::ILWRATH,
    &mycon_native::engine::MYCON,
    &slylandro_native::engine::SLYLANDRO,
    &umgah_native::engine::UMGAH,
    &urquan_native::engine::URQUAN,
    &zoqfot_native::engine::ZOQFOT,
    &syreen_native::engine::SYREEN,
    &blackurq_native::engine::BLACKURQ,
    &androsynth_native::engine::ANDROSYNTH,
    &chenjesu_native::engine::CHENJESU,
    &mmrnmhrm_native::engine::MMRNMHRM,
    &sis_native::engine::SIS,
    &samatra::engine::SAMATRA,
    &probe_native::engine::PROBE,
];

pub fn race(species: Species) -> &'static uqm_engine::battle::Race {
    RACES[species as usize - 1]
}

/// A fresh descriptor built from the species definition, with no assets loaded.
pub fn descriptor(world: &mut uqm_engine::World, species: Species) -> uqm_engine::battle::RaceDesc {
    (race(species).descriptor)(world)
}

pub use orz_native::engine::ORZ;

pub use orz_native::engine::{intruder_preprocess, marine_collision};

pub use slylandro_native::engine::lightning_segment;
