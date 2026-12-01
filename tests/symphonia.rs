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

//! Decodes the encoder's output with Symphonia's ALAC decoder.

mod common;

use alac_encoder::FormatDescription;
use symphonia_codec_alac::AlacDecoder;
use symphonia_core::audio::Position;
use symphonia_core::codecs::audio::well_known::CODEC_ID_ALAC;
use symphonia_core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia_core::packet::Packet;
use symphonia_core::units::{Duration, Timestamp};

const FRAMES: usize = 4096 + 1000;

/// The speaker of each ALAC channel, by channel count
const POSITIONS: [&[Position]; 8] = [
    &[Position::FRONT_CENTER],
    &[Position::FRONT_LEFT, Position::FRONT_RIGHT],
    &[C, L, R],
    &[C, L, R, Position::REAR_CENTER],
    &[C, L, R, LS, RS],
    &[C, L, R, LS, RS, Position::LFE1],
    &[C, L, R, LS, RS, Position::REAR_CENTER, Position::LFE1],
    &[
        C,
        Position::FRONT_LEFT_CENTER,
        Position::FRONT_RIGHT_CENTER,
        L,
        R,
        LS,
        RS,
        Position::LFE1,
    ],
];

const C: Position = Position::FRONT_CENTER;
const L: Position = Position::FRONT_LEFT;
const R: Position = Position::FRONT_RIGHT;
const LS: Position = Position::REAR_LEFT;
const RS: Position = Position::REAR_RIGHT;

/// Encodes and decodes `samples`, checking each channel lands on its speaker
fn assert_round_trips(bits: u32, channels: usize, samples: &[i32]) {
    assert_round_trips_in(4096, bits, channels, samples);
}

fn assert_round_trips_in(frame_size: u32, bits: u32, channels: usize, samples: &[i32]) {
    let output_format = FormatDescription::alac(44100.0, frame_size, channels as u32, bits);
    let encoded = common::encode(&output_format, samples);
    let cookie = encoded.final_cookie;

    let largest = encoded.packets.iter().map(|packet| packet.data.len()).max();
    assert_eq!(
        cookie[12..16],
        (largest.unwrap() as u32).to_be_bytes(),
        "maxFrameBytes"
    );
    assert_eq!(cookie[..12], encoded.initial_cookie[..12]);
    assert_eq!(cookie[16..], encoded.initial_cookie[16..]);

    let mut params = AudioCodecParameters::new();
    params
        .for_codec(CODEC_ID_ALAC)
        .with_extra_data(cookie.into_boxed_slice());
    let mut decoder = AlacDecoder::try_new(&params, &AudioDecoderOptions::default()).unwrap();
    let layout = decoder.codec_params().channels.clone().unwrap();

    let mut planes = vec![Vec::new(); channels];
    let mut pts = 0;

    for packet in encoded.packets {
        let frames = packet.frames as u64;
        let packet = Packet::new(0, Timestamp::new(pts), Duration::new(frames), packet.data);
        pts += frames as i64;

        let mut decoded = Vec::new();
        decoder
            .decode(&packet)
            .unwrap()
            .copy_to_vecs_planar::<i32>(&mut decoded);

        for (plane, decoded) in planes.iter_mut().zip(decoded) {
            // Symphonia scales samples to 32 bits.
            plane.extend(decoded.iter().map(|sample| sample >> (32 - bits)));
        }
    }

    for (channel, &position) in POSITIONS[channels - 1].iter().enumerate() {
        let expected: Vec<i32> = samples
            .iter()
            .skip(channel)
            .step_by(channels)
            .copied()
            .collect();

        // Symphonia orders the planes by speaker, but places the 6.1 and 7.1 channels other than
        // Apple's channel order and FFmpeg do, so only check those decode to some plane.
        let plane = if channels < 7 {
            layout.get_canonical_index_for_positioned_channel(position)
        } else {
            planes.iter().position(|plane| *plane == expected)
        };

        assert!(
            plane.map_or(false, |plane| planes[plane] == expected),
            "channel {} of {} at {} bits",
            channel,
            channels,
            bits
        );
    }
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_round_trips_every_channel_count() {
    for channels in 1..=8 {
        assert_round_trips(16, channels, &common::music(16, channels, FRAMES));
    }
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_round_trips_every_bit_depth() {
    for bits in [16, 20, 24, 32] {
        for channels in [1, 2, 6] {
            assert_round_trips(bits, channels, &common::music(bits, channels, FRAMES));
        }
    }
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_round_trips_escape_frames() {
    for bits in [16, 20, 24, 32] {
        for channels in [1, 2, 6] {
            assert_round_trips(bits, channels, &common::trap(bits, channels, FRAMES));
        }
    }
}

#[test]
fn it_round_trips_short_frame_sizes() {
    for frame_size in 1..=16 {
        for channels in [1, 2] {
            let samples = common::music(16, channels, frame_size as usize * 3 + 1);
            assert_round_trips_in(frame_size, 16, channels, &samples);
        }
    }
}

/// A step that leaves a residual of +32768 right after a run of zeros, which FFmpeg's and
/// Symphonia's decoders misread in a compressed element
#[test]
fn it_round_trips_a_step_after_silence() {
    for (bits, step) in [
        (16, [16384, -16384]),
        (24, [1 << 22, -(1 << 22)]),
        (20, [32768, 0]),
    ] {
        let channels = if step[1] == 0 { 1 } else { 2 };
        let mut samples = vec![0; 4096 * channels];
        samples[channels..channels * 2].copy_from_slice(&step[..channels]);

        assert_round_trips(bits, channels, &samples);
    }
}

/// Steps whose diverging means FFmpeg and Symphonia still read right, which stay compressed
#[test]
fn it_keeps_harmless_steps_after_silence_compressed() {
    let mut stereo = vec![0; 4096 * 2];
    stereo[2..6].copy_from_slice(&[1 << 30, -(1 << 30), i32::MIN, 2147418112]);
    let mut mono = vec![0; 4096];
    mono[1..3].copy_from_slice(&[32768, 131072]);

    for (bits, channels, samples) in [(32, 2, stereo), (20, 1, mono)] {
        let output_format = FormatDescription::alac(44100.0, 4096, channels as u32, bits);
        let encoded = common::encode(&output_format, &samples);
        assert!(encoded.packets[0].data.len() < 4096 * channels * bits as usize / 8);

        assert_round_trips(bits, channels, &samples);
    }
}
