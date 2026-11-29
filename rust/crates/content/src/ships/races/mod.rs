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

/// The authored behavior of each species definition.
pub fn race(species: Species) -> &'static uqm_engine::battle::Race {
    match species {
        Species::Arilou => &arilou_native::engine::ARILOU,
        Species::Chmmr => &chmmr_native::engine::CHMMR,
        Species::Earthling => &human_native::engine::HUMAN,
        Species::Orz => &orz_native::engine::ORZ,
        Species::Pkunk => &pkunk_native::engine::PKUNK,
        Species::Shofixti => &shofixti_native::engine::SHOFIXTI,
        Species::Spathi => &spathi_native::engine::SPATHI,
        Species::Supox => &supox_native::engine::SUPOX,
        Species::Thraddash => &thraddash_native::engine::THRADDASH,
        Species::Utwig => &utwig_native::engine::UTWIG,
        Species::Vux => &vux_native::engine::VUX,
        Species::Yehat => &yehat_native::engine::YEHAT,
        Species::Melnorme => &melnorme_native::engine::MELNORME,
        Species::Druuge => &druuge_native::engine::DRUUGE,
        Species::Ilwrath => &ilwrath_native::engine::ILWRATH,
        Species::Mycon => &mycon_native::engine::MYCON,
        Species::Slylandro => &slylandro_native::engine::SLYLANDRO,
        Species::Umgah => &umgah_native::engine::UMGAH,
        Species::UrQuan => &urquan_native::engine::URQUAN,
        Species::ZoqFotPik => &zoqfot_native::engine::ZOQFOT,
        Species::Syreen => &syreen_native::engine::SYREEN,
        Species::KohrAh => &blackurq_native::engine::BLACKURQ,
        Species::Androsynth => &androsynth_native::engine::ANDROSYNTH,
        Species::Chenjesu => &chenjesu_native::engine::CHENJESU,
        Species::Mmrnmhrm => &mmrnmhrm_native::engine::MMRNMHRM,
        Species::SisShip => &sis_native::engine::SIS,
        Species::SaMatra => &samatra::engine::SAMATRA,
        Species::UrQuanProbe => &probe_native::engine::PROBE,
    }
}

/// A fresh descriptor built from the species definition, with no assets loaded.
pub fn descriptor(world: &mut uqm_engine::World, species: Species) -> uqm_engine::battle::RaceDesc {
    (race(species).descriptor)(world)
}

pub use orz_native::engine::ORZ;

pub use orz_native::engine::{intruder_preprocess, marine_collision};

pub use slylandro_native::engine::lightning_segment;
