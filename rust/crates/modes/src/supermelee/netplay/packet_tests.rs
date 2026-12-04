use super::packet::{DecodeError, Packet};

fn vectors() -> Vec<(Packet, Vec<u8>)> {
    vec![
        (
            Packet::Init {
                protocol: [0, 4],
                version: [0, 8, 0],
            },
            vec![0, 12, 0, 0, 0, 4, 0, 0, 0, 8, 0, 0],
        ),
        (Packet::Ping(0x0102_0304), vec![0, 8, 0, 1, 1, 2, 3, 4]),
        (Packet::Ack(0x0102_0304), vec![0, 8, 0, 2, 1, 2, 3, 4]),
        (Packet::Ready, vec![0, 4, 0, 3]),
        (
            Packet::Fleet {
                side: 1,
                ships: vec![(0, 24), (13, 255)],
            },
            vec![0, 12, 0, 4, 1, 0, 0, 2, 0, 24, 13, 255],
        ),
        (
            Packet::TeamName {
                side: 1,
                name: b"AB".to_vec(),
            },
            vec![0, 10, 0, 5, 1, 0, b'A', b'B', 0, 0],
        ),
        (Packet::Handshake0, vec![0, 4, 0, 6]),
        (Packet::Handshake1, vec![0, 4, 0, 7]),
        (Packet::HandshakeCancel, vec![0, 4, 0, 8]),
        (Packet::HandshakeCancelAck, vec![0, 4, 0, 9]),
        (
            Packet::SeedRandom(0x0102_0304),
            vec![0, 8, 0, 10, 1, 2, 3, 4],
        ),
        (
            Packet::InputDelay(0x0102_0304),
            vec![0, 8, 0, 11, 1, 2, 3, 4],
        ),
        (
            Packet::SelectShip(0x1234),
            vec![0, 8, 0, 12, 0x12, 0x34, 0, 0],
        ),
        (Packet::BattleInput(0x5a), vec![0, 8, 0, 13, 0x5a, 0, 0, 0]),
        (
            Packet::FrameCount(0x0102_0304),
            vec![0, 8, 0, 14, 1, 2, 3, 4],
        ),
        (
            Packet::Checksum {
                frame: 0x0102_0304,
                checksum: 0xa1b2_c3d4,
            },
            vec![0, 12, 0, 15, 1, 2, 3, 4, 0xa1, 0xb2, 0xc3, 0xd4],
        ),
        (Packet::Abort(0x1234), vec![0, 8, 0, 16, 0x12, 0x34, 0, 0]),
        (Packet::Reset(0x1234), vec![0, 8, 0, 17, 0x12, 0x34, 0, 0]),
    ]
}

#[test]
fn protocol_04_emits_the_exact_eighteen_frame_vectors() {
    for (packet, expected) in vectors() {
        assert_eq!(packet.encode(), expected, "packet kind {}", packet.kind());
        assert_eq!(Packet::decode(&expected), Ok((packet, expected.len())));
    }
}

#[test]
fn every_frame_prefix_is_incomplete_until_the_full_frame_arrives() {
    for (packet, bytes) in vectors() {
        for end in 0..bytes.len() {
            assert_eq!(Packet::decode(&bytes[..end]), Err(DecodeError::Incomplete));
        }
        assert_eq!(Packet::decode(&bytes), Ok((packet, bytes.len())));
    }
}

#[test]
fn decoding_a_frame_returns_the_consumed_prefix_and_preserves_coalesced_suffix() {
    let first = Packet::BattleInput(7).encode();
    let second = Packet::Reset(3).encode();
    let wire = [first.as_slice(), second.as_slice()].concat();
    let (packet, consumed) = Packet::decode(&wire).unwrap();
    assert_eq!(packet, Packet::BattleInput(7));
    assert_eq!(consumed, first.len());
    assert_eq!(
        Packet::decode(&wire[consumed..]),
        Ok((Packet::Reset(3), second.len()))
    );
}
