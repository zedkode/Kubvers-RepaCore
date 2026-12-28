# The eight claims and the code

The code is in `crates/classic/src/`.

| No. | Content (summary) | Implementation | Status |
|---|---|---|---|
| 1 | Method: all possible values in memory, division into fixed parts, block value from values and positions, sequence number | `source.rs` `Alphabet`; `encode.rs` `put_block`; numbering in `KeyIndex::intern` (`crates/core/src/key.rs`) | Implemented |
| 2 | Data = the pixels of a picture, e.g. 640 × 976, blocks of 16 × 16 | `lib.rs` `Params::image`; `source.rs` `Source::load` | Implemented |
| 3 | Strips of 64 blocks, picture of 40 strips | `Params::strip_blocks`, `frame_strips`; the loop in `compress` | Implemented, plus the 61 variant |
| 4 | A digital value for each block and each strip | Sections `BLOCKS` and `STRIPS` | Implemented |
| 5 | Device: reference memory, comparing decoder, block memory, key coder that writes value and position only once | `Alphabet::address`, the buffer `cur`, `KeyIndex` | Implemented |
| 6 | A first memory for the block, a second for strips | `first_at` and `SeqStore` | Implemented |
| 7 | The device applies method 1–4 | `compress` / `decompress` | Implemented |
| 8 | A system with one or more data carriers | The KRC1 container, `crates/core/src/krc.rs` | Implemented |

The claims say **what** is stored, not how many bits it takes. The choice of widths is our interpretation and is in [reconstruction-hypotheses.md](reconstruction-hypotheses.md).
