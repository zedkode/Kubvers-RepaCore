# Research log

28 December 2026. The full figures are in `reports/` and `EXPERIMENTS.md`.

1. **Sources.** Patent NL1009908C2 was read in full, with all its figures. A second patent was found, NL1005930C2, which holds the example "2 = 1 − 20". Both describe a hierarchy of memories with references. Neither explains the claimed ratio or gives the width of the codes.
2. **Classic.** Rebuilt with every interpretation written down. It works exactly and wins only on aligned repeats of whole blocks. It makes ordinary MP4 files 0.05–0.08 % larger.
3. **Why MP4 files do not shrink.** The H.264 stream is already arithmetic coded. General compressors gain under 0.1 %, and 0.5 % on the 6 GB recording. Any progress has to undo that coding and redo it exactly.
4. **CABAC recompression.** The first version gave 8.3 %. Measuring the cost per kind of element showed where to work: the quantiser and the signs, which CABAC leaves uncompressed. Result: 9.5–13 % on whole files, including those that took no part in tuning.
5. **Selection.** Three cases where a "clever" method lost to LZMA led to the same rule: always compare the real cost, not the assumed one.
6. **The laboratory.** Automatic search found a 17 % improvement on one image that turned out to be a 7.9 % loss on the validation data. No setting was changed.
7. **GPU.** About 6 times faster at exhaustive period search, slower at hashing. The models that bring the gain are sequential, so compression stays on the CPU.
8. **The independent decoder.** Written from the specification alone, it passed every archive. It exposed one wrong rule in the document.
9. **Safety reviews.** The first found 22 problems, the second two defects in the fixes themselves. None could give other data without an error, but a limit that was too strict refused a correct archive.
10. **Ablation.** Nearly all of the gain comes from four parts: context mixing, the video model, the generators and the transforms. RLE, Huffman, rANS and the grammar added nothing measurable.
11. **Real text.** Checked on 7 public files, the gain of `maximum` over the usual compressors is 4–26 %, less than the 26–43 % on generated text. `normal` only matches them, and PPMd is slightly better in a few cases. Generated data paints too good a picture.

## What remains valid of Sloot's idea

Storing repeated content once is correct, and is used everywhere today under the name of deduplication. What is wrong is the conclusion that references can replace any content. A short reference works only if the data is already at the destination, and then its size has to be counted. Measured here with RepaBase: archives of 1–4 KB for programs of 25–34 MB, but only next to a base of 16.4 MB.
