# Status

Updated on 28 December 2026.

| Phase | Status | Where |
|---|---|---|
| 0. Patent analysis | done: text, 8 claims, figures, gaps, hypotheses, theoretical limits | `docs/research/` |
| 1. RepaCore Classic | done | `crates/classic` |
| 2. Classic baseline | done, unchanged since | `reports/classic-baseline.md` |
| 3. RepaCore Experimental | done | `docs/architecture/experimental.md` |
| 4. Real MP4 files | done, mode A (exact file) | `reports/mp4-results.md` |
| 5. CPU, GPU, resource limits | done; `compress` stays on the CPU | `EXPERIMENTS.md`, section 4 |
| KRC1 format | done, checked with an independent decoder | `docs/format/krc1.md` |
| Search laboratory | done; no default was changed | `EXPERIMENTS.md`, section 3 |
| Benchmarks | done | `reports/` |

## Checks on the final source

| Check | Result |
|---|---|
| `cargo fmt --check` | VERIFIED |
| `cargo clippy --workspace --all-targets -- -D warnings` | VERIFIED |
| `cargo test`, all 13 crates | VERIFIED, 67 tests, 0 failed |
| `cargo build --release --workspace` | VERIFIED |
| Fuzzing | VERIFIED, 1,600 files restored, 12,000 damaged archives without a panic |
| Long fuzzing, on a version before the last fixes | VERIFIED, 8,000 and 60,000 |
| `scripts/cross_check.sh`, the Python decoder | VERIFIED, 110 of 110 archives |
| Secret scan, dependency audit, shellcheck, semgrep | VERIFIED |
| Measurements | VERIFIED, 882 file–method pairs, 0 differences; see `reports/integrity-results.md` |

## Not done, on purpose

- Modes B and C for MP4 (only the stream, only the pictures). They do not restore the file, so they cannot be compared with mode A.
- CAVLC, HEVC, AV1 and AAC: they stay unchanged in the archive. See `NEXT_STEPS.md`.
