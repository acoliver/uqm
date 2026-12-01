//! Validated big-endian BINTAB payloads. Binary entries are not text.
use super::owned_table::LoadedBinaryTable;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum BinaryTableError {
    #[error("binary table needs an eight-byte header")]
    Header,
    #[error("binary table has no room for {count} entry lengths")]
    Lengths { count: u32 },
    #[error("binary table has no room for {count} extra words")]
    ExtraWords { count: u32 },
    #[error("binary table entry {index} needs {length} bytes, only {remaining} remain")]
    Entry {
        index: usize,
        length: u32,
        remaining: usize,
    },
}

fn word(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

pub(super) fn table_from_binary(file: &[u8]) -> Result<LoadedBinaryTable, BinaryTableError> {
    let header = file.get(..8).ok_or(BinaryTableError::Header)?;
    let count = word(header);
    let extra_words = word(&header[4..]);
    let rest = &file[8..];
    if count as usize > rest.len() / 4 {
        return Err(BinaryTableError::Lengths { count });
    }
    let (lengths, rest) = rest.split_at(count as usize * 4);
    if extra_words as usize > rest.len() / 4 {
        return Err(BinaryTableError::ExtraWords { count: extra_words });
    }
    let mut data = &rest[extra_words as usize * 4..];
    let entries = lengths
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .map(|(index, bytes)| {
            let length = word(bytes);
            let (entry, rest) =
                data.split_at_checked(length as usize)
                    .ok_or(BinaryTableError::Entry {
                        index,
                        length,
                        remaining: data.len(),
                    })?;
            data = rest;
            Ok(entry.to_vec())
        })
        .collect::<Result<Vec<_>, BinaryTableError>>()?;
    Ok(LoadedBinaryTable::from_entries(entries))
}
