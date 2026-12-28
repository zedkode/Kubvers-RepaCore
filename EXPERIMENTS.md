# Experiments

All figures were measured on one computer on 28 December 2026. Every variant was decoded and compared with the original; "failed" means no gain, not wrong data, unless stated otherwise.

Rules: tuning used only two clips (a short clip of `video-01.mp4` and a fragment of `video-33.mp4`). One exception: the table size was also checked on `video-29.mp4`. The other MP4 files are a validation set and influenced no setting. No test file is included in the code or in dictionaries. The videos are private and are numbered by size in all reports.

## 1. CABAC recompression: from 8.3 % to 11.5 %

Gain on slice bytes, in percent. A = fragment of `video-01`, B = fragment of `video-33`.

| Step | A | B | Verdict |
|---|---:|---:|---|
| First version, 12 contexts from neighbours, slow learning rate | 8.34 | 9.74 | base |
| Faster learning rates in the mixer | 8.67 | 10.08 | kept |
| Fast counter with limit 127 instead of 1000 | 8.64 | 10.05 | partly kept |
| New contexts for the quantiser (previous decision, previous picture) | – | – | cost of `qp` −9 % → −20 % (A), −15 % → −45 % (B) |
| Modelling the signs of the coefficients (uncompressed in CABAC) | 11.34 | 14.27 | kept, the largest step |
| Final parameters | 11.54 | 14.50 | kept |
| 32-bit arithmetic and a table instead of divisions | 11.54 | – | kept: 6.5 s → 3.5 s |
| Table of 2²⁴ instead of 2²² | +0.09…0.19 points | – | kept, same speed, 128 MiB per thread |

Where the gain is, by kind of element (clip B): quantiser 45 %, 8×8 transform flag 42 %, macroblock types 14 %, coefficient signs 14 %, intra modes 13 %, motion vectors 13 %, coefficient maps 8–11 %. The suffix bits stay incompressible (0 %).

**Failed:** the signs of motion vectors bring only 2–3 %; they stayed because they cost nothing.

**The cost of a restart.** A new model for each segment loses about 17 KB. That is why the segment is 16 MiB at `normal` and 64 MiB at `maximum`.

## 2. Layout and selection

| Problem found | Measured | Solution |
|---|---|---|
| Generators with a long period cost more than LZMA | `video.bin`: 152 KB against 4.4 KB with LZMA | a generator is accepted only if it is cheaper than zstd; now 1441 B |
| Deduplication fragments images | raw frames: 731 KB against 522 KB with LZMA | the layout is compared with and without deduplication; now 519 KB |
| The sample does not see distant repeats | the same case | LZMA or zstd always reaches the final, on the whole block |

## 3. The search laboratory

`repacore research`, 75 seconds per set, settings searched on one file and judged on another that the search never saw. 70 trials in the search phase, all restored identically. The full log is in `reports/research-lab.jsonl`.

| Data | Trials | On the search data | On validation | Verdict |
|---|---:|---:|---:|---|
| executable | 37 | 0 % | 0 % | the defaults are already a local optimum |
| JSON | 8 | 0 % | 0 % | the same |
| text → XML | 9 | −1.29 % | −0.26 %, twice as slow | not worth it at `normal`; `maximum` already has them |
| image → raw video frames | 16 | **−17.19 %** | **+7.94 %** | **overfitting, rejected** |

The last row is the reason for having a validation set: reported alone, the 17 % gain would have looked like a discovery.

No default was changed as a result of the search.

## 4. GPU

RTX 4070 Laptop card, through `wgpu`. The numerical results are the same on CPU and GPU.

| Task | CPU, 1 thread | CPU, 8 threads | GPU |
|---|---:|---:|---:|
| Hashing 4 KiB blocks, 64 MiB | 35.2 ms | **5.4 ms** | 22.0 ms, of which 20.1 ms transfer |
| Searching 4096 periods in 64 KiB blocks, 16 MiB | 2344.7 ms | 534.5 ms | **93.4 ms** |

Starting the GPU takes 271 ms. The first comparison put the CPU at a disadvantage (only 4 jobs for 8 threads) and was repeated; the figures here are the correct ones.

