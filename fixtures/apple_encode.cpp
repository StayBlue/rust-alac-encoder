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

// Encodes raw PCM with Apple's reference ALAC encoder (https://github.com/macosforge/alac)
// and writes the magic cookie and packets in the crate's fixture format (bincode:
// u64 length + cookie bytes, u64 packet count, then u64 length + bytes per packet).
//
// Input: interleaved little-endian i32 samples, each holding a <bits>-bit value.
// Build: g++ -O2 -I<alac>/codec apple_encode.cpp <alac>/codec/libalac.a -o apple_encode
// Usage: apple_encode <in.i32> <out.bin> <bits> <channels> <frame_size> <sample_rate>

#include <cstdio>
#include <cstdlib>
#include <cstdint>
#include <cstring>
#include <vector>
#include "ALACEncoder.h"
#include "ALACAudioTypes.h"

static void put_u64(FILE * f, uint64_t v) { fwrite(&v, 8, 1, f); }

int main(int argc, char ** argv)
{
	if (argc != 7) { fprintf(stderr, "usage: %s in.i32 out.bin bits channels frame_size sample_rate\n", argv[0]); return 1; }
	uint32_t bits = atoi(argv[3]), channels = atoi(argv[4]), frameSize = atoi(argv[5]);
	double rate = atof(argv[6]);

	FILE * in = fopen(argv[1], "rb");
	if (!in) { perror("input"); return 1; }
	std::vector<int32_t> samples;
	int32_t s;
	while (fread(&s, 4, 1, in) == 1) samples.push_back(s);
	fclose(in);

	uint32_t bytes = bits == 16 ? 2 : bits == 32 ? 4 : 3;
	std::vector<uint8_t> pcm(samples.size() * bytes);
	for (size_t i = 0; i < samples.size(); i++)
	{
		uint32_t v = (uint32_t) samples[i];
		if (bits == 20) v <<= 4; // 20-bit samples sit left-aligned in 3 bytes
		for (uint32_t b = 0; b < bytes; b++) pcm[i * bytes + b] = (uint8_t)(v >> (8 * b));
	}

	AudioFormatDescription inputFormat = {};
	inputFormat.mSampleRate = rate;
	inputFormat.mFormatID = kALACFormatLinearPCM;
	inputFormat.mFormatFlags = kALACFormatFlagIsSignedInteger | kALACFormatFlagIsPacked;
	inputFormat.mBytesPerPacket = inputFormat.mBytesPerFrame = channels * bytes;
	inputFormat.mFramesPerPacket = 1;
	inputFormat.mChannelsPerFrame = channels;
	inputFormat.mBitsPerChannel = bits;

	AudioFormatDescription outputFormat = {};
	outputFormat.mSampleRate = rate;
	outputFormat.mFormatID = kALACFormatAppleLossless;
	outputFormat.mFormatFlags = bits == 16 ? 1 : bits == 20 ? 2 : bits == 24 ? 3 : 4;
	outputFormat.mFramesPerPacket = frameSize;
	outputFormat.mChannelsPerFrame = channels;

	ALACEncoder * encoder = new ALACEncoder;
	encoder->SetFrameSize(frameSize);
	encoder->InitializeEncoder(outputFormat);

	uint32_t cookieSize = encoder->GetMagicCookieSize(channels);
	std::vector<uint8_t> cookie(cookieSize);
	encoder->GetMagicCookie(cookie.data(), &cookieSize);

	// The encoder may write a compressed frame up to (10 + 32) / 8 bytes per sample before
	// falling back to an escape frame, so give it that much room.
	std::vector<uint8_t> packet(frameSize * channels * 5 + 64);
	std::vector<std::vector<uint8_t>> packets;
	size_t frameBytes = (size_t) frameSize * inputFormat.mBytesPerPacket;
	for (size_t offset = 0; offset < pcm.size(); offset += frameBytes)
	{
		int32_t n = (int32_t)((pcm.size() - offset < frameBytes) ? pcm.size() - offset : frameBytes);
		if (encoder->Encode(inputFormat, outputFormat, pcm.data() + offset, packet.data(), &n) != 0) { fprintf(stderr, "encode failed\n"); return 1; }
		packets.emplace_back(packet.begin(), packet.begin() + n);
	}

	FILE * out = fopen(argv[2], "wb");
	if (!out) { perror("output"); return 1; }
	put_u64(out, cookieSize);
	fwrite(cookie.data(), 1, cookieSize, out);
	put_u64(out, packets.size());
	for (auto & p : packets) { put_u64(out, p.size()); fwrite(p.data(), 1, p.size(), out); }
	fclose(out);
	delete encoder;
	return 0;
}
