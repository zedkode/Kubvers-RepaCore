# Known limitations

## In principle
- No algorithm makes every file smaller. Random data grows by a few hundred bytes.
- 1 GB → 1 KB is reached only for data with a description under 1 KB (constant, periodic, made by a recognised program).
- The patent describes no method that gets around these limits. What it leaves out is in `docs/research/missing-information.md`.

## Video
- Only H.264 with CABAC, progressive, 4:2:0, 8 bits is recompressed. CAVLC, interlaced, I_PCM, HEVC, AV1 and AAC sound stay unchanged, so they bring no gain.
- Speed is about 0.5 MB/s per thread, for compression and for decompression, and halves when 14 threads work at once. A file smaller than one segment (16 MiB) uses a single thread.
- There is no random access: a player cannot read a `.krc` directly.

## Speed and resources
- The binary needs a processor with AVX2 (`target-cpu=x86-64-v3`). It does not start on others. This is set in `.cargo/config.toml`.
- `compress` does not use the GPU. The reason is in `EXPERIMENTS.md`.
- `--io-limit` limits writing, not reading.
- `--max-runtime` is checked between leaves: a leaf that has started is finished.
- `--memory-limit` does not count mapped files, which the system can release at any time.
- The encoder assumes a decoder with at least 4 GiB. With much less, an archive with many distant repeats can be refused, with a clear message.
- Deduplication is chosen from an estimate. On `source.tar` that choice cost 1.6 %, and on the Rust executable `maximum` came out 0.7 % larger than `normal`.
- On text, the gain comes only from `maximum`, at about 0.5 MB/s. `normal` ends up about the size of LZMA or Brotli, sometimes up to 11 % larger. PPMd from 7-Zip is 1–3 % smaller on 3 of the 10 text files compared. See `EXPERIMENTS.md`, section 10.
- There is no comparison with paq8, cmix or zpaq.
- Files under a few KB come out larger than with Brotli or LZMA, because of the header and the SHA-256 (about 100 bytes).

## Format and safety
- KRC1 has no encryption, signature or recovery data. A damaged archive is detected, not repaired.
- The contexts of the video model are defined by the source code, not fully described in the specification.
- The content of the file is kept, not its name, date or permissions.
- RepaBase cannot delete: packs that no archive uses any more stay on disk.

## Testing
- Checked only on Fedora Linux, x86-64.
- The independent decoder does not cover Video leaves, RepaBase, byte and bit planes, and the constant delta.
- All real MP4 files tested come from one computer, so from few encoder configurations.
