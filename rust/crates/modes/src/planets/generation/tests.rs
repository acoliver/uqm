use super::*;
use crate::planets::generate::{
    identities::*,
    testing::{with_empty, NoEffects},
};

#[test]
fn registered_site_families_and_aliases_keep_content_identity() {
    use Generator::*;
    let families: &[(Generator, &[u8])] = &[
        (Default, &[0, u8::MAX]),
        (Sol, &[SOL_DEFINED]),
        (Shof, &[SHOFIXTI_DEFINED]),
        (Colony, &[START_COLONY_DEFINED]),
        (Spa, &[SPATHI_DEFINED]),
        (Melnorme, &[MELNORME0_DEFINED, MELNORME8_DEFINED]),
        (Pet, &[TALKING_PET_DEFINED]),
        (Chmmr, &[CHMMR_DEFINED]),
        (Syreen, &[SYREEN_DEFINED]),
        (Burv, &[BURVIXESE_DEFINED]),
        (Slylandro, &[SLYLANDRO_DEFINED]),
        (Dru, &[DRUUGE_DEFINED]),
        (Utw, &[BOMB_DEFINED, UTWIG_DEFINED]),
        (Thrad, &[AQUA_HELIX_DEFINED, THRADD_DEFINED]),
        (
            Myc,
            &[
                SUN_DEVICE_DEFINED,
                MYCON_DEFINED,
                EGG_CASE0_DEFINED,
                EGG_CASE1_DEFINED,
                EGG_CASE2_DEFINED,
            ],
        ),
        (Orz, &[TAALO_PROTECTOR_DEFINED, ORZ_DEFINED]),
        (Vault, &[SHIP_VAULT_DEFINED]),
        (Wreck, &[URQUAN_WRECK_DEFINED]),
        (Vux, &[MAIDENS_DEFINED, VUX_BEAST_DEFINED, VUX_DEFINED]),
        (Sam, &[SAMATRA_DEFINED]),
        (Zoq, &[ZOQFOT_DEFINED]),
        (Zfpscout, &[ZOQ_SCOUT_DEFINED]),
        (Pku, &[PKUNK_DEFINED]),
        (Sup, &[SUPOX_DEFINED]),
        (Yehat, &[YEHAT_DEFINED]),
        (Rainbow, &[RAINBOW_DEFINED]),
        (Ilw, &[ILWRATH_DEFINED]),
        (Andro, &[ANDROSYNTH_DEFINED]),
        (Trap, &[MYCON_TRAP_DEFINED]),
    ];
    assert_eq!(families.len(), 29);
    for (family, identities) in families {
        for &identity in *identities {
            assert_eq!(generator(identity), family, "content identity {identity}");
        }
    }
    for identity in MELNORME0_DEFINED..=MELNORME8_DEFINED {
        assert_eq!(*generator(identity), Melnorme);
    }
}

#[test]
fn independent_layouts_preserve_descriptors_and_next_random_draw() {
    for family in [Generator::Default, Generator::Sol] {
        with_empty(|first| {
            with_empty(|second| {
                first.rng.reseed(104729);
                second.rng.reseed(104729);
                family.generate_planets(first, &NoEffects);
                family.generate_planets(second, &NoEffects);
                assert_eq!(
                    format!("{:?}", first.planets),
                    format!("{:?}", second.planets)
                );
                assert_eq!(first.sun.num_planets, second.sun.num_planets);
                assert_eq!(first.rng.next_random(), second.rng.next_random());
            })
        });
    }
}
