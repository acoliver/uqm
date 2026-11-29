//! Ship and conversation identities shared by content and modes.

pub mod conv {
    pub const ARILOU: u32 = 0;
    pub const CHMMR: u32 = 1;
    pub const COMMANDER: u32 = 2;
    pub const ORZ: u32 = 3;
    pub const PKUNK: u32 = 4;
    pub const SHOFIXTI: u32 = 5;
    pub const SPATHI: u32 = 6;
    pub const SUPOX: u32 = 7;
    pub const THRADD: u32 = 8;
    pub const UTWIG: u32 = 9;
    pub const VUX: u32 = 10;
    pub const YEHAT: u32 = 11;
    pub const MELNORME: u32 = 12;
    pub const DRUUGE: u32 = 13;
    pub const ILWRATH: u32 = 14;
    pub const MYCON: u32 = 15;
    pub const SLYLANDRO: u32 = 16;
    pub const UMGAH: u32 = 17;
    pub const URQUAN: u32 = 18;
    pub const ZOQFOTPIK: u32 = 19;
    pub const SYREEN: u32 = 20;
    pub const BLACKURQ: u32 = 21;
    pub const TALKING_PET: u32 = 22;
    pub const SLYLANDRO_HOME: u32 = 23;
    pub const URQUAN_DRONE: u32 = 24;
    pub const YEHAT_REBEL: u32 = 25;
    pub const INVALID: u32 = 26;
}

// ---------------------------------------------------------------------------
// Ship type IDs (from races.h enum)
// ---------------------------------------------------------------------------

pub mod ship {
    pub const ARILOU_SHIP: u8 = 0;
    pub const CHMMR_SHIP: u8 = 1;
    pub const HUMAN_SHIP: u8 = 2;
    pub const ORZ_SHIP: u8 = 3;
    pub const PKUNK_SHIP: u8 = 4;
    pub const SHOFIXTI_SHIP: u8 = 5;
    pub const SPATHI_SHIP: u8 = 6;
    pub const SUPOX_SHIP: u8 = 7;
    pub const THRADDASH_SHIP: u8 = 8;
    pub const UTWIG_SHIP: u8 = 9;
    pub const VUX_SHIP: u8 = 10;
    pub const YEHAT_SHIP: u8 = 11;
    pub const MELNORME_SHIP: u8 = 12;
    pub const DRUUGE_SHIP: u8 = 13;
    pub const ILWRATH_SHIP: u8 = 14;
    pub const MYCON_SHIP: u8 = 15;
    pub const SLYLANDRO_SHIP: u8 = 16;
    pub const UMGAH_SHIP: u8 = 17;
    pub const URQUAN_SHIP: u8 = 18;
    pub const ZOQFOTPIK_SHIP: u8 = 19;
    pub const SYREEN_SHIP: u8 = 20;
    pub const BLACK_URQUAN_SHIP: u8 = 21;
    pub const YEHAT_REBEL_SHIP: u8 = 22;
    pub const URQUAN_DRONE_SHIP: u8 = 23;
    /// `SAMATRA_SHIP = URQUAN_DRONE_SHIP` (races.h).
    pub const SAMATRA_SHIP: u8 = URQUAN_DRONE_SHIP;
}

