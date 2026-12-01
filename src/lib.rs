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

#![no_std]
#![forbid(unsafe_code)]

#[macro_use]
extern crate alloc;

mod ag;
mod bit_buffer;
mod dp;
mod matrix;

use alloc::vec::Vec;
use core::cmp;

use ag::AgParams;
use bit_buffer::BitBuffer;
use log::debug;
use matrix::Source;

pub const DEFAULT_FRAME_SIZE: usize = 4096;
pub const DEFAULT_FRAMES_PER_PACKET: u32 = 4096;

#[deprecated(note = "Use FormatDescription::max_packet_size instead")]
pub const MAX_ESCAPE_HEADER_BYTES: usize = max_packet_size(0, 8, 0);

const MAX_CHANNELS: usize = 8;
/// The most frames per packet Apple's reference supports
const MAX_FRAMES_PER_PACKET: u32 = 16384;
const MAX_SAMPLE_SIZE: usize = 32;
const MAX_SEARCHES: usize = 16;
const MAX_COEFS: usize = 16;

const DEFAULT_MIX_BITS: u32 = 2;
const MAX_RES: u32 = 4;
const DEFAULT_NUM_UV: u32 = 8;

const MIN_UV: usize = 4;
const MAX_UV: usize = 8;

const MAX_RUN_DEFAULT: u16 = 255;

const ALAC_COMPATIBLE_VERSION: u8 = 0;

#[derive(Clone, Copy, Debug)]
enum ElementType {
    /// Single channel element
    Sce = 0,
    /// Channel pair element
    Cpe = 1,
    /// End of frame marker
    End = 7,
}

/// The elements a frame is made of, by channel count
const CHANNEL_MAPS: [&[ElementType]; MAX_CHANNELS] = {
    use ElementType::{Cpe, Sce};

    [
        &[Sce],
        &[Cpe],
        &[Sce, Cpe],
        &[Sce, Cpe, Sce],
        &[Sce, Cpe, Cpe],
        &[Sce, Cpe, Cpe, Sce],
        &[Sce, Cpe, Cpe, Sce, Sce],
        &[Sce, Cpe, Cpe, Cpe, Sce],
    ]
};

/// Layout tags of the 'chan' atom, by channel count
const CHANNEL_LAYOUT_TAGS: [u32; MAX_CHANNELS] = [
    (100 << 16) | 1, // Mono: C
    (101 << 16) | 2, // Stereo: L R
    (113 << 16) | 3, // MPEG 3.0 B: C L R
    (116 << 16) | 4, // MPEG 4.0 B: C L R Cs
    (120 << 16) | 5, // MPEG 5.0 D: C L R Ls Rs
    (124 << 16) | 6, // MPEG 5.1 D: C L R Ls Rs LFE
    (142 << 16) | 7, // AAC 6.1: C L R Ls Rs Cs LFE
    (127 << 16) | 8, // MPEG 7.1 B: C Lc Rc L R Ls Rs LFE
];

#[must_use]
const fn max_packet_size(
    bit_depth: usize,
    channels_per_frame: usize,
    frames_per_packet: usize,
) -> usize {
    // the escape frame of each element: tag, instance, header, sample count of a partial frame,
    // samples
    let sce = 3 + 4 + 12 + 4 + 32 + (bit_depth * frames_per_packet);
    let cpe = 3 + 4 + 12 + 4 + 32 + (bit_depth * 2 * frames_per_packet);

    let channel_bits = match channels_per_frame {
        1 => sce,
        2 => cpe,
        3 => sce + cpe,
        4 => sce + cpe + sce,
        5 => sce + cpe + cpe,
        6 => sce + cpe + cpe + sce,
        7 => sce + cpe + cpe + sce + sce,
        8 => sce + cpe + cpe + cpe + sce,
        _ => unreachable!(),
    };

    (channel_bits + 3 + 7) / 8
}

/// The format of the packets an [`AlacEncoder`] produces
pub struct FormatDescription {
    sample_rate: f64,
    frames_per_packet: u32,
    channels: u32,
    bit_depth: u32,
}

