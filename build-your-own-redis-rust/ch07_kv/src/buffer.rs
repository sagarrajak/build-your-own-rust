//! A growable byte FIFO used for both input and output buffers.
//!
//! `consume()` only advances a cursor. When the dead prefix gets large enough
//! we compact it, so a long-lived pipelined connection does not keep every
//! byte it has ever received. This is the Rust version of the book's
//! `Buffer` exercise in chapter 6b.

#[derive(Default)]
pub struct Buffer {
    data: Vec<u8>,
    start: usize,
}

impl Buffer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.data.len() - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.data[self.start..]
    }

    pub fn append(&mut self, bytes: &[u8]) {
        self.data.extend_from_slice(bytes);
    }

    pub fn consume(&mut self, n: usize) {
        assert!(n <= self.len(), "consume past end of buffer");
        self.start += n;

        if self.start == self.data.len() {
            self.data.clear();
            self.start = 0;
        } else if self.start > 4096 && self.start * 2 >= self.data.len() {
            self.data.drain(..self.start);
            self.start = 0;
        }
    }

    pub fn clear(&mut self) {
        self.data.clear();
        self.start = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_and_consume() {
        let mut buf = Buffer::new();
        buf.append(b"hello");
        buf.append(b" world");
        assert_eq!(buf.as_slice(), b"hello world");

        buf.consume(6);
        assert_eq!(buf.as_slice(), b"world");
        assert_eq!(buf.len(), 5);
    }

    #[test]
    fn consumes_everything() {
        let mut buf = Buffer::new();
        buf.append(b"abc");
        buf.consume(3);
        assert!(buf.is_empty());
        assert!(buf.as_slice().is_empty());
    }

    #[test]
    fn compacts_long_lived_buffer() {
        let mut buf = Buffer::new();
        buf.append(&vec![b'x'; 20_000]);
        buf.consume(15_000);
        assert_eq!(buf.len(), 5_000);
        buf.append(b"tail");
        assert_eq!(buf.len(), 5_004);
    }
}
