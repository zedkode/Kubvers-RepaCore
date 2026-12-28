# Architecture of the Experimental engine

The engine describes a file as a graph of leaves, and codes each leaf with the method that really came out smallest. The exact format is in `docs/format/krc1.md`; the algorithms are explained in `docs/algorithms/`.

## The path of a file

1. **Reading.** The file is mapped into memory, read-only. The system can release its pages at any time, so the file can be larger than RAM.
2. **Video** (`layout.rs`, crates `mp4` and `avc`). If the file is ISO BMFF with an H.264 track, the regions with NAL units become Video leaves of at most `segment` bytes. The rest of the file, unknown boxes included, goes on as ordinary data.
3. **Generators** (`math`). Blocks reproduced in full by a short program become Generated leaves. If the program is wrong in a few places, the leaf becomes Residual. A program is accepted only if it takes less than the data would take compressed with zstd.
4. **Deduplication** (`dag`, `core::key`). The rest is cut into segments, by content (FastCDC) or at fixed length. A known segment, confirmed by a **byte-by-byte comparison**, becomes a reference. One that resembles another becomes Delta or Dictionary, if the difference is less than half of its own cost.
5. **Choosing the layout.** Deduplication cuts the data and can hurt models that look far. The engine estimates the cost with and without it (zstd with a long window) and keeps the smaller. Then it simulates the memory of the decoder: if small pieces would come from more leaves than fit, it uses smaller leaves, and if that is still not enough it gives up deduplication (`affordable`).
6. **Coding** (`select.rs`, `entropy`). For each leaf, every pair transform × codec is tried on a sample. The finalists are coded in full and the smallest wins. If nothing helps, the leaf stays RAW.
7. **Graph** (`dag`, `grammar`). The list of pieces becomes a graph with repeats and rules (Re-Pair or Sequitur, whichever is shorter). Rules refer only to smaller symbols, so expansion always ends and cycles cannot be written.
8. **Verification.** By default the temporary archive is decoded and compared byte by byte with the original **before** it gets its final name. If it differs, it stays as `NAME.failed1`, and an older archive is not touched.

## Correspondence with the node types of the project brief

| Node | Where it is |
|---|---|
| Raw, Literal | the Literal leaf, with the RAW codec or another |
| Reference | a piece in the graph: leaf, position, length |
| Sequence | the rules and the main sequence of the graph |
| Repeat | the repeat count of an atom |
| Delta | the Delta leaf |
| Dictionary | the Dictionary leaf (zstd with the base leaf as prefix) |
| Generated | the Generated leaf |
| Transform | the transform in front of the codec, in any packed leaf |
| Prediction | the predictive transforms (differences, Paeth) and the CABAC model |
| Residual | the Residual leaf |

Nodes are not separate objects on disk: a graph with one node type per byte would cost more than the data it describes. Unused leaves are not written.

## Crates

| Crate | Role |
|---|---|
| `core` | errors, bounded reading, bits, the KRC container, SHA-256, atomic writing, threads with results in order |
| `classic` | the engine of the patent, unchanged since the baseline |
| `entropy` | RLE, Huffman, rANS, arithmetic, range, context mixing; zstd, LZMA and Brotli through libraries |
| `math` | generators and reversible transforms |
| `grammar` | Re-Pair, Sequitur |
| `delta` | differences from a similar block |
| `dag` | content-defined segmentation and the graph |
| `mp4`, `avc` | ISO BMFF parser, exact H.264 recompression |
| `experimental` | analysis, selection, encoding, decoding |
| `reference` | RepaBase |
| `gpu` | CPU–GPU experiment, off by default |
| `cli` | the `repacore` program |

Differences from the structure proposed in the brief: `video` is split into `mp4` and `avc`, because one reads the container and the other the stream; the benchmark, the report and the laboratory are modules of `cli`, because nothing else uses them.

## Memory and threads

- Leaves are coded in parallel and written in order; at most `2 × threads` results wait. The archive does not depend on the number of threads (tested).
- `--memory-limit` lowers the number of threads until leaves and models fit. A video model takes up to 128 MiB per thread.
- While decoding, leaves stay in a cache limited to half of the budget; what does not fit is decoded again. The total work is capped at 256 decoded bytes for every byte produced, plus the allowed memory once, so that a hostile archive cannot keep the processor busy forever. The encoder respects the limit with a fourfold reserve.
- Decompression to a file first checks that the result fits on the disk.
- `--max-runtime` moves the rest of the file to the fast settings. The archive stays exact, but its bytes then depend on the speed of the computer.

## Levels

| | fast | normal | maximum |
|---|---|---|---|
| Codecs switched off | cm, lzma, brotli, arith | cm, brotli | none |
| Video | no | yes | yes |
| Average segment | 16 KiB | 8 KiB | 4 KiB |
| Literal leaf | 4 MiB | 8 MiB | 64 MiB |
| Video segment | 16 MiB | 16 MiB | 64 MiB |
| Finalists | 1 | 1 | 3 |

Any algorithm is switched on or off separately with `--enable`, `--disable` and `--only`.

## RepaBase

A directory of immutable packs. Each pack is a KRC container with coded leaves and an index of their segments. A `shared` archive refers to leaves by SHA-256.

- A new pack is written to a temporary file, synchronised to disk and renamed **before** the archive that needs it. An interruption leaves at most one unused pack, never an archive without its data.
- Only one process can add at a time (file lock).
- A damaged pack does not block the others: archives that do not need it are decoded, `database verify` reports it, and adding is refused until it is repaired.
- `database export` turns a `shared` archive into a standalone one.
- The cost is always reported separately: the archive, the growth of the base, and their sum.
