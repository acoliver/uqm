//! Pre-UMS `starcon2.NN` slot files: the compressed payload behind the
//! summary, decoded by the save codec.
use super::SaveSlots;
use std::io::Read;
use uqm_engine::host::FileStream;
use uqm_save::legacy::{
    decode_legacy_payload, decode_legacy_summary, LegacySave, LEGACY_SUMMARY_BYTES,
};
use uqm_save::lzh::Decoder;
use uqm_save::Summary;

fn open_legacy_slot(slots: &SaveSlots, slot: u16) -> anyhow::Result<(FileStream, Summary)> {
    let mut stream = slots.open_legacy(slot)?;
    let mut header = [0; LEGACY_SUMMARY_BYTES];
    stream.read_exact(&mut header)?;
    let summary = decode_legacy_summary(&header)?;
    Ok((stream, summary))
}

pub fn read_legacy_summary(slots: &SaveSlots, slot: u16) -> anyhow::Result<Summary> {
    open_legacy_slot(slots, slot).map(|(_, summary)| summary)
}

pub fn read_legacy_game(slots: &SaveSlots, slot: u16) -> anyhow::Result<LegacySave> {
    let (stream, summary) = open_legacy_slot(slots, slot)?;
    if !(2155..2186).contains(&summary.year_index) {
        anyhow::bail!("legacy save is corrupt or from an incompatible platform");
    }
    let decoder = Decoder::new(std::io::BufReader::new(stream))?;
    let len = decoder.len();
    Ok(decode_legacy_payload(&summary, decoder, len)?)
}
