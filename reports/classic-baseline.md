# RepaCore Classic: the reference results

Measured on 28 December 2026, before the Experimental engine existed. **These figures no longer change.** The raw data is in `reports/classic-baseline.jsonl`. Classic stays available with `repacore compress --engine classic`.

The rule used: the size of the archive includes everything needed for the reconstruction. Classic uses no external base. The real videos are private and are numbered by size, as in the other reports.

## In short

- Every file was rebuilt identically, including the MP4 files of 1.98 GB and 6.02 GB.
- The method of the patent wins only when whole blocks of 256 elements repeat exactly or use few distinct values.
- On ordinary MP4 files the archive is 0.05–0.08 % **larger** than the original. The exception is the 6 GB recording, where the gain is 0.27 %.
- 1 GB of zeros becomes 390 bytes. Of the files of 10 MB or more, only the constant ones (zero or one) get under 1 KB. The explanation is simple: their content has a short description.

## Results

| File | Kind | Original (B) | Archive (B) | Ratio | Saving | Comp. (s) | MB/s | Decomp. (s) | MB/s | RAM (MB) | Runs | Integrity |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| text-0.bin | synthetic | 0 | 99 | – | – | 0.02 | – | 0.00 | – | 4 | 3 | VERIFIED |
| text-1.bin | synthetic | 1 | 190 | 0.005 | -18900.000 % | 0.01 | – | 0.00 | – | 5 | 3 | VERIFIED |
| text-1K.bin | synthetic | 1,024 | 833 | 1.229 | 18.652 % | 0.01 | – | 0.00 | – | 5 | 3 | VERIFIED |
| text-1M.bin | synthetic | 1,048,576 | 656,584 | 1.597 | 37.383 % | 0.03 | 42 | 0.01 | 111 | 7 | 3 | VERIFIED |
| zeros.bin | synthetic | 10,485,760 | 184 | 56987.826 | 99.998 % | 0.09 | 111 | 0.02 | 449 | 15 | 3 | VERIFIED |
| lcg64.bin | synthetic | 10,485,760 | 10,496,239 | 0.999 | -0.100 % | 0.25 | 43 | 0.07 | 152 | 28 | 3 | VERIFIED |
| ones.bin | synthetic | 10,485,760 | 184 | 56987.826 | 99.998 % | 0.09 | 111 | 0.02 | 516 | 15 | 3 | VERIFIED |
| periodic.bin | synthetic | 10,485,760 | 8,694 | 1206.092 | 99.917 % | 0.09 | 115 | 0.07 | 159 | 15 | 3 | VERIFIED |
| xorshift64.bin | synthetic | 10,485,760 | 10,496,239 | 0.999 | -0.100 % | 0.20 | 52 | 0.06 | 167 | 28 | 3 | VERIFIED |
| bit-periodic.bin | synthetic | 10,485,760 | 2,683 | 3908.222 | 99.974 % | 0.08 | 127 | 0.07 | 160 | 15 | 3 | VERIFIED |
| splitmix64.bin | synthetic | 10,485,760 | 10,496,239 | 0.999 | -0.100 % | 0.21 | 50 | 0.07 | 153 | 28 | 3 | VERIFIED |
| counter32.bin | synthetic | 10,485,760 | 10,496,239 | 0.999 | -0.100 % | 0.14 | 74 | 0.07 | 147 | 27 | 3 | VERIFIED |
| random.bin | synthetic | 10,485,760 | 10,496,239 | 0.999 | -0.100 % | 0.22 | 47 | 0.07 | 156 | 27 | 3 | VERIFIED |
| quadratic.bin | synthetic | 10,485,760 | 10,496,239 | 0.999 | -0.100 % | 0.20 | 52 | 0.07 | 156 | 27 | 3 | VERIFIED |
| text.bin | synthetic | 10,485,760 | 6,564,116 | 1.597 | 37.400 % | 0.17 | 63 | 0.07 | 143 | 23 | 3 | VERIFIED |
| json.bin | synthetic | 10,485,760 | 7,756,054 | 1.352 | 26.033 % | 0.18 | 58 | 0.07 | 153 | 25 | 3 | VERIFIED |
| csv.bin | synthetic | 10,485,760 | 7,527,860 | 1.393 | 28.209 % | 0.20 | 51 | 0.08 | 127 | 24 | 3 | VERIFIED |
| xml.bin | synthetic | 10,485,760 | 7,594,818 | 1.381 | 27.570 % | 0.30 | 35 | 0.11 | 97 | 24 | 3 | VERIFIED |
| video.bin | synthetic | 10,485,760 | 430,252 | 24.371 | 95.897 % | 0.17 | 62 | 0.11 | 93 | 16 | 3 | VERIFIED |
| json-100M.bin | synthetic | 104,857,600 | 77,563,068 | 1.352 | 26.030 % | 2.58 | 41 | 0.87 | 121 | 163 | 3 | VERIFIED |
| zeros-1G.bin | synthetic | 1,073,741,824 | 390 | 2753184.164 | 100.000 % | 9.38 | 115 | 2.45 | 439 | 1,078 | 1 | VERIFIED |
| executable.bin | real | 421,040 | 387,242 | 1.087 | 8.027 % | 0.02 | 19 | 0.01 | 49 | 5 | 3 | VERIFIED |
| executable-rust.bin | real | 25,441,360 | 22,241,315 | 1.144 | 12.578 % | 0.79 | 32 | 0.29 | 89 | 57 | 3 | VERIFIED |
| source.tar | real | 122,880 | 88,281 | 1.392 | 28.157 % | 0.01 | 11 | 0.00 | – | 29 | 3 | VERIFIED |
| archive.zip | real | 2,850,055 | 2,853,080 | 0.999 | -0.106 % | 0.09 | 31 | 0.03 | 103 | 29 | 3 | VERIFIED |
| frame.bmp | real | 6,220,854 | 1,722,366 | 3.612 | 72.313 % | 0.11 | 54 | 0.04 | 142 | 29 | 3 | VERIFIED |
| frame.png | real | 758,189 | 759,151 | 0.999 | -0.127 % | 0.03 | 25 | 0.01 | 71 | 29 | 3 | VERIFIED |
| frame.jpg | real | 151,945 | 151,839 | 1.001 | 0.070 % | 0.01 | 11 | 0.00 | – | 29 | 3 | VERIFIED |
| audio.wav | real | 1,920,078 | 1,852,698 | 1.036 | 3.509 % | 0.04 | 48 | 0.02 | 100 | 29 | 3 | VERIFIED |
| video-976x640-gray.raw | real | 6,246,400 | 2,463,908 | 2.535 | 60.555 % | 0.11 | 56 | 0.05 | 114 | 29 | 3 | VERIFIED |
| video-33.mp4 | real MP4 | 1,982,036,895 | 1,983,661,656 | 0.999 | -0.082 % | 38.13 | 52 | 11.70 | 169 | 2,555 | 1 | VERIFIED |
| video-01.mp4 | real MP4 | 9,769,939 | 9,777,660 | 0.999 | -0.079 % | 0.24 | 40 | 0.07 | 149 | 26 | 3 | VERIFIED |
| video-15.mp4 | real MP4 | 13,476,943 | 13,484,028 | 0.999 | -0.053 % | 0.27 | 50 | 0.08 | 165 | 33 | 3 | VERIFIED |
| video-13.mp4 | real MP4 | 13,311,294 | 13,320,507 | 0.999 | -0.069 % | 0.26 | 52 | 0.09 | 149 | 33 | 3 | VERIFIED |
| video-32.mp4 | real MP4 | 38,300,104 | 38,326,390 | 0.999 | -0.069 % | 0.73 | 53 | 0.24 | 162 | 83 | 3 | VERIFIED |
| video-34.mp4 | real MP4 | 6,022,560,852 | 6,006,412,300 | 1.003 | 0.268 % | 136.04 | 44 | 50.21 | 120 | 6,263 | 1 | VERIFIED |