Conclusion: the GPU wins at exhaustive search and loses at hashing. The slow parts of compression (CABAC model, context mixing, LZMA) depend on the previous result bit by bit and cannot move to the GPU without another format. `compress` does not use the GPU; `analyze --gpu` does.

## 5. Independent decoder

A Python decoder was written from `docs/format/krc1.md` alone, without access to the Rust code. It restored 30 of 30 archives identically on the first run, and 16 more with new features. It found one wrong rule in the specification and nine unclear points, all corrected. It is in `scripts/krc1_decoder.py`.

Not covered by it: Video leaves, RepaBase, byte and bit planes, the delta with a constant difference.

## 6. Bugs found and fixed

| Bug | How it was found | Regression test |
|---|---|---|
| A base block that starts like a zstd dictionary stopped the compression | review | `a_base_that_looks_like_a_zstd_dictionary_is_only_data` |
| A hostile archive could ask for unlimited work | review | `work_without_output_is_limited` |
| A graph of a few KB could allocate hundreds of MB | review | `sizes_that_do_not_fit_are_errors` |
| A fatal error in one thread blocked the process | review | `a_panic_in_a_job_ends_the_run` |
| One damaged pack made the whole RepaBase unusable | review | `a_damaged_pack_does_not_take_the_others_along` |
| A damaged leaf was reused for new archives | review | `a_good_copy_replaces_a_damaged_leaf` |
| An MP4 with false tables could fill the memory | review | `tables_cannot_claim_more_samples_than_bytes` |
| The new archive replaced the old one before it was verified | review | verification now runs on the temporary file |
| The first work limit refused a correct archive made by our own encoder | second review | `scattered_repeats_do_not_exceed_what_our_own_decoder_accepts` |
| The same limit could be avoided by declaring a huge file | second review | `work_without_output_is_limited`, with 2⁴⁴ declared bytes |
| An archive of 286 bytes could fill the disk | reproducing the case above | `an_archive_cannot_fill_the_disk` |

No case was found where decompression gives other bytes without an error.

**Fuzzing:** 8,000 randomly composed files, compressed with random settings, all restored identically; 60,000 damaged archives with repaired checksums, no panic. Repeat it with `REPACORE_FUZZ=40 cargo test --release -p repacore-experimental --test round_trip`.

## 7. What each algorithm is worth (ablation)

Each algorithm switched off in turn, at `maximum`. The percentage shows how much the archive grows without it.

| Off | text 1 MB | JSON 3 MB | WAV | MP4, 3 s | synthetic frames | counter | sources (tar) |
|---|---:|---:|---:|---:|---:|---:|---:|
| `cm` | **+45.1 %** | **+56.8 %** | +1.7 % | 0 | 0 | 0 | +11.5 % |
| `math` | 0 | 0 | 0 | 0 | 0 | **+3822 %** | 0 |
| `transforms` | 0 | 0 | +14.6 % | 0 | +452 % | 0 | 0 |
| `video` | 0 | 0 | 0 | **+12.9 %** | 0 | 0 | 0 |
| `brotli` | 0 | 0 | 0 | 0 | +394 % (274 B → 1353 B) | 0 | +0.3 % |
| `dedup` | 0 | 0 | 0 | 0 | 0 | 0 | −1.6 % |
| `lzma`, `arith`, `delta` | under 2 % everywhere | | | | | | |
| `rle`, `huffman`, `rans`, `range`, `zstd`, `dictionary`, `hierarchy` | 0 everywhere | | | | | | |

What this means:

- At `maximum`, context mixing covers everything the simple coders do. RLE, Huffman and rANS **added nothing** on any file, at any level. They stay as points of comparison and as options, not as an advantage.
- At `fast`, where `cm` and `lzma` are off, what counts is `zstd` (+126–145 % without it), the transforms (+23 % on WAV) and `range` (+12 % on WAV).
- On files smaller than one leaf deduplication does not help: LZMA and CM already see the whole block. On `source.tar` it even hurts a little, because the estimate is not perfect.
- On distant repeats deduplication becomes essential: three copies of a 25 MB executable give 4.62 MB with it and 14.04 MB without (zstd 5.15 MB, LZMA 4.68 MB).
- The grammar shortens the graph, but the graph is already small: the difference is between +9 and −28 bytes out of several MB. **A negative result.**

## 8. RepaBase on a real case

Three successive builds of the same program, 92.97 MB in total.

