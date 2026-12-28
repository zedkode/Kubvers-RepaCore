# Results on real MP4 files

All 34 `.mp4` files found on the test machine, between 9,769,939 and 6,022,560,852 bytes: short exports and two long live-stream recordings. They are private, so they are numbered by size here and are not published. The originals were only read; none was being recorded at the time.

**Mode A, exact file:** every archive restores the whole file, byte by byte, container included. Modes that keep only the stream or only the decoded pictures were not used, so no figure here hides a loss.

## File by file

| File | Picture | Encoder | Mbit/s | Original (B) | zstd 19 | Classic | Experimental (B) | Saving | Comp. s | Decomp. s | RAM c/d MB | Integrity |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| video-01.mp4 | 1080×1920, 30 fps | x264 | 7.9 | 9,769,939 | 0.071 % | -0.079 % | 8,620,833 | **11.76 %** | 43 | 29 | 196 / 176 | VERIFIED |
| video-02.mp4 | 1080×1920, 30 fps | x264 | 8.1 | 10,368,712 | 0.086 % | -0.076 % | 9,189,669 | **11.37 %** | 41 | 26 | 197 / 177 | VERIFIED |
| video-03.mp4 | 1080×1920, 30 fps | x264 | 9.7 | 10,858,050 | 0.072 % | -0.082 % | 9,449,346 | **12.97 %** | 46 | 45 | 198 / 177 | VERIFIED |
| video-04.mp4 | 1080×1920, 30 fps | x264 | 8.6 | 10,905,449 | 0.086 % | -0.078 % | 9,599,984 | **11.97 %** | 46 | 38 | 197 / 177 | VERIFIED |
| video-05.mp4 | 1080×1920, 30 fps | x264 | 9.0 | 11,412,305 | 0.083 % | -0.079 % | 10,014,123 | **12.25 %** | 53 | 51 | 200 / 175 | VERIFIED |
| video-06.mp4 | 1080×1920, 30 fps | x264 | 10.7 | 11,709,337 | 0.070 % | -0.082 % | 10,307,020 | **11.98 %** | 46 | 33 | 199 / 181 | VERIFIED |
| video-07.mp4 | 1080×1920, 30 fps | x264 | 9.9 | 12,497,945 | 0.073 % | -0.078 % | 10,997,112 | **12.01 %** | 53 | 51 | 201 / 181 | VERIFIED |
| video-08.mp4 | 1080×1920, 30 fps | x264 | 10.3 | 12,571,274 | 0.069 % | -0.082 % | 11,162,055 | **11.21 %** | 70 | 58 | 202 / 180 | VERIFIED |
| video-09.mp4 | 1080×1920, 30 fps | x264 | 9.9 | 12,586,671 | 0.059 % | -0.078 % | 11,262,906 | **10.52 %** | 54 | 46 | 201 / 182 | VERIFIED |
| video-10.mp4 | 1080×1920, 30 fps | x264 | 10.2 | 12,864,653 | 0.073 % | -0.081 % | 11,389,056 | **11.47 %** | 55 | 60 | 202 / 180 | VERIFIED |
| video-11.mp4 | 1080×1920, 30 fps | x264 | 11.1 | 13,135,003 | 0.072 % | -0.083 % | 11,620,078 | **11.53 %** | 50 | 62 | 203 / 181 | VERIFIED |
| video-12.mp4 | 1080×1920, 30 fps | x264 | 7.3 | 13,222,491 | 0.103 % | -0.075 % | 11,673,653 | **11.71 %** | 50 | 54 | 203 / 178 | VERIFIED |
| video-13.mp4 | 1080×1920, 60 fps | NVENC | 13.6 | 13,311,294 | 0.059 % | -0.069 % | 12,042,973 | **9.53 %** | 45 | 47 | 204 / 183 | VERIFIED |
| video-14.mp4 | 1080×1920, 30 fps | x264 | 9.9 | 13,342,529 | 0.074 % | -0.080 % | 11,932,931 | **10.56 %** | 46 | 58 | 203 / 180 | VERIFIED |
| video-15.mp4 | 1080×1920, 60 fps | NVENC | 8.8 | 13,476,943 | 0.093 % | -0.053 % | 11,999,973 | **10.96 %** | 64 | 62 | 204 / 183 | VERIFIED |
| video-16.mp4 | 1080×1920, 30 fps | x264 | 11.1 | 13,548,390 | 0.067 % | -0.083 % | 11,976,762 | **11.60 %** | 46 | 62 | 203 / 178 | VERIFIED |
| video-17.mp4 | 1080×1920, 30 fps | x264 | 11.3 | 14,249,245 | 0.070 % | -0.083 % | 12,654,411 | **11.19 %** | 50 | 65 | 205 / 180 | VERIFIED |
| video-18.mp4 | 1080×1920, 30 fps | x264 | 11.4 | 14,333,963 | 0.070 % | -0.083 % | 12,740,204 | **11.12 %** | 66 | 59 | 205 / 184 | VERIFIED |
| video-19.mp4 | 1080×1920, 30 fps | x264 | 11.9 | 14,772,703 | 0.061 % | -0.084 % | 13,050,048 | **11.66 %** | 69 | 55 | 206 / 184 | VERIFIED |
| video-20.mp4 | 1080×1920, 60 fps | NVENC | 13.7 | 19,581,773 | 0.058 % | -0.069 % | 17,608,468 | **10.08 %** | 77 | 61 | 364 / 332 | VERIFIED |
| video-21.mp4 | 1080×1920, 30 fps | x264 | 10.5 | 20,288,433 | 0.070 % | -0.081 % | 18,047,438 | **11.05 %** | 50 | 70 | 376 / 336 | VERIFIED |
| video-22.mp4 | 1080×1920, 60 fps | NVENC | 14.2 | 20,874,242 | 0.056 % | -0.069 % | 18,710,401 | **10.37 %** | 68 | 79 | 368 / 332 | VERIFIED |
| video-23.mp4 | 1080×1920, 60 fps | NVENC | 12.2 | 21,039,828 | 0.072 % | -0.065 % | 18,946,300 | **9.95 %** | 67 | 66 | 376 / 337 | VERIFIED |
| video-24.mp4 | 1080×1920, 60 fps | NVENC | 12.9 | 21,709,210 | 0.060 % | -0.067 % | 19,520,443 | **10.08 %** | 85 | 54 | 378 / 340 | VERIFIED |
| video-25.mp4 | 1080×1920, 60 fps | NVENC | 13.7 | 21,709,322 | 0.057 % | -0.068 % | 19,518,307 | **10.09 %** | 76 | 63 | 367 / 336 | VERIFIED |
| video-26.mp4 | 1080×1920, 60 fps | NVENC | 13.9 | 24,460,005 | 0.057 % | -0.069 % | 21,919,603 | **10.39 %** | 66 | 54 | 384 / 346 | VERIFIED |
| video-27.mp4 | 1080×1920, 30 fps | x264 | 10.7 | 30,361,728 | 0.068 % | -0.081 % | 27,043,743 | **10.93 %** | 67 | 62 | 403 / 352 | VERIFIED |
| video-28.mp4 | 1080×1920, 30 fps | x264 | 10.4 | 30,513,694 | 0.069 % | -0.079 % | 26,939,824 | **11.71 %** | 58 | 87 | 401 / 361 | VERIFIED |
| video-29.mp4 | 1080×1920, 60 fps | NVENC | 13.7 | 31,261,698 | 0.058 % | -0.069 % | 27,854,671 | **10.90 %** | 64 | 72 | 401 / 367 | VERIFIED |
| video-30.mp4 | 1080×1920, 60 fps | NVENC | 13.6 | 32,714,528 | 0.058 % | -0.068 % | 29,485,313 | **9.87 %** | 57 | 74 | 406 / 370 | VERIFIED |
| video-31.mp4 | 1080×1920, 60 fps | NVENC | 13.8 | 33,209,578 | 0.057 % | -0.069 % | 30,040,931 | **9.54 %** | 73 | 49 | 409 / 366 | VERIFIED |
| video-32.mp4 | 1080×1920, 60 fps | NVENC | 13.9 | 38,300,104 | 0.056 % | -0.069 % | 34,473,821 | **9.99 %** | 82 | 55 | 413 / 360 | VERIFIED |
| video-33.mp4 | 1920×1080, 60 fps | OBS | 6.5 | 1,982,036,895 | 0.082 % | – | 1,740,051,696 | **12.21 %** | 829 | 1028 | 4481 / 4716 | VERIFIED |
| video-34.mp4 | 1280×720, 30 fps | OBS | 2.0 | 6,022,560,852 | 0.500 % | – | 5,267,632,070 | **12.54 %** | 2444 | 2410 | 7751 / 8285 | VERIFIED |

