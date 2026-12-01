/*
 * Copyright 2026 StayBlue
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#![allow(dead_code)]

use alac_encoder::{AlacEncoder, FormatDescription};

const CANARY: u8 = 0xa5;

/// A packet and the number of frames it holds
pub struct Packet {
    pub data: Vec<u8>,
    pub frames: usize,
}

pub struct Encoded {
    /// The magic cookie before encoding, as Apple's converter stores it
    pub initial_cookie: Vec<u8>,
    /// The magic cookie after encoding, with the largest packet's size
    pub final_cookie: Vec<u8>,
    pub packets: Vec<Packet>,
}

/// Encodes `samples` into buffers of exactly [`FormatDescription::max_packet_size`] bytes,
/// checking that the encoder writes nothing past them
pub fn encode(output_format: &FormatDescription, samples: &[i32]) -> Encoded {
    let mut encoder = AlacEncoder::new(output_format);
    let initial_cookie = encoder.magic_cookie();

    let size = output_format.max_packet_size();
    let mut buffer = vec![CANARY; size + 64];

    let packets = samples
        .chunks(encoder.frames() * encoder.channels())
        .map(|chunk| {
            let (output, after) = buffer.split_at_mut(size);
            let written = encoder.encode(chunk, output);

            assert!(
                after.iter().all(|&byte| byte == CANARY),
                "wrote past the output buffer"
            );

            Packet {
                data: output[..written].to_vec(),
                frames: chunk.len() / encoder.channels(),
            }
        })
        .collect();

    Encoded {
        initial_cookie,
        final_cookie: encoder.magic_cookie(),
        packets,
    }
}

/// A deterministic xorshift generator
pub struct Rng(u64);

impl Rng {
    pub fn new() -> Rng {
        Rng(0x9e37_79b9_7f4a_7c15)
    }

    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 32) as u32
    }

    /// A uniformly distributed `bits`-bit sample
    pub fn sample(&mut self, bits: u32) -> i32 {
        (self.next() as i32) >> (32 - bits)
    }
}

/// Full-scale noise after 512 frames of silence in every 4096
///
/// The encoder estimates the size of a compressed frame from its first eighth, so it tries to
/// compress these frames, which come out larger than uncompressed ones.
pub fn trap(bits: u32, channels: usize, frames: usize) -> Vec<i32> {
    let mut rng = Rng::new();

    (0..frames * channels)
        .map(|index| {
            if index / channels % 4096 < 512 {
                0
            } else {
                rng.sample(bits)
            }
        })
        .collect()
}

/// Full-scale noise
pub fn noise(bits: u32, channels: usize, frames: usize) -> Vec<i32> {
    let mut rng = Rng::new();

    (0..frames * channels).map(|_| rng.sample(bits)).collect()
}

/// Noise through resonators at 1500, 4500, 8000 and 12500 Hz (at 44.1 kHz), mixed differently
/// into each channel, peaking around half of full scale, plus a little noise of each channel's own
pub fn music(bits: u32, channels: usize, frames: usize) -> Vec<i32> {
    // 2·r·cos(ω) and r² for a pole radius r of 0.995, in 20-bit fixed point
    const RESONATORS: [(i64, i64); 4] = [
        (2039195, 1038116),
        (1672283, 1038116),
        (871747, 1038116),
        (-435296, 1038116),
    ];

    let mut rng = Rng::new();
    let mut state = [(0i64, 0i64); 4];
    let max = (1i64 << (bits - 1)) - 1;

    (0..frames * channels)
        .map(|index| {
            if index % channels == 0 {
                for (&(a1, a2), (y1, y2)) in RESONATORS.iter().zip(state.iter_mut()) {
                    let y = ((a1 * *y1 - a2 * *y2) >> 20) + i64::from(rng.sample(16));
                    *y2 = *y1;
                    *y1 = y;
                }
            }

            let channel = (index % channels) as i64;
            let mixed: i64 = state
                .iter()
                .zip(1..)
                .map(|(&(y, _), weight)| y * ((channel + weight) % 4 + 1))
                .sum();
            let own = i64::from(rng.sample(bits.min(20) - 12));

            (((mixed << 7) >> (32 - bits)) + own).clamp(-max - 1, max) as i32
        })
        .collect()
}