/// Species identifiers of the live race descriptors.
pub mod species_id {
    pub const SPECIES_ID_NO_ID: u32 = 0;
    pub const SPECIES_ID_ARILOU_ID: u32 = 1;
    pub const SPECIES_ID_CHMMR_ID: u32 = 2;
    pub const SPECIES_ID_EARTHLING_ID: u32 = 3;
    pub const SPECIES_ID_ORZ_ID: u32 = 4;
    pub const SPECIES_ID_PKUNK_ID: u32 = 5;
    pub const SPECIES_ID_SHOFIXTI_ID: u32 = 6;
    pub const SPECIES_ID_SPATHI_ID: u32 = 7;
    pub const SPECIES_ID_SUPOX_ID: u32 = 8;
    pub const SPECIES_ID_THRADDASH_ID: u32 = 9;
    pub const SPECIES_ID_UTWIG_ID: u32 = 10;
    pub const SPECIES_ID_VUX_ID: u32 = 11;
    pub const SPECIES_ID_YEHAT_ID: u32 = 12;
    pub const SPECIES_ID_MELNORME_ID: u32 = 13;
    pub const SPECIES_ID_DRUUGE_ID: u32 = 14;
    pub const SPECIES_ID_ILWRATH_ID: u32 = 15;
    pub const SPECIES_ID_MYCON_ID: u32 = 16;
    pub const SPECIES_ID_SLYLANDRO_ID: u32 = 17;
    pub const SPECIES_ID_UMGAH_ID: u32 = 18;
    pub const SPECIES_ID_UR_QUAN_ID: u32 = 19;
    pub const SPECIES_ID_ZOQFOTPIK_ID: u32 = 20;
    pub const SPECIES_ID_SYREEN_ID: u32 = 21;
    pub const SPECIES_ID_KOHR_AH_ID: u32 = 22;
    pub const SPECIES_ID_ANDROSYNTH_ID: u32 = 23;
    pub const SPECIES_ID_CHENJESU_ID: u32 = 24;
    pub const SPECIES_ID_MMRNMHRM_ID: u32 = 25;
    pub const SPECIES_ID_LAST_MELEE_ID: u32 = 25;
    pub const SPECIES_ID_SIS_SHIP_ID: u32 = 26;
    pub const SPECIES_ID_SA_MATRA_ID: u32 = 27;
    pub const SPECIES_ID_UR_QUAN_PROBE_ID: u32 = 28;
    pub const SPECIES_ID_NUM_SPECIES_ID: u32 = 29;
}

/// The species of a race descriptor: one of the 28 authored ship definitions.
///
/// Campaign fleet slots (`ship`), conversations (`conv`) and melee catalog
/// positions are separate numberings; only this type names a definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u32)]
pub enum Species {
    Arilou = 1,
    Chmmr,
    Earthling,
    Orz,
    Pkunk,
    Shofixti,
    Spathi,
    Supox,
    Thraddash,
    Utwig,
    Vux,
    Yehat,
    Melnorme,
    Druuge,
    Ilwrath,
    Mycon,
    Slylandro,
    Umgah,
    UrQuan,
    ZoqFotPik,
    Syreen,
    KohrAh,
    Androsynth,
    Chenjesu,
    Mmrnmhrm,
    SisShip,
    SaMatra,
    UrQuanProbe,
}

impl Species {
    /// Every definition in species-ID order.
    pub const ALL: [Self; 28] = [
        Self::Arilou,
        Self::Chmmr,
        Self::Earthling,
        Self::Orz,
        Self::Pkunk,
        Self::Shofixti,
        Self::Spathi,
        Self::Supox,
        Self::Thraddash,
        Self::Utwig,
        Self::Vux,
        Self::Yehat,
        Self::Melnorme,
        Self::Druuge,
        Self::Ilwrath,
        Self::Mycon,
        Self::Slylandro,
        Self::Umgah,
        Self::UrQuan,
        Self::ZoqFotPik,
        Self::Syreen,
        Self::KohrAh,
        Self::Androsynth,
        Self::Chenjesu,
        Self::Mmrnmhrm,
        Self::SisShip,
        Self::SaMatra,
        Self::UrQuanProbe,
    ];

    /// The definitions a melee team can field, in species-ID order.
    pub fn melee() -> &'static [Self] {
        &Self::ALL[..species_id::SPECIES_ID_LAST_MELEE_ID as usize]
    }

    /// The definition stored under a record's species ID, if it names one.
    pub fn from_id(id: u32) -> Option<Self> {
        let index = usize::try_from(id.checked_sub(1)?).ok()?;
        Self::ALL.get(index).copied()
    }

    pub const fn id(self) -> u32 {
        self as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn species_ids_round_trip_and_reject_values_outside_the_definitions() {
        for (index, species) in Species::ALL.into_iter().enumerate() {
            assert_eq!(species.id(), index as u32 + 1);
            assert_eq!(Species::from_id(species.id()), Some(species));
        }
        assert_eq!(Species::from_id(species_id::SPECIES_ID_NO_ID), None);
        assert_eq!(
            Species::from_id(species_id::SPECIES_ID_NUM_SPECIES_ID),
            None
        );
        assert_eq!(Species::from_id(u32::MAX), None);
        assert_eq!(Species::melee().len(), 25);
        assert_eq!(Species::melee().last(), Some(&Species::Mmrnmhrm));
        assert_eq!(Species::KohrAh.id(), species_id::SPECIES_ID_KOHR_AH_ID);
        assert_eq!(
            Species::UrQuanProbe.id(),
            species_id::SPECIES_ID_UR_QUAN_PROBE_ID
        );
    }
}
