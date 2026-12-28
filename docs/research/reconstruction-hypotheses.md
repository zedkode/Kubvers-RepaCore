# The interpretations used in RepaCore Classic

Each row fills a gap in the patent. **C** is an interpretation supported by the text, **D** is our own choice.

| # | Gap | Choice | Basis | Type |
|---|---|---|---|---|
| H1 | Memory 30 | The full domain is implicit. If few values occur, a table of them is written and the addresses become shorter | "all possible values" need not be transmitted, because both sides know them | C |
| H2 | The block code | The distinct values of the block, then the index of the value for each of the 256 positions. If that is not shorter, the 256 addresses | the page example: "the possible characters and their positions" | C |
| H3 | The sequence number | The order of first appearance | "volgnummer" | C |
| H4 | The reference | One bit for "the next new number", otherwise one bit and the number in a fixed, minimal width | "only the position of the previously coded value is written" | D |
| H5 | The "calculations" | The parameters of the geometry and the width rules. They are written in the archive | "the calculations are also stored on the carrier" | C |
| H6 | The programme | The list of picture numbers | "the code of the whole programme of pictures" | C |
| H7 | The search | An index on a 64-bit hash, **always** followed by an exact comparison | the "only once" requirement, without loss | D |
| H8 | Edges | Filled with address 0, removed according to the known dimensions | needed for exact reconstruction | D |
| H9 | Binary data | 256 consecutive symbols instead of 16 × 16 | the text includes "text and other data" | C |
| H10 | PCM audio | The sample is the elementary value, on 16, 24 or 32 bits | sound as a stream of values | D |
| H11 | `2 = 1 − 20` | Optional, `--offset-frames`: picture = earlier picture + constant, modulo 2^n | only in NL1005930C2, so it is off by default | C |

## Alphabet and dictionary

An **alphabet** of elementary values (memory 30) can be known in advance: 256 bytes or 2^24 colours. It costs nothing in the archive, but it saves nothing either, because an address is as long as the value.

A **dictionary of blocks** cannot be known in advance. There are 256^256, that is 2^2048, possible blocks of 256 bytes. An address in such a complete dictionary has 2048 bits, exactly as much as the block. A gain appears only if the blocks that really occur are few and repeat, and then they have to be transmitted.
