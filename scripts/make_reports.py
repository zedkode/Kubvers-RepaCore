#!/usr/bin/env python3
"""Builds the final reports in reports/ from measured rows only.

usage: make_reports.py ROWS.jsonl... (later files replace rows of earlier ones)
Rows come from `repacore benchmark --json`; reports/work/final/probe.json from ffprobe.
"""
import csv
import json
import os
import statistics
import sys

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "reports")
EXP = ["experimental:fast", "experimental:normal", "experimental:maximum"]


def num(n):
    return f"{n:,}"


def dec(x, n=2):
    return f"{x:.{n}f}"


def saving(r, n=2):
    return "–" if not r["original"] else dec(100 - 100 * r["total"] / r["original"], n) + " %"


def speed(r, key):
    return dec(r["original"] / 1e6 / r[key], 2) if r[key] > 0.02 and r["original"] > 1e5 else "–"


def good(r):
    return r["identical"] and r["sha256_ok"]


def state(r):
    return "VERIFIED" if good(r) else "**FAILED** " + r["note"]


def table(head, rows, left=1):
    s = "| " + " | ".join(head) + " |\n|" + "---|" * left + "---:|" * (len(head) - left) + "\n"
    return s + "".join("| " + " | ".join(map(str, r)) + " |\n" for r in rows)


def write(name, text):
    with open(os.path.join(OUT, name), "w") as f:
        f.write(text)


