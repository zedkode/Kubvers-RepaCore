# The KRC1 format

This document describes the complete binary format. Sections 1–5 are enough for an independent decoder of **Classic** archives. Sections 6–11 describe **Experimental** archives. The only parts defined normatively by the source code rather than by text are the context model for video and the H.264 syntax parsing (see 11.6).

Conventions:

- All fixed-width integers are unsigned, little-endian, unless stated otherwise.
- `uv` = unsigned LEB128, at most 64 bits: 7 bits per byte, least significant first; bit 7 set means that another byte follows.
- `sv` = `uv` with zigzag: `v = (u >> 1) ^ -(u & 1)`.
- `blob` = a `uv` length, then that many bytes.
- `width(n)` = the minimum number of bits that tell `n` values apart: 0 for `n ≤ 1`, otherwise `64 - clz64(n - 1)`.
- "Bit stream": in every byte the most significant bit comes first. A value of `k` bits is written from its most significant bit. The rest of the last byte is filled with zeros.

## 1. The container

```
header (64 bytes) | sections | end marker (12 bytes)
```

| Offset | Length | Field |
|---:|---:|---|
| 0 | 4 | magic `KRC1` |
| 4 | 2 | format version = 1 |
| 6 | 1 | engine: 1 Classic, 2 Experimental |
| 7 | 1 | mode: 0 standalone, 1 shared |
| 8 | 4 | flags; Classic: bit 0 = frames with an offset; Experimental: 0. The encoder writes 0 in undefined bits, the decoder ignores them |
| 12 | 2 | engine version = 1 |
| 14 | 2 | reserved, 0 |
| 16 | 8 | size of the original file |
| 24 | 32 | SHA-256 of the original file |
| 56 | 4 | number of sections |
| 60 | 4 | CRC-32 (IEEE, as in zlib) of bytes 0–59 |

The order of sections with different tags does not matter and must not be assumed: the Classic encoder writes the parameters last, and the Experimental one writes the graph after the leaves. Only the order of sections with the same tag matters.

A section: `tag u8 | length u64 | CRC-32 of the content u32 | content`.

The end marker: `KRCE | total length of the file u64`.

The header is written last, so an interrupted write never looks like a valid archive. The decoder refuses the file if the magic, the version, a CRC or the total length does not match; if there are bytes between the last section and the end marker; or if a section goes beyond the file. At the end it compares the SHA-256 of the result with the header.

## 2. Classic: sections

| Tag | Content | Occurrences |
|---:|---|---|
| 1 | parameters | one |
| 2 | alphabet (the reference memory) | one if `n_values > 0` |
| 3 | key blocks | any number, in order |
| 4 | strips | any number, in order; concatenated |
| 5 | frames | any number, in order; concatenated |
| 6 | the program code | any number, in order; concatenated |
| 7 | prologue: bytes copied before the body | at most one |
| 8 | epilogue: bytes copied after the body | at most one |

**Parameters**: ten `uv`, in order: `symbol_bits` (1, 4, 8, 16, 24, 32), `strip_blocks`, `frame_strips`, `image_width`, `image_height`, `symbols`, `n_blocks`, `n_strips`, `n_frames`, `n_values`. If width and height are both 0, the stream is one-dimensional.

The body has `symbols × symbol_bits / 8` bytes (exactly). Prologue + body + epilogue = the original size.

**Symbols ↔ bytes.** 1 bit: the most significant bit comes first. 4 bits: the upper half comes first. 8, 16, 24, 32 bits: little-endian.

## 3. Classic: definitions

**Alphabet**: if `n_values = 0`, the address of a symbol is its value and has `A = symbol_bits` bits. Otherwise section 2 is a bit stream with `n_values` values of `symbol_bits` bits each; the address is the position in the table, with `A = width(n_values)` bits.

**Block** = 256 symbols. The definitions are in the sections with tag 3, one after another, without alignment:

- bit 0: 256 addresses of `A` bits follow;
- bit 1: 8 bits `k - 1` follow, then `k` addresses of `A` bits, then 256 indices of `width(k)` bits into the list of the `k` values.

Every section starts at bit 0 with a new block. When fewer than 8 bits are left in a section and another section follows, reading continues there. Blocks are numbered from 0, in the order of their definitions, up to `n_blocks`.

