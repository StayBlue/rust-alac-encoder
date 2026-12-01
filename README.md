# alac-encoder

A hard fork of [Linus Unnebäck's `alac-encoder`](https://github.com/LinusU/rust-alac-encoder), a Rust port of [Apple's open-source ALAC encoder](https://github.com/macosforge/alac). Upstream hadn't been updated in several years and had several correctness issues, which this fork fixes (see the git log for details).

This fork was created primarily for integration into [Lyra](https://github.com/lyra-org/lyra). Contributions are welcome, though don't expect frequent updates.

## Usage

This crate is not published on crates.io; add it as a git dependency:

```toml
[dependencies]
alac-encoder = { git = "https://github.com/StayBlue/rust-alac-encoder" }
```

```rust
use alac_encoder::{AlacEncoder, FormatDescription};

let output_format = FormatDescription::alac(44100.0, 4096, 2, 16);
let mut encoder = AlacEncoder::new(&output_format);
let mut output = vec![0u8; output_format.max_packet_size()];

// Interleaved samples within the bit depth (-32768..=32767 for 16-bit)
let pcm: Vec<i32> = std::fs::read("foobar.pcm")
    .unwrap()
    .chunks_exact(2)
    .map(|b| i16::from_le_bytes([b[0], b[1]]) as i32)
    .collect();

for chunk in pcm.chunks(4096 * 2) {
    let size = encoder.encode(chunk, &mut output);
    let _packet = &output[..size];
}
```

## License

Licensed under the [Apache License, Version 2.0](LICENSE).

Upstream was dual-licensed under MIT and Apache-2.0. Because this crate is a port of Apple's Apache-2.0 code, the crate as a whole could never really be offered under MIT; only the original porter's own additions could have been. I switched to Apache-2.0 alone to match its source, and each source file credits Apple and Linus Unnebäck in its header.
