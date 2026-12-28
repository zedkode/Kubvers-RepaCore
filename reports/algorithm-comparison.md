# Algorithm comparison

Sizes in bytes, everything included. The smallest result of each row is in bold. Times and runs per file are in `benchmarks.md`. "Synthetic" means made by `repacore generate`; the synthetic text, JSON, CSV and XML have a small vocabulary, so they compress better than ordinary data. The `real-*` files are public data from system packages and sources of Rust crates. The comparison with PPMd is in `EXPERIMENTS.md`, section 10.

| File | Kind | Original | LZ4 | zstd 19 | LZMA 9 | Brotli 11 * | Classic | Exp. fast | Exp. normal | Exp. maximum |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| text-1.bin | synthetic | 1 | 16 | 10 | 60 | **5** | 190 | 117 | 115 | 115 |
| text-1K.bin | synthetic | 1,024 | 538 | 301 | 380 | **291** | 833 | 424 | 422 | 397 |
| source.tar | real | 122,880 | 44,459 | 25,790 | 25,516 | 24,262 | 88,281 | 25,936 | 25,604 | **22,163** |
| frame.jpg | real | 151,945 | 147,738 | 143,569 | 143,504 | 141,359 | 151,839 | 143,706 | 143,782 | **140,692** |
| executable.bin | real | 421,040 | 273,106 | 176,708 | 168,384 | 168,501 | 387,242 | 178,761 | 168,939 | **159,589** |
| frame.png | real | 758,189 | 758,204 | 756,627 | 757,440 | 755,322 | 759,151 | 756,756 | 756,754 | **752,124** |
| text-1M.bin | synthetic | 1,048,576 | 426,278 | 124,405 | 124,884 | 127,868 | 656,584 | 124,527 | 124,525 | **85,799** |
| audio.wav | real | 1,920,078 | 1,920,093 | 1,602,647 | 1,480,544 | 1,361,442 | 1,852,698 | 1,244,160 | 1,244,159 | **1,187,746** |
| real-NamesList.txt | real | 2,113,504 | 777,823 | 380,582 | 333,112 | 343,151 | 1,884,710 | 380,150 | 333,379 | **300,937** |
| real-dlsnetparams.csv | real | 2,673,928 | 595,917 | 279,576 | 279,076 | 268,632 | 509,460 | 278,950 | 282,646 | **257,552** |
| archive.zip | real | 2,850,055 | 2,850,070 | 2,850,127 | 2,850,260 | **2,850,063** | 2,853,080 | 2,850,184 | 2,850,183 | 2,850,183 |
| real-vk.xml | real | 3,312,019 | 550,322 | 211,087 | 220,408 | 204,776 | 2,853,063 | 211,253 | 201,262 | **153,722** |
| real-words.txt | real | 4,953,557 | 2,673,609 | 1,289,944 | 1,230,328 | 1,252,756 | 3,461,854 | 1,291,670 | 1,231,055 | **973,281** |
| frame.bmp | real | 6,220,854 | 1,562,042 | 938,030 | 841,828 | 868,837 | 1,722,366 | 601,080 | 617,334 | **531,049** |
| video-976x640-gray.raw | real | 6,246,400 | 2,012,658 | 582,229 | 522,188 | 546,757 | 2,463,908 | 656,929 | 518,659 | **467,732** |
| real-oui.txt | real | 6,414,512 | 2,611,755 | 1,093,703 | 1,045,320 | 1,029,091 | 6,099,848 | 1,159,758 | 1,025,375 | **855,294** |
| bit-periodic.bin | synthetic | 10,485,760 | 41,214 | 902 | 1,676 | **39** | 2,683 | 134 | 132 | 132 |
| counter32.bin | synthetic | 10,485,760 | 10,485,783 | 2,151,656 | 647,260 | 6,735,625 | 10,496,239 | 125 | **123** | **123** |
| csv.bin | synthetic | 10,485,760 | 3,618,738 | 2,020,357 | 1,724,204 | 1,896,921 | 7,527,860 | 2,072,737 | 1,747,780 | **1,110,684** |
| json.bin | synthetic | 10,485,760 | 2,624,830 | 1,067,980 | 966,836 | 1,019,989 | 7,756,054 | 1,067,138 | 975,384 | **605,785** |
| lcg64.bin | synthetic | 10,485,760 | 10,485,783 | 10,486,009 | 10,327,024 | 10,485,780 | 10,496,239 | 150 | **148** | **148** |
| ones.bin | synthetic | 10,485,760 | 41,179 | 337 | 1,660 | **14** | 184 | 125 | 123 | 123 |
| periodic.bin | synthetic | 10,485,760 | 41,289 | 928 | 1,700 | **50** | 8,694 | 158 | 156 | 156 |
| quadratic.bin | synthetic | 10,485,760 | 10,485,783 | 9,721,957 | 5,360,176 | 4,825,331 | 10,496,239 | 126 | **124** | **124** |
| random.bin | synthetic | 10,485,760 | 10,485,783 | 10,486,009 | 10,486,344 | **10,485,780** | 10,496,239 | 10,485,958 | 10,485,922 | 10,485,887 |
| splitmix64.bin | synthetic | 10,485,760 | 10,485,783 | 10,486,009 | 10,486,344 | 10,485,780 | 10,496,239 | 136 | **134** | **134** |
| text.bin | synthetic | 10,485,760 | 4,267,823 | 1,163,346 | 1,167,684 | 1,204,919 | 6,564,116 | 1,194,579 | 1,178,568 | **856,286** |
| video.bin | synthetic | 10,485,760 | 57,430 | 3,561 | 4,448 | 1,388 | 430,252 | 1,541 | 1,441 | **274** |
| xml.bin | synthetic | 10,485,760 | 1,808,065 | 742,829 | 666,860 | 700,890 | 7,594,818 | 734,220 | 625,796 | **380,952** |
| xorshift64.bin | synthetic | 10,485,760 | 10,485,783 | 10,486,009 | 10,486,344 | 10,485,780 | 10,496,239 | 642 | **640** | **640** |
| zeros.bin | synthetic | 10,485,760 | 41,179 | 337 | 1,660 | **14** | 184 | 124 | 122 | 122 |
| real-rust-sources.tar | real | 12,472,594 | 3,647,495 | 1,528,840 | 1,516,812 | 1,499,146 | 10,687,932 | 1,596,033 | 1,523,203 | **1,228,291** |
| real-validusage.json | real | 15,613,885 | 2,064,385 | 379,790 | 395,720 | 352,105 | 13,283,504 | 435,477 | 390,507 | **261,896** |
| executable-rust.bin | real | 25,441,360 | 10,477,229 | 5,148,504 | 4,668,864 | 4,804,630 | 22,241,315 | 5,077,196 | **4,617,425** | 4,651,716 |
| json-100M.bin | synthetic | 104,857,600 | 25,888,394 | 10,327,537 | 9,078,176 | 12,355,865 | 77,563,068 | 10,446,239 | 9,547,793 | **5,842,217** |
| json-1G.bin | synthetic | 1,073,741,824 | – | 101,776,091 | 90,123,080 | – | 794,176,683 | 104,861,045 | 96,390,281 | **57,674,923** |
| zeros-1G.bin | synthetic | 1,073,741,824 | 4,214,795 | 32,785 | 156,316 | – | 390 | 125 | **123** | **123** |

