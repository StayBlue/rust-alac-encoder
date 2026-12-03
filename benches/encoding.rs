/*
 * This file incorporates material from rust-alac-encoder, licensed under the
 * Apache License, Version 2.0 or the MIT License:
 *
 * Copyright (c) 2019 Linus Unnebäck
 *
 * Modifications Copyright 2026 StayBlue, licensed under the Apache License,
 * Version 2.0. See the LICENSE file in the project root for details.
 */

#[path = "../tests/common/mod.rs"]
mod common;

use alac_encoder::{AlacEncoder, FormatDescription};
use criterion::{black_box, criterion_group, criterion_main, Criterion};

fn test_case(input: &[i32], output: &mut [u8], output_format: &FormatDescription) {
    let mut encoder = AlacEncoder::new(output_format);

    for chunk in input.chunks(encoder.frames() * encoder.channels()) {
        let size = encoder.encode(chunk, output);

        black_box(&output[0..size]);
    }
}

fn criterion_benchmark(c: &mut Criterion) {
    c.bench_function("10 seconds of 16-bit stereo music", |b| {
        const FORMAT: FormatDescription = FormatDescription::alac(44100.0, 352, 2, 16);
        const BUFFER_SIZE: usize = FORMAT.max_packet_size();

        let input = common::music(16, 2, 44100 * 10);
        let mut output = vec![0u8; BUFFER_SIZE];

        b.iter(|| test_case(&input, &mut output, &FORMAT));
    });
}

criterion_group!(benches, criterion_benchmark);
criterion_main!(benches);
