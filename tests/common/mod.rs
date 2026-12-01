#![allow(dead_code)]

use alac_encoder::{AlacEncoder, FormatDescription};

const CANARY: u8 = 0xa5;

/// A packet and the number of frames it holds
pub struct Packet {
    pub data: Vec<u8>,
    pub frames: usize,
}

/// Encodes `samples` into buffers of exactly [`FormatDescription::max_packet_size`] bytes,
/// checking that the encoder writes nothing past them
pub fn encode(output_format: &FormatDescription, samples: &[i32]) -> (Vec<u8>, Vec<Packet>) {
    let mut encoder = AlacEncoder::new(output_format);
    let magic_cookie = encoder.magic_cookie();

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

    (magic_cookie, packets)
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

/// Smooth noise shared between the channels plus a little of each channel's own
pub fn music(bits: u32, channels: usize, frames: usize) -> Vec<i32> {
    let mut rng = Rng::new();
    let max = (1i64 << (bits - 1)) - 1;

    let mut common = 0i64;
    let mut own = vec![0i64; channels];
    let mut samples = Vec::with_capacity(frames * channels);

    for _ in 0..frames {
        common += i64::from(rng.sample(bits - 3)) - common / 64;

        for (channel, own) in own.iter_mut().enumerate() {
            *own += i64::from(rng.sample(bits - 7)) - *own / 16;

            let sample = common * (channel as i64 + 2) / (channels as i64 + 2) + *own;
            samples.push(sample.clamp(-max - 1, max) as i32);
        }
    }

    samples
}
