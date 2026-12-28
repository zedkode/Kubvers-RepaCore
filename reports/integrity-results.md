# Integrity

The rule: an archive counts only if a new process that does not know the original restores the same bytes.

| Method | Restorations | Identical (bytes and SHA-256) | Data restored (GB) |
|---|---:|---:|---:|
| brotli | 135 | 135 | 1.4 |
| classic | 151 | 151 | 5.9 |
| experimental | 686 | 686 | 25.9 |
| lz4 | 138 | 138 | 4.7 |
| lzma | 154 | 154 | 8.0 |
| raw | 139 | 139 | 5.7 |
| zstd | 155 | 155 | 14.0 |

No difference in any restoration.

## Checks outside the program

| Check | Result |
|---|---|
| `video-01.mp4` (9,769,939 B): archive decoded in a process with an empty environment, started in `/`; `sha256sum` and `cmp` against the original; `ffprobe` reads 289 H.264 frames and 453 AAC frames | VERIFIED |
| `video-33.mp4` (1,982,036,895 B), with `scripts/external_check.sh`: `sha256sum` and `cmp` | VERIFIED |
| Independent Python decoder, `scripts/cross_check.sh`: 110 archives of every kind except Video and RepaBase | VERIFIED |
| Sizes do not depend on the build: 113 Experimental rows compressed again with a later build give the same size on 112; the other one is the executable at `maximum`, where leaves were deliberately raised to 64 MiB, and it was measured again | VERIFIED |
| The last change touched only the speed of the generators; the 7 kinds of computed files give byte-identical archives before and after, and their rows were measured again | VERIFIED |
| The originals: size, date and permissions unchanged after the external check | VERIFIED |

`ffprobe` was not run on the restored multi-gigabyte files: they are compared byte by byte straight from the decoder's stream, without being written to disk.

## Resistance to damaged archives

| Test | Result |
|---|---|
| Fuzzing: 1,600 randomly composed files, with random settings | all identical |
| Fuzzing: 12,000 damaged archives with repaired checksums | no panic |
| The same test, five times longer, before the last fixes: 8,000 files, 60,000 archives | the same |
| Truncated, modified and hostile archives (regression tests) | a clear error, never other bytes |

## Build and tests

`cargo fmt --check`, `cargo clippy -D warnings`, `cargo test` (67 tests in 13 crates) and `cargo build --release`: VERIFIED on the final source. The bugs found on the way and their regression tests are in `EXPERIMENTS.md`, section 6.