\* Brotli 9 for the 100 MB file, where quality 11 would have taken too long.

Experimental is the smallest on 29 of 37 files. It is not on: text-1.bin (115 against 5); text-1K.bin (397 against 291); archive.zip (2,850,183 against 2,850,063); bit-periodic.bin (132 against 39); ones.bin (123 against 14); periodic.bin (156 against 50); random.bin (10,485,887 against 10,485,780); zeros.bin (122 against 14).

Why it loses there: the KRC container has a 64-byte header, a checksum per section and a SHA-256, so at least 96 bytes. On constant, very short or incompressible files that decides. Brotli also has a dictionary of words built into the program, which helps on very short texts.

## Speed, on the files from 100 KB to 100 MB

| Method | Files | Total saving | Compress MB/s | Decompress MB/s |
|---|---:|---:|---:|---:|
| raw | 32 | 0.00 % | 1300.19 | 633.03 |
| lz4 | 32 | 56.46 % | 426.89 | 456.23 |
| zstd:19 | 32 | 69.47 % | 2.88 | 349.93 |
| lzma:9 | 32 | 72.43 % | 3.32 | 110.86 |
| brotli:11 | 32 | 70.03 % | 0.57 | 206.47 |
| classic | 32 | 34.08 % | 48.10 | 131.89 |
| experimental:fast | 32 | 86.97 % | 6.47 | 175.00 |
| experimental:normal | 32 | 87.57 % | 2.08 | 155.78 |
| experimental:maximum | 32 | 88.67 % | 0.46 | 3.69 |

The total saving is dominated by the synthetic files that the generators reduce to about 130 bytes. For an ordinary file, look at its row in the table above.

What each algorithm contributes is measured in `EXPERIMENTS.md`, section 7.
