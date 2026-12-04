use super::{args::Arguments, parse_rgb, text};

#[test]
fn decimal_arguments_preserve_scan_prefixes_and_stop_on_invalid_input() {
    let mut args = Arguments::new(b" \t-12 +34 56tail 78");
    assert_eq!(args.integer(), Some(-12));
    assert_eq!(args.integer(), Some(34));
    assert_eq!(args.integer(), Some(56));
    assert_eq!(args.integer(), None);
    assert_eq!(args.remaining(), b"tail 78");
}

#[test]
fn bounded_words_leave_the_unconsumed_bytes_for_the_next_scan() {
    let mut args = Arguments::new(b"  abcdef\tsecond\nthird");
    assert_eq!(args.word(3), Some(b"abc".as_slice()));
    assert_eq!(args.word(15), Some(b"def".as_slice()));
    assert_eq!(args.word(15), Some(b"second".as_slice()));
    assert_eq!(args.word(15), Some(b"third".as_slice()));
    assert_eq!(args.word(15), None);
}

#[test]
fn script_colors_keep_hex_prefix_sign_and_zero_alpha() {
    for (bytes, expected) in [
        (b" 0x1234ab trailing".as_slice(), (0x12, 0x34, 0xab, 0)),
        (b"ff00ff!".as_slice(), (255, 0, 255, 0)),
        (b"-1".as_slice(), (255, 255, 255, 0)),
        (b"0X0010ef".as_slice(), (0, 16, 239, 0)),
    ] {
        let color = parse_rgb(bytes).unwrap();
        assert_eq!((color.r, color.g, color.b, color.a), expected);
    }
    assert!(parse_rgb(b"invalid").is_none());
    assert!(parse_rgb(b"").is_none());
}

#[test]
fn owned_text_preserves_empty_rows_and_bounds_without_borrowing_the_buffer() {
    let mut source = b"first\n\nlast\n".to_vec();
    let lines: Vec<_> = text::lines(&source, 15).map(<[u8]>::to_vec).collect();
    source.fill(b'x');
    assert_eq!(
        lines.iter().map(|line| line.as_slice()).collect::<Vec<_>>(),
        vec![b"first".as_slice(), b"", b"last"]
    );
    let lines: Vec<_> = text::lines(b"a\nb\nc", 2).collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1], b"b");
    assert!(text::lines(b"", 15).next().is_none());
    assert!(text::lines(b"a", 0).next().is_none());
}

#[test]
fn all_shipped_slide_tables_parse_and_all_calls_resolve() {
    use super::script::{parse, Command};
    use std::{collections::BTreeSet, path::Path};
    use uqm_engine::{
        strings::owned_table::LoadedTextTable, test_support::native_session::ContentMount,
    };

    let content =
        ContentMount::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../sc2/content"));
    let mut pending = [
        c"base/cutscene/intro/intro.txt",
        c"base/cutscene/ending/ending.txt",
        c"addons/remix/4/cutscene/intro/intro.txt",
        c"addons/remix/4/cutscene/ending/ending.txt",
        c"base/cutscene/spins/ship00.txt",
        c"base/cutscene/spins/ship04.txt",
        c"base/cutscene/spins/ship10.txt",
    ]
    .map(ToOwned::to_owned)
    .to_vec();
    let mut seen = BTreeSet::new();
    while let Some(path) = pending.pop() {
        if !seen.insert(path.clone()) {
            continue;
        }
        let table = LoadedTextTable::load_file(content.content_directory(), &path)
            .unwrap_or_else(|error| panic!("{path:?}: {error}"));
        let (commands, issues) = parse(&table);
        assert!(issues.is_empty(), "{path:?}: {issues:?}");
        assert!(!commands.is_empty(), "{path:?}");
        pending.extend(commands.into_iter().filter_map(|command| match command {
            Command::Call(path) => Some(path),
            _ => None,
        }));
    }
    for path in [
        c"base/cutscene/ending/victory1.txt",
        c"base/cutscene/ending/victory2.txt",
        c"base/cutscene/ending/final.txt",
    ] {
        assert!(seen.contains(path), "wrapper omitted {path:?}");
    }
}
