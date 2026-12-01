/*
 * This file incorporates material from Apple's ALAC library, licensed under
 * the Apache License, Version 2.0:
 *
 * Copyright (c) 2011 Apple Inc. All rights reserved.
 *
 * and from rust-alac-encoder, licensed under the Apache License, Version 2.0
 * or the MIT License:
 *
 * Copyright (c) 2019 Linus Unnebäck
 *
 * Modifications Copyright 2026 StayBlue, licensed under the Apache License,
 * Version 2.0. See the LICENSE file in the project root for details.
 */

/// Writes bits, most significant first, to a byte buffer
///
/// Bits past the end of the buffer are dropped but still advance the position, so the encoder can
/// size a frame that does not fit and replace it with one that does.
pub struct BitBuffer<'a> {
    buffer: &'a mut [u8],
    position: usize,
}

impl<'a> BitBuffer<'a> {
    pub fn new(buffer: &'a mut [u8]) -> BitBuffer<'a> {
        BitBuffer {
            buffer,
            position: 0,
        }
    }

    #[inline(always)]
    pub fn write_lte25(&mut self, bit_values: u32, num_bits: usize) {
        debug_assert!(num_bits > 0 && num_bits <= 25);

        let index = self.position >> 3;
        let shift = 32 - (self.position & 7) - num_bits;

        let mask = ((!0u32) >> (32 - num_bits)) << shift;
        let bits = (bit_values << shift) & mask;

        if let Some(target) = self.buffer.get_mut(index..index + 4) {
            let target = <&mut [u8; 4]>::try_from(target).unwrap();
            let curr = u32::from_be_bytes(*target);

            *target = (bits | (curr & !mask)).to_be_bytes();
        } else {
            self.write_tail(index, bits, mask);
        }

        self.position += num_bits;
    }

    /// Writes the masked bits of a big-endian word at `index` that lie within the buffer
    #[cold]
    fn write_tail(&mut self, index: usize, bits: u32, mask: u32) {
        if let Some(tail) = self.buffer.get_mut(index..) {
            for (byte, shift) in tail.iter_mut().zip([24, 16, 8, 0]) {
                let byte_mask = (mask >> shift) as u8;
                *byte = ((bits >> shift) as u8) | (*byte & !byte_mask);
            }
        }
    }

    pub fn write(&mut self, bit_values: u32, num_bits: usize) {
        debug_assert!(num_bits > 0 && num_bits <= 32);

        if num_bits > 25 {
            self.write_lte25(bit_values >> 16, num_bits - 16);
            self.write_lte25(bit_values, 16);
        } else {
            self.write_lte25(bit_values, num_bits);
        }
    }

    /// Align bit buffer to next byte boundary, writing zeros if requested
    pub fn byte_align(&mut self) {
        let bit = self.position & 7;

        if bit == 0 {
            return;
        }

        self.write_lte25(0, 8 - bit);
    }

    pub fn position(&self) -> usize {
        self.position
    }

    pub fn set_position(&mut self, position: usize) {
        self.position = position;
    }
}

#[cfg(test)]
mod tests {
    use super::BitBuffer;

    #[test]
    fn it_writes_bits_most_significant_first() {
        let mut buffer = [0xff; 6];
        let mut bits = BitBuffer::new(&mut buffer);

        bits.write_lte25(0b101, 3);
        bits.write_lte25(0, 9);
        bits.write(0xdead_beef, 32);
        bits.byte_align();

        assert_eq!(bits.position(), 48);
        assert_eq!(buffer, [0b1010_0000, 0b0000_1101, 0xea, 0xdb, 0xee, 0xf0]);
    }

    #[test]
    fn it_keeps_writes_inside_the_buffer() {
        let mut backing = [0x55; 8];
        let (buffer, after) = backing.split_at_mut(3);
        let mut bits = BitBuffer::new(buffer);

        bits.write_lte25(0x1ff, 9);
        bits.write(0, 32);
        bits.write_lte25(0x1ff_ffff, 25);

        assert_eq!(bits.position(), 66);
        assert_eq!(buffer, [0xff, 0x80, 0x00]);
        assert_eq!(after, [0x55; 5]);
    }

    #[test]
    fn it_overwrites_bits_after_rewinding() {
        let mut buffer = [0; 2];
        let mut bits = BitBuffer::new(&mut buffer);

        bits.write_lte25(0x1fff, 13);
        bits.set_position(4);
        bits.write_lte25(0, 6);
        bits.byte_align();

        assert_eq!(buffer, [0xf0, 0x00]);
    }
}