Experimental saves between 9.53 % and 12.97 %, median 11.16 %. All files are H.264 High with CABAC and AAC sound.

Classic was measured on the two long recordings for the baseline: −0.082 % (a larger file) on the 2 GB one and 0.268 % on the 6 GB one. See `classic-baseline.md`.

The model was tuned only on one fragment each of `video-01.mp4` and `video-33.mp4`. Only the table size (a gain of 0.1–0.2 points) was also checked on `video-29.mp4`. The other files are validation.

## Every method, on the 32 files under 1 GB

| Method | Original (B) | Total (B) | Saving | Compress MB/s | Decompress MB/s |
|---|---:|---:|---:|---:|---:|
| raw | 584,961,039 | 584,961,039 | 0.000 % | 1626.23 | 976.25 |
| lz4 | 584,961,039 | 584,961,424 | -0.000 % | 1279.75 | 782.02 |
| zstd:19 | 584,961,039 | 584,573,737 | 0.066 % | 5.04 | 593.56 |
| lzma:9 | 584,961,039 | 584,616,564 | 0.059 % | 3.52 | 538.05 |
| brotli:11 | 584,961,039 | 584,914,694 | 0.008 % | 0.80 | 633.05 |
| classic | 584,961,039 | 585,394,186 | -0.074 % | 49.53 | 166.54 |
| experimental:normal | 584,961,039 | 521,792,400 | 10.799 % | 0.31 | 0.32 |

