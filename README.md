# Kubvers RepaCore

An experimental **lossless** compression engine written in Rust, fully offline. It starts from Jan Sloot's patent (NL1009908C2) and measures honestly what his idea can achieve, and what modern methods can.

Two separate engines:

- **Classic**: only what the patent describes, a hierarchy of blocks, strips and frames that are each stored once. Unchanged since the reference measurements.
- **Experimental**: content-defined deduplication, mathematical generators, reversible transforms, context mixing and exact recompression of the H.264 stream.

Every archive holds the SHA-256 of the original, and is decoded and compared byte by byte before it gets its final name.

## What was measured

Space saved, with everything the decoder needs counted:

| Data | Best of LZ4, zstd, LZMA, Brotli | Classic | Experimental |
|---|---:|---:|---:|
| 32 real MP4 files, 585 MB | 0.07 % | −0.07 % (larger) | **10.8 %** |
| 7 real text files (JSON, XML, CSV, source code; 48 MB) | 89.7 % | 18.4 % | **91.5 %** |
| synthetic text, JSON, XML, CSV (10 MB) | 84–94 % | 26–37 % | **89–96 %** |
| random data | 0 % | −0.1 % | 0 % |
| 10 MB of computed data (counter, polynomial, pseudo-random generator) | 0–94 % | −0.1 % | **123–640 bytes** |

"1 GB in 1 KB" is reached only for data that had a short description from the start. For a real film no method exists, and the patent does not describe one. The explanation is in `docs/research/information-theory.md`, the full results in [`reports/final-report.md`](reports/final-report.md).

**This is research software.** So far, video archives can be decoded only by this program. Keep your originals.

## Build

Needs Rust 1.90 or newer, a C compiler and a processor with AVX2.

```sh
cargo build --release --workspace          # target/release/repacore
cargo build --release -p repacore-cli --features gpu   # optional, for analyze --gpu
```

## Use

```sh
repacore analyze film.mp4                              # what it holds and what would help; writes nothing
repacore compress film.mp4 -o film.krc                 # Experimental, normal level, verified
repacore compress film.mp4 --engine classic            # the method of the patent
repacore compress data.bin --level maximum --threads 8 --memory-limit 6G
repacore decompress film.krc -o copy.mp4
repacore verify film.mp4 copy.mp4
repacore inspect film.krc

repacore compare data.bin --algorithms classic,experimental,zstd,lzma,brotli
repacore benchmark data.bin --all-engines --json rows.jsonl
repacore benchmark-directory DIR --recursive
repacore report rows.jsonl --format markdown
repacore research data.bin --iterations 50 --time-budget 30m

repacore compress a.bin --mode shared --base DIR       # new data goes into the base DIR
repacore decompress a.krc -o a.bin --base DIR
repacore database stats DIR
repacore database verify DIR
repacore database export a.krc --base DIR -o whole.krc
```

By default it uses a quarter of the online processors and at most 4 GiB of RAM. It overwrites nothing without `--force`. Limits: `--threads`, `--memory-limit`, `--max-runtime`, `--io-limit`.

Algorithms are switched on and off one by one: `--enable`, `--disable`, `--only` with `rle huffman rans arith range cm zstd lzma brotli math dedup hierarchy delta dictionary transforms video`.

## Where things are

| | |
|---|---|
| `docs/research/` | analysis of the patent, its claims, what is missing, theoretical limits |
| `docs/architecture/`, `docs/algorithms/` | how it works |
| `docs/format/krc1.md` | the format, precise enough for an independent decoder |
| `scripts/krc1_decoder.py` | such a decoder, written from the specification alone; `scripts/cross_check.sh` compares it with the engine |
| `scripts/external_check.sh` | restores an archive in a process with an empty environment and compares with `sha256sum` and `cmp` |
| `reports/` | all measurements |
| `EXPERIMENTS.md` | what was tried, including what did not work |
| `KNOWN_LIMITATIONS.md`, `NEXT_STEPS.md` | limits and directions |

## Tests

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
REPACORE_FUZZ=40 cargo test --release -p repacore-experimental --test round_trip   # long fuzzing
```

The reports are rebuilt from raw rows with `python3 scripts/make_reports.py ROWS.jsonl...`.

## Licence

No licence has been chosen yet, so all rights are reserved. `THIRD-PARTY.md` lists the parts that come from others.
