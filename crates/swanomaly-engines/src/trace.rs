//! Checkpoints and the trace digest (§9.5, ADR 0019).
//!
//! A table writes its checkpoints field by field in little-endian order with a
//! [`CheckpointWriter`] (as ATM-11 writes its 92-byte checkpoints) and stores them in its
//! `Outcome`; [`trace_digest`] is the same digest as `Outcome::trace_digest`, for engine tests and
//! tools that hold checkpoints outside an `Outcome`.

use alloc::vec::Vec;

use swanomaly_fixmath::{Fx32, Fx64};
use swanomaly_primitives::hash::{Hash, tagged_hash_parts};
use swanomaly_primitives::tags;
use swanomaly_tsf::{CHECKPOINT_MAX_BYTES, Checkpoint, SimError};

/// Builds one checkpoint, little-endian, at most [`CHECKPOINT_MAX_BYTES`] bytes. Writing past the
/// limit is remembered and reported by [`CheckpointWriter::finish`].
pub struct CheckpointWriter {
    bytes: [u8; CHECKPOINT_MAX_BYTES],
    len: usize,
    overflow: bool,
}

impl Default for CheckpointWriter {
    fn default() -> Self {
        CheckpointWriter::new()
    }
}

impl CheckpointWriter {
    /// An empty writer.
    #[must_use]
    pub const fn new() -> CheckpointWriter {
        CheckpointWriter { bytes: [0; CHECKPOINT_MAX_BYTES], len: 0, overflow: false }
    }

    /// Appends raw bytes.
    pub fn bytes(&mut self, b: &[u8]) -> &mut Self {
        match self.bytes.get_mut(self.len..self.len + b.len()) {
            Some(dst) => {
                dst.copy_from_slice(b);
                self.len += b.len();
            }
            None => self.overflow = true,
        }
        self
    }

    /// Appends a `u8`.
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.bytes(&[v])
    }

    /// Appends a `u16`.
    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends a `u32`.
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends a `u64`.
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends an `i32`.
    pub fn i32(&mut self, v: i32) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends an `i64`.
    pub fn i64(&mut self, v: i64) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends an `i128` (16 bytes).
    pub fn i128(&mut self, v: i128) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends a Q32.32 value (8 bytes).
    pub fn fx64(&mut self, v: Fx64) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends a Q16.16 value (4 bytes).
    pub fn fx32(&mut self, v: Fx32) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends a Q32.32 value quantised to Q8.8 with rounding (2 bytes), as ATM-11's states.
    pub fn q8_8(&mut self, v: Fx64) -> &mut Self {
        self.bytes(&v.to_q8_8_round().to_le_bytes())
    }

    /// Bytes written so far.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// True when nothing was written.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The checkpoint, or [`SimError::CheckpointTooLarge`] if a write went past the limit.
    pub fn finish(&self) -> Result<Checkpoint, SimError> {
        if self.overflow {
            return Err(SimError::CheckpointTooLarge);
        }
        Checkpoint::from_slice(self.bytes.get(..self.len).unwrap_or(&[]))
    }
}

/// D = H("swanomaly/v1/trace", canonical bytes of every checkpoint), identical to
/// `Outcome::trace_digest` (§6.6 step 5, §9.5).
#[must_use]
pub fn trace_digest(checkpoints: &[Checkpoint]) -> Hash {
    let parts: Vec<&[u8]> = checkpoints.iter().map(Checkpoint::as_bytes).collect();
    tagged_hash_parts(tags::TRACE, &parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use swanomaly_tsf::Outcome;

    #[test]
    fn writer_is_little_endian_and_bounded() {
        let mut w = CheckpointWriter::new();
        w.u8(1).u16(0x0302).u32(0x0706_0504).i64(-1).fx64(Fx64::ONE);
        let c = w.finish().unwrap();
        assert_eq!(&c.as_bytes()[..7], &[1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(&c.as_bytes()[7..15], &[0xFF; 8]);
        assert_eq!(&c.as_bytes()[15..23], &[0, 0, 0, 0, 1, 0, 0, 0]);
        let mut big = CheckpointWriter::new();
        big.bytes(&[0; 250]).i64(0);
        assert_eq!(big.finish(), Err(SimError::CheckpointTooLarge));
    }

    #[test]
    fn digest_matches_outcome() {
        let mut out = Outcome::<3>::default();
        for (i, c) in out.checkpoints.iter_mut().enumerate() {
            let mut w = CheckpointWriter::new();
            w.u32(u32::try_from(i).unwrap()).i128(-5);
            *c = w.finish().unwrap();
        }
        assert_eq!(trace_digest(&out.checkpoints), out.trace_digest());
    }
}
