#!/bin/bash
# cross_check.sh [REPACORE]: archives of many kinds, restored by the independent Python decoder.
# Needs python3 and the zstd and brotli command line tools. Writes only to a temporary directory.
cd "$(dirname "$0")/.." || exit 1
K=$(realpath "${1:-target/release/repacore}") && W=$(mktemp -d) || exit 1
export K W D=$PWD/scripts/krc1_decoder.py
trap 'rm -r "$W"' EXIT
python3 -I - "$W" <<'P'
import math, random, struct, sys
R = random.Random(5); M = 2**64 - 1
def w(name, data): open(f"{sys.argv[1]}/{name}", "wb").write(bytes(data))
words = "repa core block strip frame memory stores every value once and refers".split()
noise = R.randbytes(30000)
text = " ".join(R.choice(words) + str(i % 97) for i in range(12000)).encode()
w("empty", b""); w("one", b"x"); w("noise", noise); w("text", text); w("again", noise + R.randbytes(999) + noise)
w("shifted", (int.from_bytes(R.randbytes(1024) * 30, "big") << 3).to_bytes(30721, "big"))
w("floats", b"".join(struct.pack("<f", 1000 + math.sin(i / 300) * 50 + R.random() / 50) for i in range(30000)))
w("image", (((x * 3 + y * 2 + c * 40) & 255) ^ (R.random() < .1) for y in range(200) for x in range(200) for c in range(3)))
v = q = 0; o = []
for _ in range(50000):
    q = max(-900, min(900, q + R.randint(-2, 2))); v = (v + q) & 65535; o.append(v)
w("order2", struct.pack("<50000H", *o))
e = bytearray(noise)
for i in range(25): e[i * 1100 + 50] ^= 1
w("edited", noise + text + e)
w("periodic", (R.randbytes(777) * 300)[:200000])
x = 12345; o = bytearray()
for _ in range(20000): o += struct.pack("<Q", x); x = (x * 6364136223846793005 + 1442695040888963407) & M
w("affine", o); o[70000:70004] = b"oops"; w("residual", o)
s = 99; o = bytearray()
for _ in range(20000):
    z = s; z = (z ^ z >> 30) * 0xbf58476d1ce4e5b9 & M; z = (z ^ z >> 27) * 0x94d049bb133111eb & M
    o += struct.pack("<Q", z ^ z >> 31); s = (s + 0x9e3779b97f4a7c15) & M
w("splitmix", o)
x = 88172645463325252; o = bytearray()
for _ in range(20000): x ^= x << 13 & M; x ^= x >> 7; x ^= x << 17 & M; o += struct.pack("<Q", x)
w("xorshift", o)
w("columns", b"".join(struct.pack("<IHHq", i * 3 + 7, i & 65535, (5 * i + 1) & 65535, -i * i) for i in range(12000)))
w("cubic", b"".join(struct.pack("<Q", (i**3 * 5 + i * i * 7 + 3) & M) for i in range(20000)))
p = [R.randbytes(4096) for _ in range(3)]; w("loops", b"".join(p[i] * (20 + i) for i in (0, 1, 2, 1, 0)))
P
one() {
  IFS='|' read -r f a <<< "$1"; n="$f.$(echo "$a" | tr -c 'a-z0-9\n' _)"
  # shellcheck disable=SC2086
  "$K" compress "$W/$f" -o "$W/$n.krc" $a > "$W/$n.log" 2>&1 || { echo "FAILED to compress $f $a"; return 1; }
  timeout 200 python3 -I "$D" "$W/$n.krc" "$W/$n.out" > "$W/$n.log" 2>&1 && cmp -s "$W/$f" "$W/$n.out" ||
    { echo "FAILED $f $a: $(tail -1 "$W/$n.log")"; return 1; }
  echo ok
}
export -f one
{ for f in empty one noise text again; do for b in 1 4 8 16 24 32; do echo "$f|--engine classic --symbol-bits $b"; done; done
  echo "shifted|--engine classic --symbol-bits 1 --offset-frames"; echo "image|--engine classic --image 200x200 --symbol-bits 24"
  for f in "$W"/*; do for l in fast normal maximum; do echo "$(basename "$f")|--level $l --chunk 1K"; done; done
  for c in rle huffman rans arith range cm zstd lzma brotli; do echo "text|--only $c"; echo "edited|--only $c,dedup,delta,dictionary,hierarchy --chunk 1K"; done
  for f in floats image order2; do echo "$f|--level maximum --only transforms,zstd,rans"; done
} > "$W/list"
xargs -d '\n' -P "${JOBS:-8}" -I{} bash -c 'one "$1"' _ {} < "$W/list" | sort | uniq -c