def main():
    rows = {}
    for path in sys.argv[1:]:
        for line in open(path):
            r = json.loads(line)
            rows[r["kind"], r["file"], r["original"], r["method"]] = r
    rows = list(rows.values())
    # The videos are private: the reports number them by size instead of giving their titles.
    sizes = sorted({r["original"] for r in rows if r["kind"] == "mp4"})
    for r in rows:
        if r["kind"].startswith("mp4"):
            r["file"] = f"video-{sizes.index(r['original']) + 1:02}.mp4"
    kinds = {}
    for r in rows:
        kinds.setdefault(r["kind"], []).append(r)
    rows.sort(key=lambda r: (r["kind"], r["original"], r["file"], r["method"]))

    with open(os.path.join(OUT, "benchmarks.json"), "w") as f:
        json.dump(rows, f, ensure_ascii=False, indent=1)
    keys = [k for k in rows[0] if k != "parts"]
    with open(os.path.join(OUT, "benchmarks.csv"), "w", newline="") as f:
        w = csv.DictWriter(f, keys, extrasaction="ignore", lineterminator="\n")
        w.writeheader()
        w.writerows(rows)

    head = ["File", "Method", "Original (B)", "Total needed (B)", "Ratio", "Saving", "Comp. s", "± s", "MB/s",
            "Decomp. s", "MB/s", "CPU c/d", "RAM c/d MB", "Runs", "Integrity"]
    full = []
    for r in rows:
        full.append([r["file"], r["method"], num(r["original"]), num(r["total"]),
                     dec(r["original"] / r["total"], 3) if r["original"] else "–", saving(r, 3),
                     dec(r["compress_s"]), dec(r["compress_spread_s"]), speed(r, "compress_s"),
                     dec(r["decompress_s"]), speed(r, "decompress_s"),
                     f"{dec(r['compress_cpu'], 1)} / {dec(r['decompress_cpu'], 1)}",
                     f"{r['compress_rss'] // 10**6} / {r['decompress_rss'] // 10**6}", r["repeats"], state(r)])
    write("benchmarks.md", f"""# All measurements

{len(rows)} rows, {sum(map(good, rows))} VERIFIED and {sum(not good(r) for r in rows)} FAILED. The same content is in `benchmarks.json` and `benchmarks.csv`.

- "Total needed" is everything the decoder needs: the whole archive with its header, graph and metadata. No method here uses an external base; RepaBase is measured separately in `EXPERIMENTS.md`.
- Every compression and every decompression runs in its own process. The decoder writes to a pipe and is never given the path of the original; its output is compared byte by byte and by SHA-256.
- Time is the median of the runs, and "±" is the difference between the slowest and the fastest. Verification is not part of the time.
- RAM is peak resident memory and includes the mapped file, which the system can release.
- No method used the GPU, so VRAM is 0.
- Several measurements ran at the same time, at low priority, on a laptop that other programs were using too. **Sizes are exact; speeds are indicative.** The `mp4-3x` rows are the cleanest.
- `ablation*` shows what is lost when one algorithm is switched off: `experimental:maximum:cm` means "without cm".

""" + "".join(f"## {k}\n\n" + table(head, [f for f, r in zip(full, rows) if r["kind"] == k], 2) + "\n"
              for k in sorted(kinds)))

    # Synthetic and ordinary files: every method in one line.
    real = {"executable.bin", "executable-rust.bin", "source.tar", "archive.zip", "frame.bmp", "frame.png", "frame.jpg",
            "audio.wav", "video-976x640-gray.raw"}
    corpus = {}
    for r in kinds.get("corpus", []):
        corpus.setdefault((r["original"], r["file"]), {})[r["method"]] = r
    lines, wins, losses = [], [], []
    for (size, name), m in sorted(corpus.items()):
        cells = [m[x]["total"] if x in m else None for x in ["lz4", "zstd:19", "lzma:9", "brotli:11", "classic"] + EXP]
        if cells[3] is None and "brotli:9" in m:
            cells[3] = m["brotli:9"]["total"]
        known = [c for c in cells if c is not None]
        others = [c for c in cells[:5] if c is not None]
        ours = [c for c in cells[5:] if c is not None]
        if ours and others:
            (wins if min(ours) < min(others) else losses).append((name, size, min(ours), min(others)))
        lines.append([name, "real" if name in real or name.startswith("real-") else "synthetic", num(size)]
                     + ["–" if c is None else f"**{num(c)}**" if c == min(known) else num(c) for c in cells])
    share = lambda m: [r for r in kinds.get("corpus", []) if r["method"] == m]
    names = {r["file"] for r in share("experimental:maximum")}
    names &= {r["file"] for r in share("zstd:19")}
    speeds = []
    for m in ["raw", "lz4", "zstd:19", "lzma:9", "brotli:11", "classic"] + EXP:
        rs = [r for r in share(m) if r["file"] in names and 10**5 < r["original"] < 10**8]
        if rs:
            o = sum(r["original"] for r in rs)
            speeds.append([m, len(rs), saving({"original": o, "total": sum(r["total"] for r in rs)}),
                           dec(o / 1e6 / sum(r["compress_s"] for r in rs)), dec(o / 1e6 / sum(r["decompress_s"] for r in rs))])
    write("algorithm-comparison.md", f"""# Algorithm comparison

Sizes in bytes, everything included. The smallest result of each row is in bold. Times and runs per file are in `benchmarks.md`. "Synthetic" means made by `repacore generate`; the synthetic text, JSON, CSV and XML have a small vocabulary, so they compress better than ordinary data. The `real-*` files are public data from system packages and sources of Rust crates. The comparison with PPMd is in `EXPERIMENTS.md`, section 10.

{table(["File", "Kind", "Original", "LZ4", "zstd 19", "LZMA 9", "Brotli 11 *", "Classic", "Exp. fast", "Exp. normal", "Exp. maximum"], lines, 2)}
\\* Brotli 9 for the 100 MB file, where quality 11 would have taken too long.

Experimental is the smallest on {len(wins)} of {len(wins) + len(losses)} files. It is not on: {"; ".join(f"{n} ({num(a)} against {num(b)})" for n, _, a, b in losses)}.

Why it loses there: the KRC container has a 64-byte header, a checksum per section and a SHA-256, so at least 96 bytes. On constant, very short or incompressible files that decides. Brotli also has a dictionary of words built into the program, which helps on very short texts.

## Speed, on the files from 100 KB to 100 MB

{table(["Method", "Files", "Total saving", "Compress MB/s", "Decompress MB/s"], speeds)}
The total saving is dominated by the synthetic files that the generators reduce to about 130 bytes. For an ordinary file, look at its row in the table above.

What each algorithm contributes is measured in `EXPERIMENTS.md`, section 7.
""")

    # Real videos.
    probe = {p["size"]: p for p in json.load(open(os.path.join(OUT, "work/final/probe.json")))}
    mp4 = {}
    for r in kinds.get("mp4", []):
        mp4.setdefault((r["original"], r["file"]), {})[r["method"]] = r
    lines, gains = [], []
    small, video, other = {}, [0, 0], [0, 0]
    for key, m in sorted(mp4.items()):
        e = m.get("experimental:normal")
        if not e:
            continue
        p = probe[key[0]]
        v = e["parts"].get("Video", [0, 0, 0])
        video[0] += v[1]; video[1] += v[2]
        other[0] += key[0] - v[1]; other[1] += e["total"] - v[2]
        gains.append(100 - 100 * e["total"] / key[0])
        for n, r in m.items():
            if key[0] < 10**9:
                a = small.setdefault(n, [0, 0, 0.0, 0.0, 0])
                for i, x in enumerate([r["original"], r["total"], r["compress_s"], r["decompress_s"], 1]):
                    a[i] += x
        lines.append([key[1], f"{p['w']}×{p['h']}, {dec(p['fps'], 0)} fps", "NVENC" if "nvenc" in (p["enc"] or "") else
                      "x264" if "x264" in (p["enc"] or "") else "OBS", f"{dec(p['vkbps'] / 1000, 1)}", num(key[0]),
                      saving(m["zstd:19"], 3) if "zstd:19" in m else "–", saving(m["classic"], 3) if "classic" in m else "–",
                      num(e["total"]), "**" + saving(e) + "**", dec(e["compress_s"], 0), dec(e["decompress_s"], 0),
                      f"{e['compress_rss'] // 10**6} / {e['decompress_rss'] // 10**6}", state(e)])
    quiet = [[r["file"], r["method"], num(r["total"]), saving(r, 3), f"{dec(r['compress_s'])} ± {dec(r['compress_spread_s'])}",
              speed(r, "compress_s"), dec(r["decompress_s"]), speed(r, "decompress_s"), state(r)]
             for r in sorted(kinds.get("mp4-3x", []), key=lambda r: (r["original"], r["method"]))]
    order = ["raw", "lz4", "zstd:19", "lzma:9", "brotli:11", "classic", "experimental:normal"]
    write("mp4-results.md", f"""# Results on real MP4 files

All {len(lines)} `.mp4` files found on the test machine, between {num(min(k[0] for k in mp4))} and {num(max(k[0] for k in mp4))} bytes: short exports and two long live-stream recordings. They are private, so they are numbered by size here and are not published. The originals were only read; none was being recorded at the time.

**Mode A, exact file:** every archive restores the whole file, byte by byte, container included. Modes that keep only the stream or only the decoded pictures were not used, so no figure here hides a loss.

## File by file

{table(["File", "Picture", "Encoder", "Mbit/s", "Original (B)", "zstd 19", "Classic", "Experimental (B)", "Saving", "Comp. s", "Decomp. s", "RAM c/d MB", "Integrity"], lines, 3)}
Experimental saves between {dec(min(gains))} % and {dec(max(gains))} %, median {dec(statistics.median(gains))} %. All files are H.264 High with CABAC and AAC sound.

Classic was measured on the two long recordings for the baseline: −0.082 % (a larger file) on the 2 GB one and 0.268 % on the 6 GB one. See `classic-baseline.md`.

The model was tuned only on one fragment each of `video-01.mp4` and `video-33.mp4`. Only the table size (a gain of 0.1–0.2 points) was also checked on `video-29.mp4`. The other files are validation.

## Every method, on the {small.get("raw", [0] * 5)[4]} files under 1 GB

{table(["Method", "Original (B)", "Total (B)", "Saving", "Compress MB/s", "Decompress MB/s"],
       [[n, num(a[0]), num(a[1]), dec(100 - 100 * a[1] / a[0], 3) + " %", dec(a[0] / 1e6 / a[2]), dec(a[0] / 1e6 / a[3])]
        for n, a in sorted(small.items(), key=lambda x: order.index(x[0]) if x[0] in order else 99)])}
## Where the gain comes from

| Part | Original (B) | Archived (B) | Saving |
|---|---:|---:|---:|
| Video regions, recompressed with the CABAC model | {num(video[0])} | {num(video[1])} | {dec(100 - 100 * video[1] / max(1, video[0]))} % |
| The rest: MP4 tables, data that is not video, graph, header | {num(other[0])} | {num(other[1])} | {dec(100 - 100 * other[1] / max(1, other[0]))} % |

The AAC sound sits inside the video regions, between pictures, and stays practically untouched.

## Times of three runs

{table(["File", "Method", "Total (B)", "Saving", "Comp. s (median ± range)", "MB/s", "Decomp. s", "MB/s", "Integrity"], quiet, 2)}
""")

    failed = [r for r in rows if not good(r)]
    per = {}
    for r in rows:
        a = per.setdefault(r["method"].split(":")[0], [0, 0, 0])
        a[0] += r["repeats"]; a[1] += r["repeats"] if good(r) else 0; a[2] += r["original"] * r["repeats"]
    extra = os.path.join(OUT, "work/final/external.md")
    write("integrity-results.md", f"""# Integrity

The rule: an archive counts only if a new process that does not know the original restores the same bytes.

{table(["Method", "Restorations", "Identical (bytes and SHA-256)", "Data restored (GB)"],
       [[n, a[0], a[1], dec(a[2] / 1e9, 1)] for n, a in sorted(per.items())])}
{"No difference in any restoration." if not failed else "**FAILED:** " + "; ".join(f"{r['file']} {r['method']} {r['note']}" for r in failed)}

{open(extra).read() if os.path.exists(extra) else ""}""")
    print(f"{len(rows)} rows, {len(failed)} failed")


if __name__ == "__main__":
    main()