**Reference**: a counter `seen` starts at 0 for each kind of definition.

- bit 0: the new definition with number `seen`; then `seen += 1`;
- bit 1: `width(seen)` bits follow, with the number of a definition already seen.

**Strips**: a bit stream of references to blocks. Every strip has `strip_blocks` references; only the last may have fewer. **Frames**: the same, with `frame_strips` references to strips.

The number of references in the last definition follows from the length. Let `T` be the total number of blocks in the stream: `ceil(symbols / 256)` for a one-dimensional stream; for images `symbols / (w·h) × strip_blocks × frame_strips`. For `n = 0` the result is 0, otherwise `rest(n, m) = (n - 1) mod m + 1`. The last strip has `rest(T, strip_blocks)` blocks, and the last frame has `rest(ceil(T / strip_blocks), frame_strips)` strips. A short strip or frame is always the last definition. At the end of the strips `seen` must be `n_blocks`, and at the end of the frames `n_strips`.

## 4. Classic: the program

Frames are rebuilt until all symbols are obtained. A frame has `C = 256 × strip_blocks × frame_strips` symbols in a one-dimensional stream, and `w × h` for images. The last one-dimensional frame may be shorter.

- Without the offset flag: a reference to a frame, as above.
- With the offset flag: bit 0 = the new frame `seen`, then `seen += 1`. Bit 1: a bit `d` follows, then `width(seen)` bits with the number of the frame; if `d = 1`, `symbol_bits` bits follow with a value that is added modulo `2^symbol_bits` to every symbol of the frame.

**One-dimensional stream**: the symbols of the frame are the blocks of its strips, in order; the surplus at the end of the last block is ignored.

**Image**: `strip_blocks ≥ ceil(w / 16)` and `frame_strips ≥ ceil(h / 16)`; the encoder uses exactly these values unless told otherwise. A frame always has all its strips and all its blocks. A block is a square of 16 × 16 pixels, row by row. Block `x` of strip `y` covers the pixels from column `16x` and row `16y`. Pixels outside the image are padding and are ignored.

## 5. Classic: the result

`prologue | body | epilogue`, checked with SHA-256.

## 6. Experimental: sections

| Tag | Content |
|---:|---|
| 16 | a leaf; leaves are numbered from 0, in the order of the sections |
| 17 | the graph (exactly one) |
| 32 | only in RepaBase packs: the index (section 12) |

The file is the concatenation of the pieces that the graph lists in order.

**Packed block** (`packed`): `transform | codec u8 | uv length | blob`. The bytes of the blob are decoded with the codec to `length` bytes, then the transform is inverted.

## 7. Experimental: leaves

A leaf starts with `type u8 | uv original length`.

| Type | Name | Continuation |
|---:|---|---|
| 0 | Literal | `packed` |
| 1 | Generated | `program` (section 9) |
| 2 | Delta | `uv leaf, uv offset, uv length` of the base, then `packed` with a delta (7.1) |
| 3 | Dictionary | the same description of the base, then a zstd frame with the base as a raw prefix (`ZSTD_DCtx_refPrefix`), whatever its first bytes are |
| 4 | Residual | `program`, then `packed` with a delta against the output of the program |
| 5 | Video | section 11 |
| 6 | External | 32 bytes: the SHA-256 of the leaf in RepaBase |

The base of a leaf must have a smaller number, must not have a base itself and must not be `Generated`. So decoding is never recursive. A `Generated` leaf is only used whole.

### 7.1 Delta

The first byte is the kind:

- 0: base and target have the same length. Repeated until the end: `uv skip`, `uv n`, then `n` bytes that are applied by XOR over the base, after the position has advanced by `skip`. Then the position advances by `n`.
- 1: the same, but instead of `n` bytes a single one follows, which is added modulo 256 to each of the `n` bytes.
- 2: copy/insert. Repeated: `uv h`, `n = h >> 1`. If `h` is odd: `uv from`, and `n` bytes are copied from the base. If it is even: `n` new bytes follow.

### 7.2 Transforms

`d` is the original block, and calculations on words are little-endian and modulo the word size. Indices fall outside `d` only where the value 0 is specified.

The code is a `u8`.

