//! Owned string tables: text (`STRTAB`) and binary (`BINTAB`) entries shared
//! by their owners and the entry views they hand out.

use std::{
    ffi::CStr,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
};

/// Set in every table identity, so identities stay apart from the drawable
/// numbers and allocation addresses observation journals key beside them.
const TABLE_IDENTITY: usize = 1 << (usize::BITS - 1);

/// A new table identity, never reused while the process runs.
pub(crate) fn new_table_identity() -> usize {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    TABLE_IDENTITY | NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A table entry a game record names: which table (its identity, never
/// dereferenced) and which entry is current (C: a `STRING` pointer).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntryRef {
    table: usize,
    index: u16,
}

impl EntryRef {
    /// The entry `index` of the table identified by `table`.
    pub fn new(table: usize, index: u16) -> Self {
        Self { table, index }
    }

    pub fn table(self) -> usize {
        self.table
    }

    pub fn index(self) -> u16 {
        self.index
    }

    /// The same table with entry `index` current (C: `SetAbsStringTableIndex`).
    pub fn with_index(self, index: u16) -> Self {
        Self { index, ..self }
    }
}

struct TextData {
    identity: usize,
    /// Each entry's bytes before its first NUL.
    strings: Vec<Option<Box<[u8]>>>,
    counts: Vec<u16>,
}

#[derive(Clone)]
pub struct LoadedBinaryTable(Rc<Vec<Vec<u8>>>);

impl LoadedBinaryTable {
    pub(super) fn from_entries(entries: Vec<Vec<u8>>) -> Self {
        Self(Rc::new(entries))
    }

    pub(crate) fn load(
        content: &crate::resource::Content,
        resource: &std::ffi::CStr,
    ) -> Result<Self, crate::resource::AssetLoadError> {
        let resolved = content.require(resource, crate::resource::AssetKind::Binary)?;
        let path = std::ffi::CString::new(resolved.descriptor)
            .map_err(|error| resolved.load_error(resource, error))?;
        super::getstr::load_binary_table(resolved.files, &path)
            .map_err(|error| resolved.load_error(resource, error))
    }

    pub(crate) fn entries(&self) -> &[Vec<u8>] {
        &self.0
    }

    pub(crate) fn entry(&self, index: u16) -> Option<&[u8]> {
        (!self.0.is_empty()).then(|| self.0[usize::from(index) % self.0.len()].as_slice())
    }
}

#[derive(Clone)]
pub struct LoadedTextTable(Rc<TextData>);

impl std::fmt::Debug for LoadedTextTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadedTextTable")
            .field("entries", &self.0.strings.len())
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct TextEntry {
    table: LoadedTextTable,
    index: usize,
}

impl TextEntry {
    pub fn index(&self) -> usize {
        self.index
    }

    pub fn next_entry(&self) -> Self {
        Self {
            table: self.table.clone(),
            index: (self.index + 1) % self.table.len(),
        }
    }

    /// The record form of this entry.
    pub fn entry_ref(&self) -> EntryRef {
        self.table.entry_ref(self.index as u16)
    }

    pub fn label(&self, index: u16) -> (&[u8], u16) {
        self.table.label(index)
    }

    pub fn current_label(&self) -> (&[u8], u16) {
        (
            self.table.text(self.index).unwrap_or_default(),
            self.table.0.counts[self.index],
        )
    }
}

impl LoadedTextTable {
    /// A table of the given entries, each without its terminator.
    pub fn new(strings: Vec<Vec<u8>>) -> Self {
        Self::from_entries(
            strings
                .into_iter()
                .map(|text| Some(text.into_boxed_slice()))
                .collect(),
        )
    }

    pub fn entry(&self, index: u16) -> Option<TextEntry> {
        (!self.is_empty()).then(|| TextEntry {
            table: self.clone(),
            index: usize::from(index) % self.len(),
        })
    }

    pub fn load(
        content: &crate::resource::Content,
        resource: &std::ffi::CStr,
    ) -> Result<Self, crate::resource::AssetLoadError> {
        let resolved = content.require(resource, crate::resource::AssetKind::Text)?;
        let path = std::ffi::CString::new(resolved.descriptor)
            .map_err(|error| resolved.load_error(resource, error))?;
        Self::load_file(resolved.files, &path).map_err(|error| resolved.load_error(resource, error))
    }

    /// A `STRTAB`-format file in the content directory.
    pub fn load_file(
        files: &crate::io::Dir,
        path: &CStr,
    ) -> Result<Self, crate::resource::FileError> {
        super::getstr::load_text_table(files, path)
    }

    pub(super) fn from_strings(strings: Vec<Vec<u8>>) -> Self {
        Self::from_entries(
            strings
                .into_iter()
                .map(|mut text| {
                    (!text.is_empty()).then(|| {
                        text.truncate(super::unicode::terminated_text(&text).len());
                        text.into_boxed_slice()
                    })
                })
                .collect(),
        )
    }

    fn from_entries(strings: Vec<Option<Box<[u8]>>>) -> Self {
        let counts = strings
            .iter()
            .map(|text| {
                text.as_ref()
                    .map_or(0, |text| super::unicode::count_utf8_bytes(text) as u16)
            })
            .collect();
        Self(Rc::new(TextData {
            identity: new_table_identity(),
            strings,
            counts,
        }))
    }

    /// This table with entry `index` current, as game records name it.
    pub fn entry_ref(&self, index: u16) -> EntryRef {
        EntryRef::new(self.0.identity, index)
    }

    pub fn len(&self) -> usize {
        self.0.strings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.strings.is_empty()
    }

    /// Entry `index`'s bytes before its first NUL.
    pub fn text(&self, index: usize) -> Option<&[u8]> {
        self.0.strings[index].as_deref()
    }

    pub fn label(&self, index: u16) -> (&[u8], u16) {
        if self.is_empty() {
            return (b"", 0);
        }
        let index = usize::from(index) % self.len();
        (self.text(index).unwrap_or_default(), self.0.counts[index])
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn fixture(strings: Vec<Vec<u8>>) -> Self {
        Self::from_strings(strings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_constructed_byte_labels_keep_their_decoder_contract() {
        let table = LoadedTextTable::from_strings(vec![
            vec![0xed, 0xa0, 0x80, 0],
            vec![0xf7, 0xbf, 0xbf, 0xbf, 0],
            vec![b'a', 0, 0xff, 0],
        ]);
        assert_eq!(table.label(0).1, 1);
        assert_eq!(table.label(1).1, 1);
        assert_eq!(table.label(2), (b"a".as_slice(), 1));
        assert_eq!(table.text(0).unwrap(), [0xed, 0xa0, 0x80]);
        assert_eq!(table.text(1).unwrap(), [0xf7, 0xbf, 0xbf, 0xbf]);
    }

    #[test]
    fn text_views_use_entry_bounds_and_preserve_embedded_terminators() {
        let owner = LoadedTextTable::from_strings(vec![b"ab\0cd\0".to_vec(), Vec::new()]);
        assert_eq!(owner.text(0), Some(b"ab".as_slice()));
        assert_eq!(owner.text(1), None);
        assert!(std::panic::catch_unwind(|| owner.text(2)).is_err());
    }

    #[test]
    fn binary_views_retain_full_entries_and_wrap() {
        let large = vec![0x7b; 65537];
        let owner = LoadedBinaryTable::from_entries(vec![large.clone(), Vec::new(), vec![1, 0, 4]]);
        assert_eq!(owner.entry(3), Some(large.as_slice()));
        assert_eq!(owner.entry(1), Some([].as_slice()));
        assert_eq!(owner.entries(), [large, Vec::new(), vec![1, 0, 4]]);
        assert!(LoadedBinaryTable::from_entries(Vec::new())
            .entry(0)
            .is_none());
    }

    #[test]
    fn labels_wrap_and_keep_unicode_character_counts_after_the_owner_drops() {
        let owner = LoadedTextTable::from_strings(vec![
            b"ab\0cd\0".to_vec(),
            Vec::new(),
            "éclair\0".as_bytes().to_vec(),
        ]);
        assert_eq!(owner.label(3), (b"ab".as_slice(), 2));
        assert_eq!(owner.label(1), (b"".as_slice(), 0));
        assert_eq!(owner.label(2), ("éclair".as_bytes(), 6));
        let selected = owner.entry(2).unwrap();
        drop(owner);
        assert_eq!(selected.current_label(), ("éclair".as_bytes(), 6));
        assert_eq!(selected.next_entry().current_label(), (b"ab".as_slice(), 2));
    }

    /// #952: a string table loaded from the index belongs to its loader;
    /// dropping it frees its own storage and the resource loads again.
    #[test]
    #[serial_test::serial]
    fn indexed_string_tables_release_by_drop_and_load_again() {
        let mount = crate::io::fixture::TempMount::new();
        mount.write("text.rmp", b"test.strings = STRTAB:strings.txt\n");
        mount.write("strings.txt", b"#(first)\nhello\n#(second)\nworld\n");
        let content = mount.content(c"text.rmp");
        for _ in 0..2 {
            let table = LoadedTextTable::load(&content, c"test.strings")
                .unwrap_or_else(|error| panic!("indexed string table: {error}"));
            assert_eq!(table.text(1), Some(b"world".as_slice()));
            let storage = Rc::downgrade(&table.0);
            drop(table);
            assert!(storage.upgrade().is_none(), "dropping frees the table");
        }
        let mut revised = content.revise();
        assert!(revised.remove("test.strings"));
    }

    #[test]
    fn entry_refs_name_one_table_and_the_current_entry() {
        let owner = LoadedTextTable::new(vec![b"a".to_vec(), b"b".to_vec()]);
        let other = LoadedTextTable::new(vec![b"a".to_vec()]);
        let first = owner.entry_ref(0);
        assert_eq!(owner.entry(1).unwrap().entry_ref(), first.with_index(1));
        assert_eq!(first.index(), 0);
        assert_ne!(first.table(), other.entry_ref(0).table());
        assert_eq!(owner.clone().entry_ref(0), first);
        assert_ne!(first.table() & TABLE_IDENTITY, 0);
    }

    /// A table loaded after another is released never takes its identity,
    /// wherever the allocator places it.
    #[test]
    fn released_table_identities_are_not_reused() {
        let first = LoadedTextTable::new(vec![b"a".to_vec()]).entry_ref(0);
        let second = LoadedTextTable::new(vec![b"a".to_vec()]).entry_ref(0);
        assert_ne!(first.table(), second.table());
    }
}
