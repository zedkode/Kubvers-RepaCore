# The codecs and how one is chosen

| Name | What it does | Written here |
|---|---|---|
| `rle` | value–length pairs | yes |
| `huffman` | canonical codes of at most 15 bits | yes |
| `rans` | static rANS of order 0, 12-bit frequencies | yes |
| `arith` | binary arithmetic coder, order 0 model, adaptive | yes |
| `range` | the same coder, order 1 model | yes |
| `cm` | context mixing: orders 0–6, word, long match, two mixers, final correction | yes |
| `zstd` | level 19 | library |
| `lzma` | level 9 extreme, dictionary of at most 64 MiB, in an xz container without its own checksum | library |
| `brotli` | quality 11, only at `maximum` | library |

The transforms in front of them are reversible and exact: differences on words of 1–8 bytes (order 1–4), XOR with an earlier block, Paeth for images, byte planes, bit planes.

## How one is chosen

1. A sample of 128 KiB is taken from the beginning, the middle and the end.
2. If it has more than 7.9 bits per byte and the best codec gains nothing, the leaf stays RAW. Otherwise media files would cost minutes for nothing.
3. Every pair transform × codec is tried on the sample.
4. The finalists are coded in full. LZMA or zstd always reaches the final, because a sample cannot show repeats that are far apart.
5. The smallest real result is kept. RAW always competes.

## What the measurements show

The figures are in `reports/algorithm-comparison.md`. In short: `cm` wins on text, JSON, XML, CSV and source code, `lzma` on executables, the generators on computed data, the video model on MP4, and `raw` on random data and on other files that are already compressed. `rle`, `huffman` and `rans` were not indispensable on any file measured; see the ablation in `EXPERIMENTS.md`, section 7.
