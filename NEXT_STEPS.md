# Next steps

In order of expected gain for the files measured here.

1. **AAC.** Sound is 1.3–2.6 % of the exports and 2–6 % of the long recordings, and stays untouched. Even if recoding the Huffman symbols removed 15 % of it (an assumption, not measured), the gain would not exceed 1 % of the file.
2. **A richer CABAC model.** Predicting the block from the previous picture with motion compensation would help the coefficients, which are the largest part. It needs partial decoding of the picture and would be several times slower.
3. **HEVC and AV1.** The same idea with other syntaxes. Worth it only if such recordings appear.
4. **A shared initial state for video segments.** It would recover the roughly 17 KB lost on every segment and allow small segments, so more parallelism.
5. **Longer contexts for text.** Context mixing uses orders 0–6 and one long match. PPMd of order 16–24 is slightly ahead on XML and on lists. This changes the format, so it needs a new codec, not a change to the current one.
6. **Deletion in RepaBase** (garbage collection), if the base comes into long-term use.
7. **Random access** at leaf level: the format allows it, only the command is missing.

## Investigated, not implemented

There is no code for these, so that no empty modules are left behind.

| Idea | Why not |
|---|---|
| PPM | replaced by context mixing, which combines the same orders. PPMd from 7-Zip is still 1–3 % smaller on 3 of 10 text files, so contexts of order 8–24 are worth trying |
| BWT | below context mixing on text; faster, but text speed is not the problem here |
| Elias–Fano, wavelet matrices, succinct structures | useful for searching in compressed data. The graph already takes between tens of bytes and a few KB |
| Symbolic regression | the search space is unbounded; the current generator families cover the computed data met so far |
| Local neural prediction | a useful model has megabytes, and its cost is added to the archive; on files of tens of MB it never pays off |
| Kolmogorov approximations, MDL, AIT | the principle is used: the description with the smallest total cost is kept. A general search for programs is not computable |

Implemented from the same list: context mixing, bit planes, reversible integer transforms, selection by total cost (MDL).
