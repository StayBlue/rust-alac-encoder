# ALAC Encoder for Rust

Rust port of [Apple's open source ALAC library](https://macosforge.github.io/alac/).

## Installation

This crate works with Cargo and is on [crates.io](https://crates.io/crates/alac-encoder).

## Usage

```rust
use alac_encoder::{AlacEncoder, FormatDescription};

// Specify the output format as 44100 Hz ALAC with a frame size of 4096, 2 channels & 16-bit samples
let output_format = FormatDescription::alac(44100.0, 4096, 2, 16);

// Initialize the encoder
let mut encoder = AlacEncoder::new(&output_format);

// Allocate a buffer for the encoder to write chunks to.
let mut output = vec![0u8; output_format.max_packet_size()];

// Get a hold of the source data as interleaved samples within the bit depth (-32768..=32767 for
// 16 bits, -8388608..=8388607 for 24 bits and so on), e.g. from a file of signed 16-bit PCM
let pcm: Vec<i32> = fs::read("foobar.pcm")
    .unwrap()
    .chunks_exact(2)
    .map(|b| i16::from_le_bytes([b[0], b[1]]) as i32)
    .collect();

// Iterate over chunks of one packet (4096 frames of 2 samples) from the input
for chunk in pcm.chunks(4096 * 2) {
  // Feed the current chunk to the encoder
  let size = encoder.encode(chunk, &mut output);

  // Here you can do whatever you want with the result:
  Vec::from(&output[0..size]);
}
```

## License

Licensed under either of

* Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or [http://www.apache.org/licenses/LICENSE-2.0](http://www.apache.org/licenses/LICENSE-2.0))
* MIT license ([LICENSE-MIT](LICENSE-MIT) or [http://opensource.org/licenses/MIT](http://opensource.org/licenses/MIT))

at your option.

## Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