| Code | Parameters | Forward |
|---:|---|---|
| 0 | – | identity |
| 1 | `width u8, order u8, uv distance` | `order` times: from every whole word, starting at byte `distance`, the word `distance` bytes earlier is subtracted. Width is 1, 2, 4 or 8, order is at most 4, and distance is a non-zero multiple of the width |
| 2 | `uv distance` | XOR with the byte `distance` earlier |
| 3 | `bpp u8, uv row` | the Paeth prediction (as in PNG) from left (`i − bpp`), above (`i − row`) and above-left (`i − row − bpp`) is subtracted. Indexing is linear: unlike in PNG, the left neighbour of the first pixel of a row is the last pixel of the previous row. Only a neighbour with a negative index is 0 |
| 4 | `width u8` (2–16) | first the bytes 0 of all words, then the bytes 1 and so on; an incomplete remainder stays in place |
| 5 | – | every group of 8 bytes, seen as a matrix of 8 × 8 bits, is transposed; the remainder stays |

In the transposition, bit `j` (0 = least significant) of byte `i` becomes bit `i` of byte `j`.

## 8. Experimental: the graph

The content of section 17: `codec u8 | uv length | coded bytes`. After decoding:

1. `uv n`: the number of atoms;
2. `n × sv`: the leaf number, as a difference from the previous atom (the first from 0);
3. `n × sv`: the offset, as a difference from an estimate. The estimate is `offset + length` of the previous atom if it has the same leaf, otherwise 0;
4. `n × uv`: the length;
5. `n × uv`: the number of repeats minus 1;
6. `blob`: the grammar.

**The grammar**: `uv σ` (equal to `n`), `uv R` rules, `uv S` length of the start sequence; `R × uv` lengths of the rules; the symbols of all rules; the symbols of the start sequence, all `uv`. A symbol `s < σ` is atom `s`; otherwise it is rule `s − σ`. Rule `i` may use only symbols `< σ + i`, so cycles cannot be expressed. A rule has at least two symbols.

Expanding the start sequence gives the atoms in order. Each atom means `repeats` copies of the bytes `[offset, offset + length)` of its leaf.

## 9. Experimental: programs

A program is a list of data, not code: it has no loops, no addresses, no access to files or to the network. The length of the output is fixed by the leaf. `w` is the word width: 1, 2, 4 or 8 bytes. `be` = 1 means big-endian words.

The code is a `u8`.

| Code | Parameters | The step |
|---:|---|---|
| 0 Periodic | `blob` (1–65536 bytes) | writes the period |
| 1 Poly | `w u8, be u8, n u8 (1–5), n × uv` | writes `d[0]`, then for `i = 1..n−1`, ascending: `d[i−1] += d[i]` |
| 2 Affine | `w u8, be u8, uv x, uv a, uv c` | writes `x`, then `x = a·x + c` |
| 3 XorRecurrence | `w u8, uv n (1–1024), ceil(n/8) bytes of taps, n words` | writes the oldest of the last `n` words; the new word is the XOR of those at positions `t` (0 = oldest) with bit `t mod 8` of byte `t / 8` set |
| 4 SplitMix | `state u64, gamma u64` | writes `mix(state)`, then `state += gamma` |
| 5 Columns | `n u8, n Poly programs`, each complete, including its code byte 1 | one step from each column |

`mix(z)`: `z = (z ^ z>>30)·0xbf58476d1ce4e5b9; z = (z ^ z>>27)·0x94d049bb133111eb; z ^ z>>31`, modulo 2^64. Calculations are modulo `2^(8w)`.

## 10. Experimental: codecs

| Code | Codec |
|---:|---|
| 0 | raw |
| 1 | RLE: repeated `uv h`; `h` odd: one byte repeated `h >> 1` times; `h` even: `h >> 1` literal bytes |
| 2 | canonical Huffman: 256 × 4 bits of lengths (0 = absent, at most 15), then the codes, as a bit stream; codes are assigned in ascending order of length, then of symbol |
| 3 | rANS: 256 × `uv` frequencies with sum 4096, initial state `u32`, then the renormalisation bytes. Decoding: `s = slot[x & 4095]`, `x = f[s]·(x >> 12) + (x & 4095) − cum[s]`; while `x < 2^23`: `x = x·256 + byte`. The final state is `2^23` and no bytes are left |
| 4 | adaptive arithmetic, order 0 (10.1, 10.2) |
| 5 | adaptive arithmetic, order 1 (10.1, 10.2) |
| 6 | context mixing (10.3) |
| 7 | zstd, one frame |
| 8 | LZMA2 in an `.xz` stream without its own checksum |
| 9 | Brotli |