impl FormatDescription {
    /// ALAC with 1 to 16384 frames per packet, 1 to 8 channels and a bit depth of 16, 20, 24 or
    /// 32
    ///
    /// FFmpeg (as of 9.1) cannot decode 32-bit channel pairs stored uncompressed, as noise-like
    /// input is; Apple's decoder and Symphonia can.
    #[must_use]
    pub const fn alac(
        sample_rate: f64,
        frames_per_packet: u32,
        channels: u32,
        bit_depth: u32,
    ) -> FormatDescription {
        assert!(channels > 0 && channels <= MAX_CHANNELS as u32);
        assert!(frames_per_packet > 0 && frames_per_packet <= MAX_FRAMES_PER_PACKET);
        assert!(matches!(bit_depth, 16 | 20 | 24 | 32));

        FormatDescription {
            sample_rate,
            frames_per_packet,
            channels,
            bit_depth,
        }
    }

    /// The largest packet [`AlacEncoder::encode`] can write, and so the output buffer size it needs
    #[must_use]
    pub const fn max_packet_size(&self) -> usize {
        max_packet_size(
            self.bit_depth as usize,
            self.channels as usize,
            self.frames_per_packet as usize,
        )
    }
}

/// Encodes interleaved PCM samples to ALAC packets
pub struct AlacEncoder {
    // ALAC encoder parameters
    bit_depth: usize,

    // encoding state
    last_mix_res: [i16; 8],

    // encoding buffers
    mix_buffer_u: Vec<i32>,
    mix_buffer_v: Vec<i32>,
    predictor_u: Vec<i32>,
    predictor_v: Vec<i32>,
    shift_buffer_uv: Vec<u16>,
    work_buffer: Vec<u8>,

    // per-channel coefficients buffers
    coefs_u: [[[i16; MAX_COEFS]; MAX_SEARCHES]; MAX_CHANNELS],
    coefs_v: [[[i16; MAX_COEFS]; MAX_SEARCHES]; MAX_CHANNELS],

    // encoding statistics
    total_bytes_generated: usize,
    avg_bit_rate: u32,
    max_frame_bytes: u32,
    frame_size: usize,
    num_channels: usize,
    output_sample_rate: u32,
}

impl AlacEncoder {
    /// An encoder for packets of `output_format`
    pub fn new(output_format: &FormatDescription) -> AlacEncoder {
        let frame_size = output_format.frames_per_packet as usize;
        let num_channels = output_format.channels as usize;
        let max_output_bytes = frame_size * num_channels * ((10 + MAX_SAMPLE_SIZE) / 8) + 1;

        let mut coefs_u = [[[0i16; MAX_COEFS]; MAX_SEARCHES]; MAX_CHANNELS];
        let mut coefs_v = [[[0i16; MAX_COEFS]; MAX_SEARCHES]; MAX_CHANNELS];

        // allocate mix buffers
        // - the predictor reads and writes its warm-up samples even when a frame holds fewer
        let buffer_size = cmp::max(frame_size, MAX_UV + 1);
        let mix_buffer_u = vec![0i32; buffer_size];
        let mix_buffer_v = vec![0i32; buffer_size];

        // allocate dynamic predictor buffers
        let predictor_u = vec![0i32; buffer_size];
        let predictor_v = vec![0i32; buffer_size];

        // allocate combined shift buffer
        let shift_buffer_uv = vec![0u16; frame_size * 2];

        // allocate work buffer for search loop
        let work_buffer = vec![0u8; max_output_bytes];

        // initialize coefs arrays once b/c retaining state across blocks actually improves the encode ratio
        for channel in 0..num_channels {
            for search in 0..MAX_SEARCHES {
                dp::init_coefs(&mut coefs_u[channel][search], dp::DENSHIFT_DEFAULT);
                dp::init_coefs(&mut coefs_v[channel][search], dp::DENSHIFT_DEFAULT);
            }
        }

        AlacEncoder {
            // ALAC encoder parameters
            bit_depth: output_format.bit_depth as usize,

            // encoding state
            last_mix_res: [0; 8],

            // encoding buffers
            mix_buffer_u,
            mix_buffer_v,
            predictor_u,
            predictor_v,
            shift_buffer_uv,
            work_buffer,

            // per-channel coefficients buffers
            coefs_u,
            coefs_v,

            // encoding statistics
            total_bytes_generated: 0,
            avg_bit_rate: 0,
            max_frame_bytes: 0,
            frame_size,
            num_channels,
            output_sample_rate: output_format.sample_rate as u32,
        }
    }

