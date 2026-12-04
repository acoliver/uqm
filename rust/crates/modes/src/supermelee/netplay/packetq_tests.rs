use super::super::packet::Packet;
use super::PacketQueue;
use std::io;

#[test]
fn short_writes_and_interruptions_resume_the_front_frame_in_order() {
    let mut queue = PacketQueue::default();
    let first = Packet::BattleInput(9);
    let second = Packet::Reset(7);
    let expected = [first.encode(), second.encode()].concat();
    queue.push(first);
    queue.push(second);

    let mut output = Vec::new();
    let mut calls = 0;
    queue
        .flush(|remaining| {
            calls += 1;
            if calls == 2 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let count = remaining.len().min(3);
            output.extend_from_slice(&remaining[..count]);
            Ok(count)
        })
        .unwrap();

    assert_eq!(output, expected);
    assert!(queue.is_empty());
    assert_eq!(queue.sent_by_type[13], 1);
    assert_eq!(queue.sent_by_type[17], 1);
}

#[test]
fn a_failed_partial_write_keeps_its_cursor_for_the_next_flush() {
    let mut queue = PacketQueue::default();
    let packet = Packet::BattleInput(11);
    let expected = packet.encode();
    let expected_cursor = 3;
    queue.push(packet);

    let mut first_chunk = Vec::new();
    let mut writes = 0;
    let failure = queue
        .flush(|remaining| {
            writes += 1;
            if writes == 2 {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            let count = remaining.len().min(3);
            first_chunk.extend_from_slice(&remaining[..count]);
            Ok(count)
        })
        .unwrap_err();
    assert_eq!(failure.kind(), io::ErrorKind::WouldBlock);
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.front_bytes(), Some(expected.as_slice()));
    assert_eq!(queue.front_cursor(), Some(expected_cursor));

    let mut remainder = Vec::new();
    queue
        .flush(|bytes| {
            remainder.extend_from_slice(bytes);
            Ok(bytes.len())
        })
        .unwrap();
    assert_eq!([first_chunk, remainder].concat(), expected);
    assert!(queue.is_empty());
    assert_eq!(queue.sent_by_type[13], 1);
}

#[test]
fn zero_write_reports_broken_pipe_without_retiring_the_front_frame() {
    let mut queue = PacketQueue::default();
    let packet = Packet::BattleInput(13);
    let expected = packet.encode();
    queue.push(packet);

    let error = queue.flush(|_| Ok(0)).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    assert_eq!(queue.front_bytes(), Some(expected.as_slice()));
    assert_eq!(queue.front_cursor(), Some(0));
    assert_eq!(queue.sent_by_type[13], 0);
}
