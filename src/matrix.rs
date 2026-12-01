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

//! ALAC mixing/matrixing routines to/from 32-bit predictor buffers.

// There is no plain middle-side option; instead there are various mixing
// modes including middle-side, each lossless, as embodied in the mix()
// and unmix() functions.  These functions exploit a generalized middle-side
// transformation:
//
// u := [(rL + (m-r)R)/m];
// v := L - R;
//
// where [ ] denotes integer floor.  The (lossless) inverse is
//
// L = u + v - [rV/m];
// R = L - v;

pub struct Source<'a> {
    pub data: &'a [i32],
    pub stride: usize,
    pub num_samples: usize,
}

/// Mixes the first two channels of `input` into `u` and `v`
///
/// With `bytes_shifted` set, the shifted off low bytes of each sample are first extracted into
/// the interleaved `shift_uv` buffer. A `mixres` of 0 just de-interleaves the channels.
pub fn mix(
    input: Source,
    u: &mut [i32],
    v: &mut [i32],
    mixbits: i32,
    mixres: i32,
    shift_uv: &mut [u16],
    bytes_shifted: usize,
) {
    debug_assert!(bytes_shifted <= 2);

    let shift = bytes_shifted * 8;
    let mask = (1u32 << shift) - 1;

    let modulo: i32 = 1 << mixbits;
    let m2: i32 = modulo - mixres;

    let frames = input.data.chunks(input.stride).take(input.num_samples);
    let mixed = u.iter_mut().zip(v.iter_mut());

    for (j, (frame, (u, v))) in frames.zip(mixed).enumerate() {
        let mut l = frame[0];
        let mut r = frame[1];

        if bytes_shifted != 0 {
            shift_uv[j * 2] = ((l as u32) & mask) as u16;
            shift_uv[j * 2 + 1] = ((r as u32) & mask) as u16;

            l >>= shift;
            r >>= shift;
        }

        if mixres != 0 {
            /* matrixed stereo */
            *u = (mixres * l + m2 * r) >> mixbits;
            *v = l - r;
        } else {
            /* Conventional separated stereo. */
            *u = l;
            *v = r;
        }
    }
}
