//! Device-owned cursors. Control threads publish immutable PCM; only consumed
//! buffers return to the engine. No decoder or engine lock runs on the device.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use crossbeam_queue::ArrayQueue;

use super::buffer::{mixer_get_buffer, MixerBuffer};
use super::source::MixerSource;
use super::types::{BufferState, SourceState};

const QUEUED: usize = 128;
const COMMANDS: usize = 256;

#[derive(Debug)]
pub(crate) enum Operation {
    Queue(usize, Arc<MixerBuffer>),
    Play,
    Pause,
    Clear,
    Gain(f32),
}

#[derive(Debug)]
struct Command {
    epoch: u32,
    serial: u32,
    operation: Operation,
}

#[derive(Debug)]
struct Returned {
    epoch: u32,
    handle: usize,
    consumed: bool,
    _buffer: Arc<MixerBuffer>,
}

#[derive(Debug)]
struct Mailbox {
    commands: ArrayQueue<Command>,
    returned: ArrayQueue<Returned>,
    stopped: AtomicU32,
}

/// Control-side endpoint, serialized by its source lock.
#[derive(Debug)]
pub(crate) struct NativeSource {
    mailbox: Arc<Mailbox>,
    epoch: u32,
    serial: u32,
}

impl NativeSource {
    fn send(&mut self, operation: Operation) {
        self.serial = self
            .serial
            .checked_add(1)
            .unwrap_or_else(|| panic!("audio command serial exhausted"));
        assert!(
            self.mailbox
                .commands
                .push(Command {
                    epoch: self.epoch,
                    serial: self.serial,
                    operation
                })
                .is_ok(),
            "audio command queue full"
        );
    }
}

/// One cursor, created before the output device starts and retained until join.
pub(crate) struct Voice {
    mailbox: Arc<Mailbox>,
    queue: VecDeque<(usize, Arc<MixerBuffer>)>,
    cursor: MixerSource,
    epoch: u32,
    serial: u32,
}

pub(crate) fn voice() -> (NativeSource, Voice) {
    let mailbox = Arc::new(Mailbox {
        commands: ArrayQueue::new(COMMANDS),
        returned: ArrayQueue::new(COMMANDS + QUEUED),
        stopped: AtomicU32::new(0),
    });
    (
        NativeSource {
            mailbox: mailbox.clone(),
            epoch: 1,
            serial: 0,
        },
        Voice {
            mailbox,
            queue: VecDeque::with_capacity(QUEUED),
            cursor: MixerSource::new(),
            epoch: 1,
            serial: 0,
        },
    )
}

/// Reconcile consumption before reading or changing the engine-side queue.
pub(crate) fn sync(source: &mut MixerSource) {
    let Some(native) = source.native.as_ref() else {
        return;
    };
    while let Some(returned) = native.mailbox.returned.pop() {
        if returned.epoch != native.epoch || !returned.consumed {
            continue;
        }
        let buffer = mixer_get_buffer(returned.handle)
            .unwrap_or_else(|| panic!("consumed audio buffer was deleted"));
        let mut buffer = buffer.lock();
        buffer.state = BufferState::Processed as u32;
        source.prev_queued = Some(returned.handle);
        source.next_queued = buffer.next;
        source.processed_count += 1;
    }
    if source.state == SourceState::Playing
        && native.serial != 0
        && native.mailbox.stopped.load(Ordering::Acquire) == native.serial
    {
        source.state = SourceState::Stopped;
    }
}

pub(crate) fn command(source: &mut MixerSource, operation: Operation) {
    if let Some(native) = source.native.as_mut() {
        native.send(operation);
    }
}

pub(crate) fn gain(source: &mut MixerSource, gain: f32) {
    if source.gain != gain {
        source.gain = gain;
        command(source, Operation::Gain(gain));
    }
}

pub(crate) fn clear(source: &mut MixerSource) {
    if let Some(native) = source.native.as_mut() {
        native.epoch = native
            .epoch
            .checked_add(1)
            .unwrap_or_else(|| panic!("audio queue epoch exhausted"));
        native.send(Operation::Clear);
    }
}

pub(crate) fn queue(source: &mut MixerSource, handle: usize) {
    if source.native.is_some() {
        let buffer =
            mixer_get_buffer(handle).unwrap_or_else(|| panic!("queued audio buffer was deleted"));
        let snapshot = Arc::new(buffer.lock().clone());
        command(source, Operation::Queue(handle, snapshot));
    }
}

/// Rewind reconstructs the retained queue, including already consumed buffers.
pub(crate) fn rewind(source: &mut MixerSource) {
    if source.native.is_none() {
        return;
    }
    clear(source);
    source.processed_count = 0;
    let mut next = source.first_queued;
    while let Some(handle) = next {
        queue(source, handle);
        next = mixer_get_buffer(handle)
            .unwrap_or_else(|| panic!("rewound audio buffer was deleted"))
            .lock()
            .next;
    }
}

impl Voice {
    pub(crate) fn commands(&mut self) {
        // Bound callback work even while another thread continues publishing.
        for _ in 0..COMMANDS {
            let Some(command) = self.mailbox.commands.pop() else {
                break;
            };
            self.serial = command.serial;
            match command.operation {
                Operation::Queue(handle, buffer) => {
                    assert!(self.queue.len() < QUEUED, "device voice queue full");
                    self.queue.push_back((handle, buffer));
                }
                Operation::Play => self.cursor.state = SourceState::Playing,
                Operation::Pause => self.cursor.state = SourceState::Paused,
                Operation::Gain(gain) => self.cursor.gain = gain,
                Operation::Clear => {
                    while !self.queue.is_empty() {
                        self.return_front(false);
                    }
                    self.cursor.pos = 0;
                    self.cursor.count = 0;
                    self.cursor.sample_cache = 0.0;
                    self.cursor.state = SourceState::Initial;
                    self.epoch = command.epoch;
                }
            }
        }
    }

    fn return_front(&mut self, consumed: bool) {
        let (handle, buffer) = self
            .queue
            .pop_front()
            .unwrap_or_else(|| panic!("returning empty device queue"));
        assert!(
            self.mailbox
                .returned
                .push(Returned {
                    epoch: self.epoch,
                    handle,
                    consumed,
                    _buffer: buffer
                })
                .is_ok(),
            "audio return queue full"
        );
    }

    pub(crate) fn sample(&mut self, left: bool) -> f32 {
        if self.cursor.state != SourceState::Playing {
            return 0.0;
        }
        let Some((_, buffer)) = self.queue.front() else {
            self.mailbox.stopped.store(self.serial, Ordering::Release);
            return 0.0;
        };
        let sample = super::mix::next_source_sample(&mut self.cursor, buffer, left, 2, 2, 44100);
        if left || buffer.org_channels != 1 {
            self.cursor.sample_cache = sample;
        }
        if self.cursor.pos >= buffer.size && (!left || buffer.sampsize == 4) {
            self.cursor.pos = 0;
            self.return_front(true);
        }
        sample
    }
}

#[cfg(test)]
mod tests;