### 10.1 The binary arithmetic coder

State: `lo = 0`, `hi = 2^32 − 1`, `x` = the first 4 bytes, big-endian. After the end of the data zeros are read. For a bit with probability `p` (16 bits) of being 1:

```
p   = clamp(p, 1, 65535)
mid = lo + ((hi - lo) * p >> 16)          # on 64 bits
bit = x <= mid;  if bit: hi = mid, else lo = mid + 1
while the top bytes of lo and hi are equal:
    lo <<= 8;  hi = hi << 8 | 255;  x = x << 8 | next byte
```

### 10.2 Counters and the models of order 0 and 1

A counter has 32 bits: the probability on 22 bits (top) and the number of observations on 10 bits (bottom). Its initial value is `2^31`. The probability for the coder is `c >> 16`. Update with limit `L`:

```
n = c & 1023;  p = c >> 10;  target = bit ? 2^22 - 1 : 0
p += (target - p) * floor(655360 / (10 n + 16)) >> 16      # arithmetic shift
if n < L: n += 1
```

Every byte is coded from its most significant bit. The counter is chosen by `c0`, that is 1 followed by the bits already known, and for order 1 also by the previous byte (initially 0). `L = 250`.

### 10.3 Context mixing

Integer tables, computed once:

- `squash(x)`, for `x` limited to ±2047: `65536 / (1 + e^(−x/256))`. It is obtained with `E = 2^62`, multiplied repeatedly: `E = E · 4593706758521714574 >> 62`. For `k ≥ 0`: `P = floor(2^78 / (2^62 + E_k))`, `squash(k) = min(P, 65519)`, and for `k ≥ 1` `squash(−k) = max(65536 − P, 16)`. `squash(−2048) = squash(−2047)`.
- `stretch(p)`, for `i = p >> 4`: the smallest `d` of `0..4095` with `squash(d − 2048) ≥ 16 i + 8` (or 4095), minus 2048.
- `trust(n) = floor(65536 (4n + 1) / (4n + 6))`.
- The input of a counter: `stretch(c >> 16) · trust(c & 1023) >> 16`.

**Mixer** with `N` inputs: the weights start at `floor(81920 / N)`. The output is `clamp((Σ (w_i x_i >> 8)) >> 8, ±2047)`. Update: `e = (bit ? 65535 : 0) − squash(output)`, `w_i = clamp(w_i + (x_i · e · rate >> 18), ±(2^19 − 1))`.

**APM** with 33 nodes per context, initially `squash((i − 16)·128)`: `pos = x + 2048`, `lo = pos >> 7`, `w = pos & 127`. The result is `(t[lo]·(128 − w) + t[lo+1]·w) >> 7`. The nearer node is updated (`lo + 1` if `w > 63`): `t += (target − t) >> 6`, with target 65535 or 0.

**Predicting a bit** uses `N = 9` inputs: order 0; order 1; six hashed contexts; the match.