Times are medians. Compression includes writing the archive, and decompression runs in a new process that is not given the original. Verification compares every byte and the SHA-256. "RAM" is peak RSS and includes the pages of the mapped file, which the kernel can release; that is why it grows with the file. Files over 1 GB were measured once. Other jobs were running on the computer at the same time, so speeds are indicative.

### The geometry of the patent, given explicitly

| File | Options | Unique blocks / total | Archive (B) | Ratio |
|---|---|---:|---:|---:|
| video-976x640-gray.raw | `--image 976x640 --symbol-bits 8`, 61 blocks | 8,517 / 24,400 | 1,472,490 | 4.242 |
| video-976x640-gray.raw | the same, 64 blocks with padding | 8,517 / 25,600 | 1,473,912 | 4.238 |
| video.bin (RGB) | `--symbol-bits 24`, 61 blocks | 256 / 12,200 | 1,120,118 | 9.361 |
| video.bin (RGB) | the same, 64 blocks | 256 / 12,800 | 1,120,251 | 9.360 |

The variant with 64 blocks is no better. Padding adds references but no new blocks, because the empty blocks are identical. Automatic detection does not recognise raw video without a header. Without `--image`, the same grey file only comes down to 2,463,908 bytes.

## The components of the patent

| Component | What was implemented | Where | Interpretation | Result | What the patent leaves out |
|---|---|---|---|---|---|
| Memory 30, pixels | The alphabet of elementary values, implicit or transmitted | `crates/classic/src/source.rs`, `Alphabet` | H1 | Transmitted only when it shortens the addresses. For `video.bin`: 768 B | The content and size of the memory |
| Memory 31, blocks of 16 × 16 | The store of unique blocks, with exact comparison | `crates/classic/src/encode.rs`, `compress`; `crates/core/src/key.rs`, `KeyIndex` | H2, H7 | Nearly all of the gain is made here | The format of the block code |
| Memory 32, strips of 61 blocks | Unique sequences of block numbers | `encode.rs`, `SeqStore` | H3, H4 | A gain only on long or aligned repeats | The length of the strip code |
| Memory 33, pictures of 40 strips | Unique sequences of strip numbers | `encode.rs`, `SeqStore` | H3, H4 | A gain only on identical pictures | The length of the picture code |
| Memories 34–40, programmes | The list of pictures and the programme code | `encode.rs`, `compress` | H6 | A few bytes | How several programmes are addressed |
| Processor 41 (coding) | The encoder | `encode.rs` | H5 | 32–127 MB/s | The search algorithm |
| Processor 44 (decoding) | The decoder, separate from the encoder | `crates/classic/src/decode.rs` | H5 | 89–516 MB/s | The decoding algorithm |
| Carrier 42–43 | The KRC1 container | `crates/core/src/krc.rs` | H5 | 99 B for an empty file | The format of the data on the carrier |
| Incomplete edges | Reversible padding | `source.rs`, `Source::load` | H8 | Exact at any length | Not treated |
| `2 = 1 − 20` (NL1005930C2) | Optional, picture = picture + constant | `encode.rs`, `OffsetFrames` | H11 | Off by default, because it does not appear in NL1009908C2 | Where it is used, if at all |

Interpretations H1–H11 are described in `docs/research/reconstruction-hypotheses.md`, and the gaps in `docs/research/missing-information.md`.

## What the results show

1. **The claim in the patent, "about 1/8 or less", can be reached**, but only on pictures with much repeated content: `video.bin` gets to 1/9.4. On a real frame with gradients (`frame.bmp`) the ratio is 3.6, and on the grey video 4.2.
2. **Exact deduplication does not see structure.** A counter (`counter32`) or a quadratic sequence has no two equal blocks, so the archive grows by 0.1 %, although the rule fits in a few bytes. This is the target of the Experimental engine.
3. **An MP4 is already compressed.** Blocks of 256 bytes repeat extremely rarely, and the cost of the addresses exceeds the gain.
4. **We found no sign that the hierarchy of memories gets around the information limit.** The address of a new block, together with the block, always costs at least as much as the block.

## External checks

Run on `video-01.mp4`, decompressed in a process without environment variables and without access to the original:

- `sha256sum`: the same for the original and for the rebuilt file. VERIFIED
- `cmp`: no differences. VERIFIED
- `ffprobe`: H.264 1080 × 1920, 289 frames, plus AAC. VERIFIED