    /// Bits per sample
    pub fn bit_depth(&self) -> usize {
        self.bit_depth
    }

    /// Samples per frame
    pub fn channels(&self) -> usize {
        self.num_channels
    }

    /// Frames per packet
    pub fn frames(&self) -> usize {
        self.frame_size
    }

    /// Frames per second
    pub fn sample_rate(&self) -> usize {
        self.output_sample_rate as usize
    }

    /// The magic cookie a container stores to describe the stream: an `ALACSpecificConfig`,
    /// followed for more than two channels by an `ALACChannelLayoutInfo`
    ///
    /// Its `maxFrameBytes` is the largest packet encoded so far, or 0 (unknown) before the first.
    pub fn magic_cookie(&self) -> Vec<u8> {
        let mut result = Vec::with_capacity(if self.num_channels > 2 { 48 } else { 24 });

        /* ALACSpecificConfig */
        result.extend(u32::to_be_bytes(self.frame_size as u32));
        result.push(ALAC_COMPATIBLE_VERSION);
        result.push(self.bit_depth as u8);
        result.push(ag::PB0 as u8);
        result.push(ag::MB0 as u8);
        result.push(ag::KB0 as u8);
        result.push(self.num_channels as u8);
        result.extend(u16::to_be_bytes(MAX_RUN_DEFAULT));
        result.extend(u32::to_be_bytes(self.max_frame_bytes));
        result.extend(u32::to_be_bytes(self.avg_bit_rate));
        result.extend(u32::to_be_bytes(self.output_sample_rate));

        /* ALACAudioChannelLayout */
        if self.num_channels > 2 {
            result.extend(u32::to_be_bytes(24));
            result.extend(b"chan");
            result.extend(u32::to_be_bytes(0));
            result.extend(u32::to_be_bytes(CHANNEL_LAYOUT_TAGS[self.num_channels - 1]));
            result.extend(u32::to_be_bytes(0));
            result.extend(u32::to_be_bytes(0));
        }

        result
    }

    /// Encodes a packet, returning the number of bytes written to `output`
    ///
    /// `input` holds interleaved samples, each a signed integer within the bit depth (e.g.
    /// -32768..=32767 for 16 bits), and up to [`frames`](Self::frames) frames. Only the last
    /// packet of a stream should hold fewer. `output` must hold at least
    /// [`FormatDescription::max_packet_size`] bytes.
    ///
    /// Channels follow ALAC's order: mono; L R; C L R; C L R Cs; C L R Ls Rs; C L R Ls Rs LFE;
    /// C L R Ls Rs Cs LFE; C Lc Rc L R Ls Rs LFE.
    ///
    /// Packets match those of Apple's reference encoder, except that an element FFmpeg's and
    /// Symphonia's decoders would misread is stored uncompressed.
    ///
    /// # Panics
    ///
    /// Panics if `input` holds a partial frame, more than [`frames`](Self::frames) frames or a
    /// sample outside the bit depth, or if `output` is too short.
    pub fn encode(&mut self, input: &[i32], output: &mut [u8]) -> usize {
        assert!(
            input.len() % self.num_channels == 0,
            "input holds a partial frame"
        );

        let num_frames = input.len() / self.num_channels;
        assert!(
            num_frames <= self.frame_size,
            "input holds more than one packet"
        );

        if self.bit_depth < 32 {
            let max = (1 << (self.bit_depth - 1)) - 1;
            let (lo, hi) = input.iter().fold((0, 0), |(lo, hi), &sample| {
                (cmp::min(lo, sample), cmp::max(hi, sample))
            });
            assert!(lo >= !max && hi <= max, "sample outside the bit depth");
        }

        let minimum_buffer_size =
            max_packet_size(self.bit_depth, self.num_channels, self.frame_size);
        assert!(
            output.len() >= minimum_buffer_size,
            "output buffer too short"
        );

        // create a bit buffer structure pointing to our output buffer
        let mut bitstream = BitBuffer::new(output);

        let mut channel_index = 0;
        let mut mono_element_tag = 0;
        let mut stereo_element_tag = 0;

        for &element in CHANNEL_MAPS[self.num_channels - 1] {
            bitstream.write_lte25(element as u32, 3);

            match element {
                ElementType::Sce => {
                    bitstream.write_lte25(mono_element_tag, 4);
                    self.encode_mono(
                        &mut bitstream,
                        &input[channel_index..],
                        channel_index,
                        num_frames,
                    );
                    channel_index += 1;
                    mono_element_tag += 1;
                }
                ElementType::Cpe => {
                    bitstream.write_lte25(stereo_element_tag, 4);
                    self.encode_stereo(
                        &mut bitstream,
                        &input[channel_index..],
                        channel_index,
                        num_frames,
                    );
                    channel_index += 2;
                    stereo_element_tag += 1;
                }
                ElementType::End => unreachable!(),
            }
        }

        // add 3-bit frame end tag: ID_END
        bitstream.write_lte25(ElementType::End as u32, 3);

        // byte-align the output data
        bitstream.byte_align();

        // every element is at most as large as its escape frame, so the packet always fits
        let output_size = bitstream.position() / 8;
        assert!(output_size <= minimum_buffer_size);

        self.total_bytes_generated += output_size;
        self.max_frame_bytes = cmp::max(self.max_frame_bytes, output_size as u32);

        output_size
    }

