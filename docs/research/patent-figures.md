# The figures of NL1009908C2

Read directly from the scanned PDF, pages 9 and 10.

## Fig. 1: the general scheme

D enters block **1** (the memory for decoding the data key), connected both ways to **3** (the memory for coding the characters), and **3** to **4** (the memory for coding the data key). Block **2** (the programme key, with a double border) is connected to **1**. A wide bent arrow connects **2** and **4** both ways. The output leaves from **4**.

**C.** The double arrow between 2 and 4 shows that the calculation "programmes" also take part in decoding. They are part of the information needed, so we count them in the size of the archive.

## Fig. 2: a block B

A grid of 16 × 16 pixels P. Different hatching shows different values. The upper half shows letters that look like "ERS", and below them are uniform horizontal bands. **C.** Probably the initials of Sloot's company, Electronica Reparatie Service.

**C.** The figure shows a block with few distinct values, exactly the case where the "values + positions" representation wins. On blocks from real footage this condition is rare.

## Fig. 3: the preferred embodiment

Above: 30, then 32, 34, 36, 38, 40, chained both ways. Below them decoders 31, 33, 35, 37, 39, each connected to its memory and to a common bus. The bus leads to **41** (coding) and **44** (decoding). **41** writes through **43** on carrier **42**, and **43** feeds **44**, from which D' comes out.

| Element | In the code |
|---|---|
| 30 | `Alphabet` |
| 31, 32 | `Source::load`, `Alphabet::address` |
| 33, 34 | `put_block`, `first_at` |
| 35, 36 | `strips: SeqStore` |
| 37, 38 | `frames: SeqStore` |
| 39, 40 | section `PROGRAM` |
| 41 | `KeyIndex::intern`, `put_ref` |
| 42, 43 | `krc::Writer`, `krc::Archive`, `io::AtomicFile` |
| 44 | `decode.rs` |