- `hash(a, s) = ((a + s) · (0x9e3779b97f4a7c15 ^ (s << 32))) >> 32`, on 64 bits, of which 32 bits are kept.
- `c4` = the last 8 bytes, as a 64-bit integer, newest at the bottom. Contexts `i = 0..4` are the last 2, 3, 4, 5, 6 bytes; context 5 is `word | (last byte << 32)`. `ctx_i = hash(context, i + 1)`.
- `word`: for ASCII letters and digits and bytes ≥ 128: `(word ^ lowercase(byte)) · 0x2f0b4c47` modulo 2^32; otherwise 0.
- Initial state: the history, `c4` and `word` are 0, and the contexts are computed from these zeros before the first bit.
- The six contexts use the same table. The table has `S = clamp(power of 2 ≥ 2·length, 2^10, 2^20)` slots of 16 values. At the start of every half byte: `h = ctx_i` for the first, `hash(ctx_i, c0 + 100)` for the second; `tag = (h >> 12) | 1`; `first = (h ^ (i << 17)) & (S − 1)`, `second = first ^ 1`. The slot whose element 0 is `tag` is used. If neither is, the one with fewer observations in element 1 is reinitialised (the first if equal).
- Within the slot, the counter has index `2^b | (the bits of the half already known)`, with `b` = their number.
- The match: `heads` has `clamp(power of 2 ≥ length, 2^8, 2^20)` positions, indexed with the low bits of `hash(last 6 bytes, 77)` and initially 0. After every byte, with `n` = the bytes known: if a match is active, its position and length grow by 1. From `n ≥ 6`: if the length is 0, the position is taken from `heads`; if it is > 0, the length is counted backwards as long as the bytes agree and the length is `< 400` and `< position`; so the final value can equal the position. Then `heads = n`. The input is `±stretch(confidence[min(length, 63)] >> 16)`, without the `trust` factor, with the sign of the predicted bit, if the known bits of the byte agree with the predicted ones; otherwise 0. A wrong prediction sets the length to 0.
- Mixer 1 is chosen by `c0` (256 sets), mixer 2 by `min(k, 7) << 8 | last byte` (2048 sets), with `k = 0` without a prediction and `floor(log2(length)) + 1` otherwise. The rate is 6. Each mixer learns from its own output.
- `x = (output1 + output2) >> 1`. `p = (2·squash(x) + APM1(x, c0) + APM2(x, last byte << 8 | c0)) >> 2`.
- The limits of the counters: 250 for orders 0 and 1, 120 for the slots, 1000 for the confidence (updated with "the prediction was right").

## 11. Experimental: the Video leaf

It holds a part of a file with H.264 NAL units whose CABAC bits are recoded with a better model. Decoding restores the bits and runs the original CABAC coder, so it gives exactly the initial bytes, not just the same picture.

```
prefix u8 (1–4) | n u8 | n × blob (SPS and PPS) | packed plan | packed rest | bins (to the end)
```

1. `plan` is a list of slices: `uv distance | uv cut | uv t | t bytes`.
2. For each slice: `distance` bytes are copied from `rest`. The slice header is read from `rest`, in RBSP form (without the 0x03 protection bytes), including the NAL byte, padded to a whole byte, as H.264 requires before the CABAC data.
3. The syntax of the slice is walked. Every bin is decoded from `bins` and coded at once with the CABAC coder of H.264 (9.3.4.2).
4. The last `cut` bytes of the CABAC bytes obtained are removed and the `t` bytes are added; both values are at most 64. Some encoders write other values after the stop bit than the standard provides.
5. The 0x03 protection bytes are inserted again, and the length is written in front, on `prefix` bytes, big-endian.
6. After the last slice the rest of `rest` is copied.

### 11.6 The normative part in the code

The contexts of the model are defined by `crates/avc/src/model.rs` and `crates/avc/src/slice.rs`; the arithmetic coder, the counters, the mixer and the APM are those of section 10. An independent decoder for this kind of leaf must reproduce exactly these two files. Any change to them needs a new engine version.

## 12. RepaBase

A base is a directory with `packs/NNNNNNNN.krb`. A pack is a KRC1 container with engine 2 and mode 1. It has leaves (tag 16) only of type Literal or Video, and one section 32, the index. For each leaf, in order: `SHA-256 of the content (32) | uv length | uv number of segments | segments: hash u64, uv length`. The segments cover the leaf from its beginning, without gaps. The hash only proposes candidates: the encoder always compares the bytes.

In the header of the pack, the size is the sum of the lengths of the leaves, and the SHA-256 is that of the index.

An archive with mode 1 (shared) cannot be decoded without its base. Its real cost is the archive plus the part of the base that it needs.

## 13. Limits

All pictures of a Video leaf have the same dimensions. An `.xz` stream has a dictionary of at most 64 MiB. The decoder measures the work: each time a leaf is decoded it adds the length of the leaf, and each time a Generated leaf is used it adds its coded size. If the sum exceeds `256 × bytes produced so far + the memory limit`, it stops with an error. The size declared in the header is not used for this, because whoever made the archive chose it.

An encoder has to take this into account. The one here simulates a decoder with the default memory (4 GiB, a quarter of it guaranteed for leaves) and uses at most a quarter of the work.

The decoder refuses to allocate more than the requested memory limit and to produce more than the output limit. Every size read from the archive is checked before allocation.
