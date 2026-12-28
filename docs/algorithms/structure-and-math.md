# Structure, repetition and mathematics

## Segmentation

`FastCdc` cuts where a rolling hash of the last bytes has a certain form. An insertion moves only the cuts around it, so the other segments are still recognised. `Fixed` cuts at equal distances and is better only for aligned data (disks, tables).

The patent works with fixed blocks of 16×16 elements; that is why Classic misses repeats shifted by one byte. Experimental finds them.

Cutting at bit positions exists only in Classic (`--symbol-bits 1`). It was dropped from Experimental: a reference costs 2–5 bytes, and in real data repeats that are not aligned to a byte occur practically only in compressed streams, where the CABAC recompression handles them properly.

## Similarity

Two super-features per segment find similar candidates. The difference is the shortest of three forms:
- sparse XOR: only the changed parts;
- a constant difference over runs, the general form of the example "2 = 1 − 20" in NL1005930C2;
- copy and insert, for shifted content.

## Grammar

The sequence of references is compressed with Re-Pair and with Sequitur, and the shorter one is kept. Both give a straight-line program: rule `i` uses only symbols smaller than itself. Re-Pair stops when a new pair no longer brings a gain.

The grammar is applied to references, not to bytes. On bytes, zstd and LZMA do the same at a lower cost per reference.

## Generators

| Program | Recognises | Search |
|---|---|---|
| Periodic | any period up to 64 KiB | the second appearance of the first 16 bytes, checked on the whole block |
| Poly | constants, arithmetic progressions, polynomials up to degree 4 | finite differences |
| Affine | `x ← a·x + c`: geometric progressions, congruential generators | solved modulo 2ⁿ from three consecutive values |
| Xor | linear recurrences on bits: xorshift, LFSR | Berlekamp–Massey |
| SplitMix | the SplitMix64 generator | inverting the mixing function |
| Columns | records with one polynomial per column | Poly on each column |

The language is closed: six instructions, no jumps, no loops of its own, no access to files, network or processes. The length of the result is known in advance, so time and memory are bounded. A program that is found is checked byte by byte before use.

A pseudo-random generator looks like noise to any general compressor. Once recognised, 10 MB become less than 700 bytes. This does not contradict information theory: the data had a short description from the start.
