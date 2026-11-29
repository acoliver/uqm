//! Bounded SDL text buffer with the shipped BMP decoding behavior.
pub(super) struct CharacterBuffer {
    data: [u32; 256],
    head: usize,
    tail: usize,
    pub(super) last: u32,
}

impl CharacterBuffer {
    pub(super) const fn new() -> Self {
        Self {
            data: [0; 256],
            head: 0,
            tail: 0,
            last: 0,
        }
    }

    pub(super) fn clear(&mut self) {
        self.head = 0;
        self.tail = 0;
        self.last = 0;
    }

    pub(super) fn next(&mut self) -> u32 {
        if self.head == self.tail {
            return 0;
        }
        let result = self.data[self.head];
        self.head = (self.head + 1) & 255;
        result
    }

    pub(super) fn text_input(&mut self, text: &[u8]) {
        let mut i = 0;
        while i < text.len() && text[i] != 0 {
            let mut ch = u32::from(text[i]);
            i += 1;
            if (0xc0..0xe0).contains(&ch) {
                ch = ((ch & 0x1f) << 6) | u32::from(text[i] & 0x3f);
                i += 1;
            } else if (0xe0..0xf0).contains(&ch) {
                ch = ((ch & 0x0f) << 6) | u32::from(text[i] & 0x3f);
                i += 1;
                ch = (ch << 6) | u32::from(text[i] & 0x3f);
                i += 1;
            } else if ch >= 0xf0 {
                ch = 0xfffd;
                // The original driver skips every following high byte, including
                // any adjacent non-ASCII character, after an out-of-BMP sequence.
                while i < text.len() && text[i] > 0x7f {
                    i += 1;
                }
            }
            if ch == 0 {
                return;
            }
            let tail = (self.tail + 1) & 255;
            if tail != self.head {
                self.data[self.tail] = ch;
                self.tail = tail;
                self.last = ch;
            }
        }
    }
}