    fn encode_mono(
        &mut self,
        bitstream: &mut BitBuffer,
        input: &[i32],
        channel_index: usize,
        num_samples: usize,
    ) {
        let stride = self.num_channels;
        let start_position = bitstream.position();

        // reload coefs array from previous frame
        let coefs_u = &mut self.coefs_u[channel_index];

        // pick bit depth for actual encoding
        // - we lop off the lower byte(s) for 24-/32-bit encodings
        let bytes_shifted: usize = match self.bit_depth {
            32 => 2,
            24 => 1,
            _ => 0,
        };

        let shift = bytes_shifted * 8;
        let mask: u32 = (1u32 << shift) - 1;
        let chan_bits = self.bit_depth - shift;

        // flag whether or not this is a partial frame
        let partial_frame: u8 = if num_samples == self.frame_size { 0 } else { 1 };

        // copy the input to 32-bit for the predictor and extract the shifted off byte(s)
        let samples = input.iter().step_by(stride).take(num_samples);
        let buffers = self
            .mix_buffer_u
            .iter_mut()
            .zip(self.shift_buffer_uv.iter_mut());
        for ((mixed, shifted_off), &sample) in buffers.zip(samples) {
            *shifted_off = ((sample as u32) & mask) as u16;
            *mixed = sample >> shift;
        }

        // brute-force encode optimization loop (implied "encode depth" of 0 if comparing to cmd line tool)
        // - run over variations of the encoding params to find the best choice
        let min_u = 4;
        let max_u = 8;
        let pb_factor = 4;

        let mut min_bits = 1 << 31;
        let mut best_u = min_u;

        for num_u in (min_u..=max_u).step_by(4) {
            let dilate = 32usize;
            for _ in 0..7 {
                dp::pc_block(
                    &self.mix_buffer_u,
                    &mut self.predictor_u,
                    num_samples / dilate,
                    &mut coefs_u[num_u - 1],
                    num_u,
                    chan_bits,
                    dp::DENSHIFT_DEFAULT,
                );
            }

            let dilate = 8usize;
            dp::pc_block(
                &self.mix_buffer_u,
                &mut self.predictor_u,
                num_samples / dilate,
                &mut coefs_u[num_u - 1],
                num_u,
                chan_bits,
                dp::DENSHIFT_DEFAULT,
            );

            let mut work_bits = BitBuffer::new(&mut self.work_buffer);
            let ag_params = AgParams::new(
                ag::MB0,
                (pb_factor * (ag::PB0)) / 4,
                ag::KB0,
                (num_samples / dilate) as u32,
                (num_samples / dilate) as u32,
            );
            let _ = ag::dyn_comp(
                &ag_params,
                &self.predictor_u,
                &mut work_bits,
                num_samples / dilate,
                chan_bits,
            );

            let num_bits = (dilate * work_bits.position()) + (16 * num_u);
            if num_bits < min_bits {
                best_u = num_u;
                min_bits = num_bits;
            }
        }

        // test for escape hatch if best calculated compressed size turns out to be more than the input size
        // - first, add bits for the header bytes mixRes/maxRes/shiftU/filterU
        min_bits +=
            (4 /* mixRes/maxRes/etc. */ * 8) + (if partial_frame == (true as u8) { 32 } else { 0 });
        if bytes_shifted != 0 {
            min_bits += num_samples * bytes_shifted * 8;
        }

        let escape_bits = (num_samples * self.bit_depth)
            + (if partial_frame == (true as u8) { 32 } else { 0 })
            + (2 * 8); /* 2 common header bytes */

        let mut do_escape = min_bits >= escape_bits;

        if !do_escape {
            // write bitstream header
            bitstream.write_lte25(0, 12);
            bitstream.write_lte25(
                ((partial_frame as u32) << 3) | ((bytes_shifted as u32) << 1),
                4,
            );
            if partial_frame > 0 {
                bitstream.write(num_samples as u32, 32);
            }
            bitstream.write_lte25(0, 16); // mixBits = mixRes = 0

            // write the params and predictor coefs
            let mode_u = 0;
            bitstream.write_lte25((mode_u << 4) | dp::DENSHIFT_DEFAULT, 8);
            bitstream.write_lte25((pb_factor << 5) | (best_u as u32), 8);
            for &coef in &coefs_u[best_u - 1][..best_u] {
                bitstream.write_lte25(coef as u32, 16);
            }

            // if shift active, write the interleaved shift buffers
            if bytes_shifted != 0 {
                for index in 0..num_samples {
                    bitstream.write(self.shift_buffer_uv[index] as u32, shift);
                }
            }

            // run the dynamic predictor with the best result
            dp::pc_block(
                &self.mix_buffer_u,
                &mut self.predictor_u,
                num_samples,
                &mut coefs_u[best_u - 1],
                best_u,
                chan_bits,
                dp::DENSHIFT_DEFAULT,
            );

            // do lossless compression
            let ag_params = AgParams::new_standard(num_samples as u32, num_samples as u32);
            let ambiguous = ag::dyn_comp(
                &ag_params,
                &self.predictor_u,
                bitstream,
                num_samples,
                chan_bits,
            );

            // if we happened to create a compressed packet that was actually bigger than an escape packet would be,
            // chuck it and do an escape packet
            // - this includes a packet that ran past the end of the output buffer, which holds an escape packet
            // - unlike Apple's encoder, also chuck one that decoders may disagree on
            let min_bits = bitstream.position() - start_position;
            if min_bits >= escape_bits || ambiguous {
                bitstream.set_position(start_position);
                do_escape = true;
                debug!(
                    "compressed frame too big or ambiguous: {} vs. {}",
                    min_bits, escape_bits
                );
            }
        }

        if do_escape {
            // write bitstream header and coefs
            bitstream.write_lte25(0, 12);
            bitstream.write_lte25(((partial_frame as u32) << 3) | 1, 4); // LSB = 1 means "frame not compressed"
            if partial_frame > 0 {
                bitstream.write(num_samples as u32, 32);
            }

            // just copy the input data to the output buffer
            for &sample in input.iter().step_by(stride).take(num_samples) {
                bitstream.write(sample as u32, self.bit_depth);
            }
        }
    }

