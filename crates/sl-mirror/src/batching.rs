//! Batcher.cs and Unbatcher.cs.
use crate::compression::{compress_var_uint, decompress_var_uint, var_uint_size};
use crate::{Error, NetworkReader, NetworkWriter, Result};
use std::collections::VecDeque;

pub const TIMESTAMP_SIZE: usize = 8;
pub fn message_header_size(size: usize) -> usize {
    var_uint_size(size as u64)
}
pub fn max_message_overhead(size: usize) -> usize {
    TIMESTAMP_SIZE + message_header_size(size)
}

/// Reusable length-prefixed messages shared by several recipients.
#[derive(Default)]
pub struct MessageGroup {
    frames: NetworkWriter,
    ends: Vec<usize>,
}
impl MessageGroup {
    pub fn clear(&mut self) {
        self.frames.reset();
        self.ends.clear();
    }
    pub fn push(&mut self, message: &[u8]) {
        compress_var_uint(&mut self.frames, message.len() as u64);
        self.frames.write_bytes(message);
        self.ends.push(self.frames.position());
    }
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }
}

#[derive(Debug)]
pub struct Batcher {
    threshold: usize,
    // Pending batches first, followed by drained writers ready for reuse.
    batches: VecDeque<NetworkWriter>,
    pending: usize,
}
impl Batcher {
    pub fn new(threshold: usize) -> Self {
        Self {
            threshold,
            pending: 0,
            batches: VecDeque::new(),
        }
    }
    fn remaining(&self) -> usize {
        self.pending.checked_sub(1).map_or(0, |i| {
            self.threshold.saturating_sub(self.batches[i].position())
        })
    }
    fn batch(&mut self, size: usize, timestamp: f64) -> &mut NetworkWriter {
        if self.remaining() < size {
            if self.pending == self.batches.len() {
                self.batches.push_back(NetworkWriter::default());
            }
            let w = &mut self.batches[self.pending];
            w.reset();
            w.buffer.reserve_exact(TIMESTAMP_SIZE + size);
            w.write_f64(timestamp);
            self.pending += 1;
        }
        &mut self.batches[self.pending - 1]
    }
    /// A single oversized message forms its own batch. Only the first
    /// timestamp in a batch is transmitted.
    pub fn add_message(&mut self, message: &[u8], timestamp: f64) {
        let size = message_header_size(message.len()) + message.len();
        let batch = self.batch(size, timestamp);
        compress_var_uint(batch, message.len() as u64);
        batch.write_bytes(message);
    }
    /// Copy complete runs of frames, splitting only at message boundaries.
    pub fn add_group(&mut self, group: &MessageGroup, timestamp: f64) {
        let mut start = 0;
        let mut ends = group.ends.as_slice();
        while let Some(&first) = ends.first() {
            let size = first - start;
            let remaining = self.remaining();
            let available = if size <= remaining {
                remaining
            } else {
                self.threshold.saturating_sub(TIMESTAMP_SIZE)
            };
            let n = ends.partition_point(|&end| end - start <= available).max(1);
            let end = ends[n - 1];
            self.batch(end - start, timestamp)
                .write_bytes(&group.frames.as_slice()[start..end]);
            start = end;
            ends = &ends[n..];
        }
    }
    /// Drains completed batches first, followed by the current partial batch.
    pub fn get_batch(&mut self, out: &mut NetworkWriter) -> Result<bool> {
        if self.pending == 0 {
            return Ok(false);
        }
        if out.position() != 0 {
            return Err(Error::Invalid("GetBatch needs a fresh writer"));
        }
        out.write_bytes(self.next_batch().unwrap());
        Ok(true)
    }
    /// Transport copies into its shared packet while the writer stays pooled.
    pub fn next_batch(&mut self) -> Option<&[u8]> {
        self.pending = self.pending.checked_sub(1)?;
        self.batches.rotate_left(1);
        Some(self.batches.back()?.as_slice())
    }
    pub fn pop_batch(&mut self) -> Option<Vec<u8>> {
        self.next_batch().map(<[u8]>::to_vec)
    }
}

#[derive(Debug, Default)]
pub struct Unbatcher<'a> {
    batches: VecDeque<(NetworkReader<'a>, f64)>,
}
impl<'a> Unbatcher<'a> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn batches_count(&self) -> usize {
        self.batches.len()
    }
    pub fn add_batch(&mut self, batch: &'a [u8]) -> Result<()> {
        let mut r = NetworkReader::new(batch);
        let timestamp = r.read_f64()?;
        self.batches.push_back((r, timestamp));
        Ok(())
    }
    /// A batch stays queued until the next call after its final message.
    /// Drop malformed frames instead of interpreting their tail as a new message.
    pub fn get_next_message(&mut self) -> Result<Option<(&'a [u8], f64)>> {
        if self
            .batches
            .front()
            .is_some_and(|(r, _)| r.remaining() == 0)
        {
            self.batches.pop_front();
        }
        let Some((r, time)) = self.batches.front_mut() else {
            return Ok(None);
        };
        if r.remaining() == 0 {
            return Ok(None);
        }
        let result = decompress_var_uint(r).and_then(|len| {
            if len > i32::MAX as u64 {
                return Err(Error::LengthLimit);
            }
            r.read_bytes(len as usize)
        });
        match result {
            Ok(bytes) => Ok(Some((bytes, *time))),
            Err(e) => {
                self.batches.pop_front();
                Err(e)
            }
        }
    }
}

#[test]
fn reservations_follow_frame_boundaries() {
    let mut group = MessageGroup::default();
    for _ in 0..100 {
        group.push(&[0; 15]);
    }
    let mut b = Batcher::new(40);
    b.add_group(&group, 0.);
    assert_eq!(b.pending, 50);
    assert!(b.batches.iter().all(|w| w.buffer.capacity() == 40));
    let first = b.batches[0].as_slice().as_ptr();
    while b.next_batch().is_some() {}
    b.add_group(&group, 1.);
    assert_eq!(b.next_batch().unwrap().as_ptr(), first);
}

#[test]
fn shared_frames_preserve_batch_boundaries() {
    for limit in [8, 15, 25, 100, 1024] {
        let mut group = MessageGroup::default();
        let mut a = Batcher::new(limit);
        let mut b = Batcher::new(limit);
        a.add_message(&[3], 1.);
        b.add_message(&[3], 1.);
        for len in [3, 7, 241, 1, 10] {
            let msg = vec![42; len];
            a.add_message(&msg, 2.);
            group.push(&msg);
        }
        b.add_group(&group, 2.);
        while let Some(batch) = a.pop_batch() {
            assert_eq!(b.pop_batch(), Some(batch));
        }
        assert_eq!(b.pop_batch(), None);
    }
}
