//! Compares the encoder's output with Apple's reference encoder
//! (https://github.com/macosforge/alac) on the same input.

use std::fs;

use alac_encoder::{AlacEncoder, FormatDescription};
use serde::Deserialize;

#[derive(Deserialize, Eq, PartialEq, Debug)]
struct EncodingResult {
    magic_cookie: Vec<u8>,
    alac_chunks: Vec<Vec<u8>>,
}

fn encode(output_format: &FormatDescription, samples: &[i32]) -> EncodingResult {
    let mut encoder = AlacEncoder::new(output_format);
    let mut output = vec![0u8; output_format.max_packet_size()];

    let mut result = EncodingResult {
        magic_cookie: encoder.magic_cookie(),
        alac_chunks: Vec::new(),
    };

    for chunk in samples.chunks(encoder.frames() * encoder.channels()) {
        let size = encoder.encode(chunk, &mut output);
        result.alac_chunks.push(output[..size].to_vec());
    }

    result
}

fn read_pcm16(name: &str) -> Vec<i32> {
    let pcm = fs::read(format!("fixtures/{}", name)).unwrap();
    pcm.chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as i32)
        .collect()
}

fn read_expected(name: &str) -> EncodingResult {
    bincode::deserialize(&fs::read(format!("fixtures/{}", name)).unwrap()).unwrap()
}

fn test_case(input: &str, expected: &str, frame_size: u32, channels: u32) {
    let samples = read_pcm16(input);
    // Encode whole frames, as the fixtures do.
    let samples = &samples[..samples.len() - samples.len() % channels as usize];
    let output_format = FormatDescription::alac(44100.0, frame_size, channels);

    assert_eq!(encode(&output_format, samples), read_expected(expected));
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
