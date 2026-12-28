# Patent NL1009908C2

"Werkwijze en inrichting voor het opslaan van gegevens" (Method and device for storing data). Inventor and holder Romke Jan Bernhard Sloot. Filed 20 August 1998, granted 1 May 2000, lapsed 1 March 2005 because the fee was not paid.

Labels: **A** confirmed in the patent, **B** historical document, **C** technical interpretation, **D** our own hypothesis, **E** missing.

## What it describes, in short

**A.** Data has a countable number of possible values. All possible values stand in a reference memory. The stream is cut into parts of fixed size. Each part gets a value composed of the values of its elements and their positions, plus a sequence number. A value that has already been coded is not written again. Only its position is written.

**C.** In today's terms this is exact hierarchical deduplication with blocks of fixed size. It describes no entropy coding, no prediction and no loss of information.

## The coding flow

| Step | Element | Description (A) |
|---|---|---|
| 1 | Memory 30 | All possible pixel values: 256, 2560 or 102,400 |
| 2 | Decoder 31, memory 32 | Each pixel is compared with memory 30 |
| 3 | Decoder 33, memory 34 | After 256 pixels the block code is generated |
| 4 | Decoder 35, memory 36 | The value of the strip of 64 blocks |
| 5 | Decoder 37, memory 38 | The value of the picture |
| 6 | Decoder 39, memory 40 | The code of the whole programme |
| 7 | Processor 41 | Connected to outputs 31, 33, 35, 37, 39. Makes sure blocks, lines and pictures are written only once |
| 8 | Carrier 42, device 43 | Receives the final code **and the calculations developed by the processor** |

Decoding (processor 44) loads these calculations into decoders 39, 37, 35, 33 and 31. The result D' is "equal to stream D". So the patent demands exact reconstruction.

## The examples in the patent

- **Text (Fig. 1).** The book is divided into pages. The page code holds the possible characters and their positions. Repeated characters get a short code. The pages give the code of the document, which fits on a chip card.
- **Picture (Fig. 2).** 640 lines of 976 pixels, blocks of 16 × 16.
- **Sound.** All tones of 1–30,000 Hz in a memory, then the recorded sounds in sequence.
- **Video (Fig. 3).** The hierarchy pixel, block, strip, picture, programme. Sound is synchronised in the same stream.

## The claimed compression ratio

**A.** The only figure in the patent is "about 1/8 or less" of the capacity of normal storage. It gives no test data. **B.** The 1 KB key per film appears only in later accounts (I1, I3, I5).

## The geometric inconsistency

**A.** The text says 976 pixels, blocks of 16 and 64 blocks per strip. But 976 / 16 = **61**, and 64 × 16 = **1024**. Vertically, 640 / 16 = 40 is correct. The Dutch original has the same figures, so this is not a translation error.

**C.** RepaCore Classic offers both variants: 61 blocks without padding, and 64 blocks with 48 columns of reversible padding. The test `patent_picture_in_both_geometries` checks them.

## The earlier patent, NL1005930C2

**A.** It describes the hierarchy pixel, line, picture, for 625 lines. It adds a rule that NL1009908C2 does not have: if picture 2 is picture 1 with its intensity changed uniformly, its code can be `2 = 1 − 20`.

**A.** The numerical example has an inconsistency in the original scan too. Scheme 2 holds 900 and 950 where 10 − 20 and 15 − 20 would give 990 and 995 modulo 1000. The other 14 values are correct. **C.** Probably a drafting error.

Fig. 2 of that patent also gives sizes: pixel/line memory 2 Kb, line memory 4 Mb flash, picture memory 4 Mb, external storage "c.a. 128 Kb".
