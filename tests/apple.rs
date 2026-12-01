/*
 * This file incorporates material from rust-alac-encoder, licensed under the
 * Apache License, Version 2.0 or the MIT License:
 *
 * Copyright (c) 2019 Linus Unnebäck
 *
 * Modifications Copyright 2026 StayBlue, licensed under the Apache License,
 * Version 2.0. See the LICENSE file in the project root for details.
 */

//! Compares the encoder's output with that of Apple's reference encoder
//! (https://github.com/macosforge/alac) on the same input.
//!
//! `fixtures/apple_encode.cpp` produced the fixtures. For the synthesized inputs, write them out
//! with `ALAC_FIXTURE_INPUTS=<dir> cargo test --test apple -- --ignored` and encode each with
//! `apple_encode <dir>/<name>.i32 fixtures/<name>.bin <bits> <channels> 4096 44100`.

mod common;

use std::{env, fs};

use alac_encoder::FormatDescription;
use serde::Deserialize;

#[derive(Deserialize)]
struct EncodingResult {
    magic_cookie: Vec<u8>,
    alac_chunks: Vec<Vec<u8>>,
}

type Signal = fn(u32, usize, usize) -> Vec<i32>;

/// Synthesized inputs: name, bit depth, channels, frames and signal
const SYNTHESIZED: &[(&str, u32, usize, usize, Signal)] = &[
    ("trap16_2", 16, 2, 4096 + 1000, common::trap),
    ("noise16_1", 16, 1, 4096 + 4095, common::noise),
    ("trap24_2", 24, 2, 4096 + 1000, common::trap),
    ("noise24_1", 24, 1, 4096 + 4095, common::noise),
    ("music20_2", 20, 2, 4096 + 1000, common::music),
    ("music24_2", 24, 2, 4096 + 1000, common::music),
    ("music32_2", 32, 2, 4096 + 1000, common::music),
    ("trap16_1", 16, 1, 4096 + 1000, common::trap),
    ("music16_1", 16, 1, 4096 * 3 + 1000, common::music),
    ("music24_1", 24, 1, 4096 * 3 + 1000, common::music),
    ("music16_6", 16, 6, 4096 + 1000, common::music),
];

fn read_expected(name: &str) -> EncodingResult {
    bincode::deserialize(&fs::read(format!("fixtures/{}", name)).unwrap()).unwrap()
}

fn assert_encodes(output_format: &FormatDescription, samples: &[i32], expected: &str) {
    let common::Encoded {
        initial_cookie: magic_cookie,
        packets,
        ..
    } = common::encode(output_format, samples);
    let mut expected = read_expected(expected);

    // Apple's encoder writes the channel layout tag in host byte order rather than big-endian.
    if let Some(tag) = expected.magic_cookie.get_mut(36..40) {
        tag.reverse();
    }

    assert_eq!(magic_cookie, expected.magic_cookie, "magic cookie");
    assert_eq!(packets.len(), expected.alac_chunks.len(), "packet count");

    for (index, (packet, expected)) in packets.iter().zip(&expected.alac_chunks).enumerate() {
        assert!(
            packet.data == *expected,
            "packet {} differs: {} bytes, expected {}",
            index,
            packet.data.len(),
            expected.len()
        );
    }
}

fn test_case(input: &str, expected: &str, frame_size: u32, channels: u32) {
    let pcm = fs::read(format!("fixtures/{}", input)).unwrap();
    let samples: Vec<i32> = pcm
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as i32)
        .collect();
    // Encode whole frames, as the fixtures do.
    let samples = &samples[..samples.len() - samples.len() % channels as usize];
    let output_format = FormatDescription::alac(44100.0, frame_size, channels, 16);

    assert_encodes(&output_format, samples, expected);
}

fn test_synthesized(name: &str) {
    let &(_, bits, channels, frames, signal) =
        SYNTHESIZED.iter().find(|case| case.0 == name).unwrap();
    let output_format = FormatDescription::alac(44100.0, 4096, channels as u32, bits);

    assert_encodes(
        &output_format,
        &signal(bits, channels, frames),
        &format!("{}.bin", name),
    );
}

#[test]
#[ignore]
fn write_synthesized_inputs() {
    let dir = env::var("ALAC_FIXTURE_INPUTS").expect("ALAC_FIXTURE_INPUTS names the directory");

    for &(name, bits, channels, frames, signal) in SYNTHESIZED {
        let bytes: Vec<u8> = signal(bits, channels, frames)
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        fs::write(format!("{}/{}.i32", dir, name), bytes).unwrap();
        println!("{} {} {}", name, bits, channels);
    }
}

#[test]
fn it_falls_back_to_escape_frames_that_fit_16_2() {
    test_synthesized("trap16_2");
}

#[test]
fn it_falls_back_to_escape_frames_that_fit_16_1() {
    test_synthesized("trap16_1");
}

#[test]
fn it_falls_back_to_escape_frames_that_fit_24_2() {
    test_synthesized("trap24_2");
}

#[test]
fn it_fits_a_short_escape_frame_16_1() {
    test_synthesized("noise16_1");
}

#[test]
fn it_fits_a_short_escape_frame_24_1() {
    test_synthesized("noise24_1");
}

#[test]
fn it_encodes_music16_1() {
    test_synthesized("music16_1");
}

#[test]
fn it_encodes_music24_1() {
    test_synthesized("music24_1");
}

#[test]
fn it_encodes_music16_6() {
    test_synthesized("music16_6");
}

#[test]
fn it_encodes_music20_2() {
    test_synthesized("music20_2");
}

#[test]
fn it_encodes_music24_2() {
    test_synthesized("music24_2");
}

#[test]
fn it_encodes_music32_2() {
    test_synthesized("music32_2");
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_sample_352_2() {
    test_case("sample.pcm", "sample_352_2.bin", 352, 2);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_sample_4096_2() {
    test_case("sample.pcm", "sample_4096_2.bin", 4096, 2);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_352_2() {
    test_case("random.pcm", "random_352_2.bin", 352, 2);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_352_3() {
    test_case("random.pcm", "random_352_3.bin", 352, 3);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_352_4() {
    test_case("random.pcm", "random_352_4.bin", 352, 4);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_352_5() {
    test_case("random.pcm", "random_352_5.bin", 352, 5);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_352_6() {
    test_case("random.pcm", "random_352_6.bin", 352, 6);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_352_7() {
    test_case("random.pcm", "random_352_7.bin", 352, 7);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_352_8() {
    test_case("random.pcm", "random_352_8.bin", 352, 8);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_4096_2() {
    test_case("random.pcm", "random_4096_2.bin", 4096, 2);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_4096_3() {
    test_case("random.pcm", "random_4096_3.bin", 4096, 3);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_4096_4() {
    test_case("random.pcm", "random_4096_4.bin", 4096, 4);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_4096_5() {
    test_case("random.pcm", "random_4096_5.bin", 4096, 5);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_4096_6() {
    test_case("random.pcm", "random_4096_6.bin", 4096, 6);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_4096_7() {
    test_case("random.pcm", "random_4096_7.bin", 4096, 7);
}

#[test]
#[cfg_attr(miri, ignore)]
fn it_encodes_random_4096_8() {
    test_case("random.pcm", "random_4096_8.bin", 4096, 8);
}