| Variant | Bytes needed |
|---|---:|
| three standalone archives | 16,911,351 |
| RepaBase: 16,396,948 base + 7,177 archives | 16,404,125 |
| one tar, `normal` | 15,225,001 |
| one tar, `--block 128M` | 11,111,796 |
| one tar, zstd 19 with a long window | 12,731,173 |
| one tar, LZMA 9 | 11,191,108 |

The archives have 1–4 KB each, that is "99.99 % saved", but only if the base is not counted. Counted honestly, the saving over separate archives is **3 %**. The builds differ by shifted addresses, so identical segments are few. An archive taken out with `database export` has 10.6 MB, more than the 6.2 MB of one made directly, because it takes whole leaves.

Deduplication is worth it for identical copies and for files that differ in places, not for recompiled programs.

## 9. Larger leaves and speed

| Change | Result | Verdict |
|---|---|---|
| leaf 16 → 64 MiB at `maximum` | the three builds in a tar: 15.2 → 13.0 MB; executable: −0.4 %; JSON 100 MB: +0.1 % and much slower, because only two leaves are left to work on in parallel | kept, only at `maximum`; for data without distant repeats `--block 16M` is better |
| tables 4 times larger for context mixing (256 MiB) | −0.8 % CSV, −0.5 % JSON, −0.3 % XML and executable, 0 % text | rejected: 4 times the memory per thread, and another format |
| leaf 128 MiB | tar: 11.1 MB, the same as LZMA | available with `--block 128M` |
| 2 MiB pages for the table of the video model | −8 % time on an idle computer, −15…−27 % under load, identical archive | kept |
| constant regions filled directly, fixed 8-byte copy in the generators | 1 GB of zeros: decoding 20 → 1.5 s, compression 37 → 5.5 s; the other generators −12…−18 % time; identical archives | kept |
| table of 2²² instead of 2²⁴, 14 streams at once | −11 % time, +0.24 % size | rejected |

A single thread models video at 0.48 MB/s; with 14 threads at once each runs at about half of that, because of the slow cores and the clock frequency.

## 10. Real text, not generated

The text, JSON, CSV and XML of the first measurements are made by `repacore generate` from 22 words. The 26–43 % gain found there does not carry over to ordinary data, so 7 public files from system packages and Rust crates were measured; none took part in any tuning. PPMd is the one in 7-Zip, with the best order of 6, 8, 12, 16 and 24, extracted and compared with `cmp`.

| File | Original | Best of LZ4, zstd, LZMA, Brotli | PPMd | `normal` | `maximum` | `maximum` against column 3 |
|---|---:|---:|---:|---:|---:|---:|
| `validusage.json` (Vulkan) | 15,613,885 | 352,105 | 312,959 | 390,507 | **261,896** | −25.6 % |
| `vk.xml` (Vulkan) | 3,312,019 | 204,776 | **151,854** | 201,262 | 153,722 | −24.9 % |
| `linux.words` | 4,953,557 | 1,230,328 | 1,567,988 | 1,231,055 | **973,281** | −20.9 % |
| Rust sources, tar | 12,472,594 | 1,499,146 | 1,253,749 | 1,523,203 | **1,228,291** | −18.1 % |
| `oui.txt` | 6,414,512 | 1,029,091 | **844,318** | 1,025,375 | 855,294 | −16.9 % |
| `NamesList.txt` (Unicode) | 2,113,504 | 333,112 | 366,429 | 333,379 | **300,937** | −9.7 % |
| `dlsnetparams.csv` | 2,673,928 | 268,632 | 268,884 | 282,646 | **257,552** | −4.1 % |
| total | 47,553,999 | 4,917,190 | 4,766,181 | 4,987,427 | **4,030,973** | −18.0 % |

- `maximum` stays better than the usual compressors on all 7, but the gain is 4–26 %, not 26–43 %.
- `normal` only just matches them: between 10.9 % larger and 1.7 % smaller. It has no context mixing.
- PPMd is slightly better on `vk.xml` and `oui.txt` (1.2–1.3 %) and on `source.tar` (21,431 against 22,163, 3.3 %), at a much higher speed. The context mixing here stops at order 6 plus the long match.
- paq8, cmix and zpaq are not installed and were not measured. The first two should be expected to do better on text.
