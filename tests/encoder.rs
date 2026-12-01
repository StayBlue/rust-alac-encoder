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

use alac_encoder::{AlacEncoder, FormatDescription};

fn encode(output_format: &FormatDescription, samples: &[i32]) -> usize {
    let mut encoder = AlacEncoder::new(output_format);
    let mut output = vec![0u8; output_format.max_packet_size()];

    encoder.encode(samples, &mut output)
}

#[test]
fn it_takes_samples_at_the_limits_of_the_bit_depth() {
    for bits in [16, 20, 24, 32] {
        let max = (1i64 << (bits - 1)) - 1;
        let samples = [max as i32, (-max - 1) as i32];

        encode(&FormatDescription::alac(44100.0, 4096, 2, bits), &samples);
    }
}

#[test]
#[should_panic(expected = "sample outside the bit depth")]
fn it_rejects_samples_above_the_bit_depth() {
    encode(
        &FormatDescription::alac(44100.0, 4096, 2, 24),
        &[0, 1 << 23],
    );
}

#[test]
#[should_panic(expected = "sample outside the bit depth")]
fn it_rejects_samples_below_the_bit_depth() {
    encode(&FormatDescription::alac(44100.0, 4096, 1, 16), &[-32769]);
}

#[test]
fn it_rejects_empty_input() {
    for channels in 1..=8 {
        let panic = std::panic::catch_unwind(|| {
            encode(&FormatDescription::alac(44100.0, 4096, channels, 16), &[])
        })
        .unwrap_err();

        assert_eq!(panic.downcast_ref::<&str>(), Some(&"input holds no frames"));
    }
}

#[test]
#[should_panic(expected = "input holds a partial frame")]
fn it_rejects_partial_frames() {
    encode(&FormatDescription::alac(44100.0, 4096, 2, 16), &[0, 0, 0]);
}

#[test]
#[should_panic(expected = "input holds more than one packet")]
fn it_rejects_more_than_one_packet() {
    encode(&FormatDescription::alac(44100.0, 16, 1, 16), &[0; 17]);
}

#[test]
#[should_panic]
fn it_rejects_empty_packets() {
    let _ = FormatDescription::alac(44100.0, 0, 2, 16);
}

#[test]
fn it_takes_up_to_16384_frames_per_packet() {
    encode(&FormatDescription::alac(44100.0, 16384, 1, 16), &[0; 16384]);
}

#[test]
#[should_panic]
fn it_rejects_more_than_16384_frames_per_packet() {
    let _ = FormatDescription::alac(44100.0, 16385, 2, 16);
}
