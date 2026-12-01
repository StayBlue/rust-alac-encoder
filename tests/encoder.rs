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
