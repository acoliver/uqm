//! FIFO packet ownership, including a partially written front packet.
use super::packet::Packet;
use std::{collections::VecDeque, io};

#[derive(Debug)]
struct QueuedFrame {
    kind: usize,
    bytes: Vec<u8>,
    cursor: usize,
}

#[derive(Debug, Default)]
pub struct PacketQueue {
    packets: VecDeque<QueuedFrame>,
    pub sent_by_type: [usize; 18],
}
impl PacketQueue {
    pub fn push(&mut self, packet: Packet) {
        self.packets.push_back(QueuedFrame {
            kind: packet.kind(),
            bytes: packet.encode(),
            cursor: 0,
        });
    }
    pub fn len(&self) -> usize {
        self.packets.len()
    }
    pub fn is_empty(&self) -> bool {
        self.packets.is_empty()
    }
    pub fn front_bytes(&self) -> Option<&[u8]> {
        self.packets.front().map(|frame| frame.bytes.as_slice())
    }
    pub fn front_cursor(&self) -> Option<usize> {
        self.packets.front().map(|frame| frame.cursor)
    }
    pub fn flush(&mut self, mut send: impl FnMut(&[u8]) -> io::Result<usize>) -> io::Result<()> {
        while let Some(frame) = self.packets.front_mut() {
            while frame.cursor < frame.bytes.len() {
                match send(&frame.bytes[frame.cursor..]) {
                    Ok(0) => return Err(io::ErrorKind::BrokenPipe.into()),
                    Ok(count) => frame.cursor += count,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                }
            }
            self.sent_by_type[frame.kind] += 1;
            self.packets.pop_front();
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "packetq_tests.rs"]
mod tests;