    fn encode_stereo_escape(
        &mut self,
        bitstream: &mut BitBuffer,
        input: &[i32],
        num_samples: usize,
    ) {
        // flag whether or not this is a partial frame
        let partial_frame: u8 = if num_samples == self.frame_size { 0 } else { 1 };

        // write bitstream header
        bitstream.write_lte25(0, 12);
        bitstream.write_lte25(((partial_frame as u32) << 3) | 1, 4); // LSB = 1 means "frame not compressed"
        if partial_frame > 0 {
            bitstream.write(num_samples as u32, 32);
        }

        // just copy the input data to the output buffer
        for frame in input.chunks(self.num_channels).take(num_samples) {
            bitstream.write(frame[0] as u32, self.bit_depth);
            bitstream.write(frame[1] as u32, self.bit_depth);
        }
    }

    fn encode_stereo(
        &mut self,
        bitstream: &mut BitBuffer,
        input: &[i32],
        channel_index: usize,
        num_samples: usize,
    ) {
        let stride = self.num_channels;
        let start_position = bitstream.position();

        // reload coefs pointers for this channel pair
        // - note that, while you might think they should be re-initialized per block, retaining state across blocks
        //   actually results in better overall compression
        // - strangely, re-using the same coefs for the different passes of the "mixRes" search loop instead of using
        //   different coefs for the different passes of "mixRes" results in even better compression
        let coefs_u = &mut self.coefs_u[channel_index];
        let coefs_v = &mut self.coefs_v[channel_index];

        // matrix encoding adds an extra bit but 32-bit inputs cannot be matrixed b/c 33 is too many
        // so enable 16-bit "shift off" and encode in 17-bit mode
        // - in addition, 24-bit mode really improves with one byte shifted off
        let bytes_shifted: usize = match self.bit_depth {
            32 => 2,
            24 => 1,
            _ => 0,
        };

        let chan_bits = self.bit_depth - (bytes_shifted * 8) + 1;

        // flag whether or not this is a partial frame
        let partial_frame: u8 = if num_samples == self.frame_size { 0 } else { 1 };

        // brute-force encode optimization loop
        // - run over variations of the encoding params to find the best choice
        let mix_bits: i32 = DEFAULT_MIX_BITS as i32;
        let max_res: i32 = MAX_RES as i32;
        let num_u: u32 = DEFAULT_NUM_UV;
        let num_v: u32 = DEFAULT_NUM_UV;
        let mode: u32 = 0;
        let pb_factor: u32 = 4;

        let mut min_bits = 1 << 31;
        let mut best_res: i32 = self.last_mix_res[channel_index] as i32;

        for mix_res in 0..=max_res {
            let dilate = 8usize;
            let source = Source {
                data: input,
                stride,
                num_samples: num_samples / dilate,
            };

            // mix the stereo inputs
            matrix::mix(
                source,
                &mut self.mix_buffer_u,
                &mut self.mix_buffer_v,
                mix_bits,
                mix_res,
                &mut self.shift_buffer_uv,
                bytes_shifted,
            );

            // run the dynamic predictors
            dp::pc_block(
                &self.mix_buffer_u,
                &mut self.predictor_u,
                num_samples / dilate,
                &mut coefs_u[(num_u as usize) - 1],
                num_u as usize,
                chan_bits,
                dp::DENSHIFT_DEFAULT,
            );
            dp::pc_block(
                &self.mix_buffer_v,
                &mut self.predictor_v,
                num_samples / dilate,
                &mut coefs_v[(num_v as usize) - 1],
                num_v as usize,
                chan_bits,
                dp::DENSHIFT_DEFAULT,
            );

            // run the lossless compressor on each channel
            let mut work_bits = BitBuffer::new(&mut self.work_buffer);
            let ag_params = AgParams::new(
                ag::MB0,
                (pb_factor * (ag::PB0)) / 4,
                ag::KB0,
                (num_samples / dilate) as u32,
                (num_samples / dilate) as u32,
            );
            let _ = ag::dyn_comp(
                &ag_params,
                &self.predictor_u,
                &mut work_bits,
                num_samples / dilate,
                chan_bits,
            );
            let _ = ag::dyn_comp(
                &ag_params,
                &self.predictor_v,
                &mut work_bits,
                num_samples / dilate,
                chan_bits,
            );

            // look for best match
            if work_bits.position() < min_bits {
                min_bits = work_bits.position();
                best_res = mix_res;
            }
        }

        self.last_mix_res[channel_index] = best_res as i16;

        // mix the stereo inputs with the current best mixRes
        let mix_res: i32 = self.last_mix_res[channel_index] as i32;
        let source = Source {
            data: input,
            stride,
            num_samples,
        };
        matrix::mix(
            source,
            &mut self.mix_buffer_u,
            &mut self.mix_buffer_v,
            mix_bits,
            mix_res,
            &mut self.shift_buffer_uv,
            bytes_shifted,
        );

        // now it's time for the predictor coefficient search loop
        let mut num_u: usize = MIN_UV;
        let mut num_v: usize = MIN_UV;
        let mut min_bits1: usize = 1 << 31;
        let mut min_bits2: usize = 1 << 31;

        for num_uv in (MIN_UV..=MAX_UV).step_by(4) {
            let dilate = 32usize;

            for _ in 0..8 {
                dp::pc_block(
                    &self.mix_buffer_u,
                    &mut self.predictor_u,
                    num_samples / dilate,
                    &mut coefs_u[num_uv - 1],
                    num_uv,
                    chan_bits,
                    dp::DENSHIFT_DEFAULT,
                );
                dp::pc_block(
                    &self.mix_buffer_v,
                    &mut self.predictor_v,
                    num_samples / dilate,
                    &mut coefs_v[num_uv - 1],
                    num_uv,
                    chan_bits,
                    dp::DENSHIFT_DEFAULT,
                );
            }

            let dilate = 8usize;
            let ag_params = AgParams::new(
                ag::MB0,
                (pb_factor * ag::PB0) / 4,
                ag::KB0,
                (num_samples / dilate) as u32,
                (num_samples / dilate) as u32,
            );

            let mut work_bits = BitBuffer::new(&mut self.work_buffer);
            let _ = ag::dyn_comp(
                &ag_params,
                &self.predictor_u,
                &mut work_bits,
                num_samples / dilate,
                chan_bits,
            );
            let bits1 = work_bits.position();

            if (bits1 * dilate + 16 * num_uv) < min_bits1 {
                min_bits1 = bits1 * dilate + 16 * num_uv;
                num_u = num_uv;
            }

            let mut work_bits = BitBuffer::new(&mut self.work_buffer);
            let _ = ag::dyn_comp(
                &ag_params,
                &self.predictor_v,
                &mut work_bits,
                num_samples / dilate,
                chan_bits,
            );
            let bits2 = work_bits.position();

            if (bits2 * dilate + 16 * num_uv) < min_bits2 {
                min_bits2 = bits2 * dilate + 16 * num_uv;
                num_v = num_uv;
            }
        }

        // test for escape hatch if best calculated compressed size turns out to be more than the input size
        let mut min_bits = min_bits1
            + min_bits2
            + (8 /* mixRes/maxRes/etc. */ * 8)
            + (if partial_frame == (true as u8) { 32 } else { 0 });
        if bytes_shifted != 0 {
            min_bits += num_samples * bytes_shifted * 8 * 2;
        }

        let escape_bits = (num_samples * self.bit_depth * 2)
            + (if partial_frame == (true as u8) { 32 } else { 0 })
            + (2 * 8); /* 2 common header bytes */

        let mut do_escape = min_bits >= escape_bits;

        if !do_escape {
            // write bitstream header and coefs
            bitstream.write_lte25(0, 12);
            bitstream.write_lte25(
                ((partial_frame as u32) << 3) | ((bytes_shifted as u32) << 1),
                4,
            );
            if partial_frame > 0 {
                bitstream.write(num_samples as u32, 32);
            }
            bitstream.write_lte25(mix_bits as u32, 8);
            bitstream.write_lte25(mix_res as u32, 8);

            debug_assert!((mode < 16) && (dp::DENSHIFT_DEFAULT < 16));
            debug_assert!((pb_factor < 8) && (num_u < 32));
            debug_assert!((pb_factor < 8) && (num_v < 32));

            bitstream.write_lte25((mode << 4) | dp::DENSHIFT_DEFAULT, 8);
            bitstream.write_lte25((pb_factor << 5) | (num_u as u32), 8);
            for &coef in &coefs_u[num_u - 1][..num_u] {
                bitstream.write_lte25(coef as u32, 16);
            }

            bitstream.write_lte25((mode << 4) | dp::DENSHIFT_DEFAULT, 8);
            bitstream.write_lte25((pb_factor << 5) | (num_v as u32), 8);
            for &coef in &coefs_v[num_v - 1][..num_v] {
                bitstream.write_lte25(coef as u32, 16);
            }

            // if shift active, write the interleaved shift buffers
            if bytes_shifted != 0 {
                let bit_shift = bytes_shifted * 8;
                debug_assert!(bit_shift <= 16);

                for index in (0..(num_samples * 2)).step_by(2) {
                    let shifted_val: u32 = ((self.shift_buffer_uv[index] as u32) << bit_shift)
                        | (self.shift_buffer_uv[index + 1] as u32);
                    bitstream.write(shifted_val, bit_shift * 2);
                }
            }

            // run the dynamic predictor and lossless compression for the "left" channel
            // - note: to avoid allocating more buffers, we're mixing and matching between the available buffers instead
            //   of only using "U" buffers for the U-channel and "V" buffers for the V-channel
            if mode == 0 {
                dp::pc_block(
                    &self.mix_buffer_u,
                    &mut self.predictor_u,
                    num_samples,
                    &mut coefs_u[num_u - 1],
                    num_u,
                    chan_bits,
                    dp::DENSHIFT_DEFAULT,
                );
            } else {
                dp::pc_block(
                    &self.mix_buffer_u,
                    &mut self.predictor_v,
                    num_samples,
                    &mut coefs_u[num_u - 1],
                    num_u,
                    chan_bits,
                    dp::DENSHIFT_DEFAULT,
                );
                dp::pc_block(
                    &self.predictor_v,
                    &mut self.predictor_u,
                    num_samples,
                    &mut [],
                    31,
                    chan_bits,
                    0,
                );
            }

            let ag_params = AgParams::new(
                ag::MB0,
                (pb_factor * ag::PB0) / 4,
                ag::KB0,
                num_samples as u32,
                num_samples as u32,
            );
            let ambiguous_u = ag::dyn_comp(
                &ag_params,
                &self.predictor_u,
                bitstream,
                num_samples,
                chan_bits,
            );

            // run the dynamic predictor and lossless compression for the "right" channel
            if mode == 0 {
                dp::pc_block(
                    &self.mix_buffer_v,
                    &mut self.predictor_v,
                    num_samples,
                    &mut coefs_v[num_v - 1],
                    num_v,
                    chan_bits,
                    dp::DENSHIFT_DEFAULT,
                );
            } else {
                dp::pc_block(
                    &self.mix_buffer_v,
                    &mut self.predictor_u,
                    num_samples,
                    &mut coefs_v[num_v - 1],
                    num_v,
                    chan_bits,
                    dp::DENSHIFT_DEFAULT,
                );
                dp::pc_block(
                    &self.predictor_u,
                    &mut self.predictor_v,
                    num_samples,
                    &mut [],
                    31,
                    chan_bits,
                    0,
                );
            }

            let ag_params = AgParams::new(
                ag::MB0,
                (pb_factor * ag::PB0) / 4,
                ag::KB0,
                num_samples as u32,
                num_samples as u32,
            );
            let ambiguous_v = ag::dyn_comp(
                &ag_params,
                &self.predictor_v,
                bitstream,
                num_samples,
                chan_bits,
            );

            // if we happened to create a compressed packet that was actually bigger than an escape packet would be,
            // chuck it and do an escape packet
            // - this includes a packet that ran past the end of the output buffer, which holds an escape packet
            // - unlike Apple's encoder, also chuck one that decoders may disagree on
            let min_bits = bitstream.position() - start_position;
            if min_bits >= escape_bits || ambiguous_u || ambiguous_v {
                bitstream.set_position(start_position);
                do_escape = true;
                debug!(
                    "compressed frame too big or ambiguous: {} vs. {}",
                    min_bits, escape_bits
                );
            }
        }

        if do_escape {
            self.encode_stereo_escape(bitstream, input, num_samples);
        }
    }
}
