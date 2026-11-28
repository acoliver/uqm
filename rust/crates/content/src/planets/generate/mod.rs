//! System generators ported from `planets/generate/*.c`.

pub mod andro;
pub mod burv;
pub mod chmmr;
pub mod colony;
pub mod default;
pub mod dru;
pub mod home_contact;
pub mod ilw;
pub mod melnorme;
pub mod myc;
pub mod orz;
pub mod pet;
pub mod pku;
pub mod rainbow;
pub mod sam;
pub mod shof;
pub mod slylandro;
pub mod sol;
pub mod spa;
pub mod special;
pub mod sup;
pub mod syreen;
pub mod thrad;
pub mod trap;
pub mod utw;
pub mod vault;
pub mod vux;
pub mod wreck;
pub mod yehat;
pub mod zfpscout;
pub mod zoq;

#[cfg(any(test, feature = "test-support"))]
mod test_npcs;

pub mod calc;
pub mod consts;
pub mod orbit_tables;
pub mod orbits;
pub mod surface;

pub mod host;
pub mod identities;

#[cfg(any(test, feature = "test-support"))]
pub mod testing;
