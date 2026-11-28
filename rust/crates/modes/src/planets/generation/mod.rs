//! Visit-local dispatch of authored generation and ordered site effects.

mod effects;
mod layout;
mod scan;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Generator {
    Colony,
    Spa,
    Melnorme,
    Chmmr,
    Wreck,
    Yehat,
    Utw,
    Pet,
    Dru,
    Syreen,
    Andro,
    Thrad,
    Orz,
    Sol,
    Myc,
    Ilw,
    Sup,
    Slylandro,
    Rainbow,
    Pku,
    Sam,
    Vux,
    Burv,
    Shof,
    Default,
    Vault,
    Zfpscout,
    Zoq,
    Trap,
}

/// Resolve the identity captured when the solar system was initialized.
pub fn generator(index: u8) -> &'static Generator {
    use crate::planets::generate::identities::*;
    match index {
        SOL_DEFINED => &Generator::Sol,
        SHOFIXTI_DEFINED => &Generator::Shof,
        START_COLONY_DEFINED => &Generator::Colony,
        SPATHI_DEFINED => &Generator::Spa,
        MELNORME0_DEFINED..=MELNORME8_DEFINED => &Generator::Melnorme,
        TALKING_PET_DEFINED => &Generator::Pet,
        CHMMR_DEFINED => &Generator::Chmmr,
        SYREEN_DEFINED => &Generator::Syreen,
        BURVIXESE_DEFINED => &Generator::Burv,
        SLYLANDRO_DEFINED => &Generator::Slylandro,
        DRUUGE_DEFINED => &Generator::Dru,
        _ => plot_generator(index),
    }
}

fn plot_generator(index: u8) -> &'static Generator {
    use crate::planets::generate::identities::*;
    match index {
        BOMB_DEFINED | UTWIG_DEFINED => &Generator::Utw,
        AQUA_HELIX_DEFINED | THRADD_DEFINED => &Generator::Thrad,
        SUN_DEVICE_DEFINED | MYCON_DEFINED | EGG_CASE0_DEFINED | EGG_CASE1_DEFINED
        | EGG_CASE2_DEFINED => &Generator::Myc,
        TAALO_PROTECTOR_DEFINED | ORZ_DEFINED => &Generator::Orz,
        SHIP_VAULT_DEFINED => &Generator::Vault,
        URQUAN_WRECK_DEFINED => &Generator::Wreck,
        MAIDENS_DEFINED | VUX_BEAST_DEFINED | VUX_DEFINED => &Generator::Vux,
        SAMATRA_DEFINED => &Generator::Sam,
        ZOQFOT_DEFINED => &Generator::Zoq,
        ZOQ_SCOUT_DEFINED => &Generator::Zfpscout,
        PKUNK_DEFINED => &Generator::Pku,
        SUPOX_DEFINED => &Generator::Sup,
        YEHAT_DEFINED => &Generator::Yehat,
        RAINBOW_DEFINED => &Generator::Rainbow,
        ILWRATH_DEFINED => &Generator::Ilw,
        ANDROSYNTH_DEFINED => &Generator::Andro,
        MYCON_TRAP_DEFINED => &Generator::Trap,
        _ => &Generator::Default,
    }
}

#[cfg(test)]
mod tests;