## Where the gain comes from

| Part | Original (B) | Archived (B) | Saving |
|---|---:|---:|---:|
| Video regions, recompressed with the CABAC model | 8,576,697,941 | 7,525,995,297 | 12.25 % |
| The rest: MP4 tables, data that is not video, graph, header | 12,860,845 | 3,480,869 | 72.93 % |

The AAC sound sits inside the video regions, between pictures, and stays practically untouched.

## Times of three runs

| File | Method | Total (B) | Saving | Comp. s (median ± range) | MB/s | Decomp. s | MB/s | Integrity |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| video-01.mp4 | classic | 9,777,660 | -0.079 % | 0.20 ± 0.01 | 48.02 | 0.07 | 145.00 | VERIFIED |
| video-01.mp4 | experimental:fast | 9,763,053 | 0.070 % | 0.54 ± 0.01 | 18.23 | 0.03 | 327.20 | VERIFIED |
| video-01.mp4 | experimental:maximum | 8,617,243 | 11.798 % | 21.45 ± 0.12 | 0.46 | 19.71 | 0.50 | VERIFIED |
| video-01.mp4 | experimental:normal | 8,620,833 | 11.762 % | 20.76 ± 0.12 | 0.47 | 19.46 | 0.50 | VERIFIED |
| video-01.mp4 | lzma:9 | 9,763,012 | 0.071 % | 2.34 ± 0.01 | 4.17 | 0.02 | – | VERIFIED |
| video-01.mp4 | zstd:19 | 9,762,982 | 0.071 % | 1.55 ± 0.06 | 6.32 | 0.02 | – | VERIFIED |
| video-02.mp4 | classic | 10,376,595 | -0.076 % | 0.22 ± 0.00 | 47.51 | 0.06 | 165.11 | VERIFIED |
| video-02.mp4 | experimental:fast | 10,361,182 | 0.073 % | 0.54 ± 0.02 | 19.09 | 0.03 | 330.59 | VERIFIED |
| video-02.mp4 | experimental:maximum | 9,185,994 | 11.407 % | 22.30 ± 0.04 | 0.47 | 20.46 | 0.51 | VERIFIED |
| video-02.mp4 | experimental:normal | 9,189,669 | 11.371 % | 21.59 ± 0.07 | 0.48 | 20.24 | 0.51 | VERIFIED |
| video-02.mp4 | lzma:9 | 10,361,264 | 0.072 % | 2.52 ± 0.02 | 4.12 | 0.02 | 495.46 | VERIFIED |
| video-02.mp4 | zstd:19 | 10,359,748 | 0.086 % | 1.66 ± 0.05 | 6.26 | 0.02 | – | VERIFIED |
| video-03.mp4 | classic | 10,866,991 | -0.082 % | 0.23 ± 0.02 | 47.81 | 0.07 | 155.44 | VERIFIED |
| video-03.mp4 | experimental:fast | 10,851,672 | 0.059 % | 0.56 ± 0.01 | 19.46 | 0.04 | 261.67 | VERIFIED |
| video-03.mp4 | experimental:maximum | 9,448,274 | 12.984 % | 24.31 ± 0.05 | 0.45 | 22.41 | 0.48 | VERIFIED |
| video-03.mp4 | experimental:normal | 9,449,346 | 12.974 % | 23.65 ± 0.82 | 0.46 | 22.09 | 0.49 | VERIFIED |
| video-03.mp4 | lzma:9 | 10,851,984 | 0.056 % | 2.64 ± 0.02 | 4.12 | 0.02 | 493.04 | VERIFIED |
| video-03.mp4 | zstd:19 | 10,850,195 | 0.072 % | 1.82 ± 0.05 | 5.96 | 0.02 | – | VERIFIED |
| video-04.mp4 | classic | 10,913,974 | -0.078 % | 0.23 ± 0.00 | 47.80 | 0.08 | 145.29 | VERIFIED |
| video-04.mp4 | experimental:fast | 10,897,569 | 0.072 % | 0.55 ± 0.01 | 19.82 | 0.04 | 263.89 | VERIFIED |
| video-04.mp4 | experimental:maximum | 9,595,426 | 12.013 % | 23.85 ± 0.18 | 0.46 | 21.80 | 0.50 | VERIFIED |
| video-04.mp4 | experimental:normal | 9,599,984 | 11.971 % | 23.16 ± 0.14 | 0.47 | 21.67 | 0.50 | VERIFIED |
| video-04.mp4 | lzma:9 | 10,898,288 | 0.066 % | 2.67 ± 0.03 | 4.08 | 0.02 | – | VERIFIED |
| video-04.mp4 | zstd:19 | 10,896,122 | 0.086 % | 1.80 ± 0.06 | 6.06 | 0.02 | 511.32 | VERIFIED |

