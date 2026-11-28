use super::*;

fn pcm() -> Arc<MixerBuffer> {
    let mut buffer = MixerBuffer::new();
    buffer.data = Some(vec![1, 0, 2, 0].into());
    buffer.size = 4;
    buffer.sampsize = 2;
    buffer.org_freq = 44100;
    buffer.org_channels = 1;
    Arc::new(buffer)
}

#[test]
fn command_admission_does_not_consume_pcm_and_retirement_waits_for_both_channels() {
    let (mut control, mut voice) = voice();
    let buffer = pcm();
    control.send(Operation::Queue(1, buffer.clone()));
    control.send(Operation::Play);
    voice.commands();
    assert!(control.mailbox.returned.is_empty());
    assert_eq!(voice.sample(true), 0.75);
    assert_eq!(voice.sample(false), 0.75);
    assert!(control.mailbox.returned.is_empty());
    assert_eq!(voice.sample(true), 1.5);
    assert!(control.mailbox.returned.is_empty());
    assert_eq!(voice.sample(false), 1.5);
    let returned = control.mailbox.returned.pop().unwrap();
    assert!(returned.consumed);
    assert!(Arc::ptr_eq(&returned._buffer, &buffer));
}

#[test]
fn clearing_pending_commands_returns_pcm_without_completing_it_or_releasing_it_on_the_device() {
    let (mut control, mut voice) = voice();
    let buffer = pcm();
    let retained = Arc::downgrade(&buffer);
    control.send(Operation::Queue(1, buffer));
    control.send(Operation::Play);
    control.epoch += 1;
    control.send(Operation::Clear);
    voice.commands();
    assert_eq!(voice.sample(true), 0.0);
    let returned = control.mailbox.returned.pop().unwrap();
    assert!(!returned.consumed);
    assert_eq!(returned.epoch, 1);
    assert!(retained.upgrade().is_some());
    drop(returned);
    assert!(retained.upgrade().is_none());
}

#[test]
fn pause_resume_and_queue_reuse_keep_cursor_and_steady_state_storage() {
    let (mut control, mut voice) = voice();
    let capacity = voice.queue.capacity();
    let buffer = pcm();
    for _ in 0..20 {
        control.send(Operation::Queue(1, buffer.clone()));
        control.send(Operation::Play);
        voice.commands();
        assert_eq!(voice.sample(true), 0.75);
        control.send(Operation::Pause);
        voice.commands();
        assert_eq!(voice.sample(false), 0.0);
        control.send(Operation::Play);
        voice.commands();
        assert_eq!(voice.sample(false), 0.75);
        assert_eq!(voice.sample(true), 1.5);
        assert_eq!(voice.sample(false), 1.5);
        assert!(control.mailbox.returned.pop().unwrap().consumed);
        assert_eq!(voice.queue.capacity(), capacity);
    }
}
