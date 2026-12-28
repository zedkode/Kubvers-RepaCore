#!/usr/bin/env python3
"""Independent KRC1 decoder written from krc1.md only.

usage: decoder.py ARCHIVE OUTPUT      (KRC_TRACE=1 lists the features used)
Video leaves (section 11) and shared archives (section 12) are refused.
"""
import hashlib
import lzma
import os
import struct
import subprocess
import sys
import tempfile
import zlib

M32, M64 = 0xFFFFFFFF, 0xFFFFFFFFFFFFFFFF
TRACE = {}


class Bad(Exception):
    pass


def need(cond, msg):
    if not cond:
        raise Bad(msg)


def trace(what):
    TRACE[what] = TRACE.get(what, 0) + 1


# ---------------------------------------------------------------- readers

class Bytes:
    def __init__(self, data):
        self.d, self.p = data, 0

    def left(self):
        return len(self.d) - self.p

    def take(self, n):
        need(n <= self.left(), "truncated data")
        self.p += n
        return self.d[self.p - n:self.p]

    def u8(self):
        return self.take(1)[0]

    def le(self, n):
        return int.from_bytes(self.take(n), "little")

    def uv(self):
        v = shift = 0
        while True:
            b = self.u8()
            v |= (b & 127) << shift
            shift += 7
            if b < 128:
                need(v <= M64, "uv over 64 bits")
                return v
            need(shift < 70, "uv too long")

    def sv(self):
        u = self.uv()
        return (u >> 1) ^ -(u & 1)

    def blob(self):
        return self.take(self.uv())

    def rest(self):
        return self.take(self.left())

    def end(self, what):
        need(not self.left(), f"{self.left()} trailing bytes in {what}")


class Bits:
    def __init__(self, data):
        self.d, self.p, self.n = data, 0, len(data) * 8

    def get(self, k):
        p, e = self.p, self.p + k
        need(e <= self.n, "truncated bit stream")
        self.p = e
        v = int.from_bytes(self.d[p >> 3:(e + 7) >> 3], "big")
        return (v >> (-e & 7)) & ((1 << k) - 1)

    def many(self, count, k):
        if k == 0:
            return [0] * count
        v, mask = self.get(count * k), (1 << k) - 1
        return [(v >> s) & mask for s in range((count - 1) * k, -1, -k)]

    def end(self, what):
        left = self.n - self.p
        need(left < 8, f"{left} unread bits in {what}")
        need(self.get(left) == 0, f"non-zero padding in {what}")


def width(n):
    return 0 if n <= 1 else (n - 1).bit_length()


# ---------------------------------------------------------------- container

def decode(path):
    with open(path, "rb") as f:
        data = f.read()
    need(len(data) >= 76 and data[:4] == b"KRC1", "bad magic")
    (version, engine, mode, flags, engine_version, reserved, size, sha,
     n_sections, crc) = struct.unpack("<HBBIHHQ32sII", data[4:64])
    need(zlib.crc32(data[:60]) == crc, "header CRC")
    need(version == 1 and engine_version == 1 and reserved == 0, "version")
    need(data[-12:-8] == b"KRCE", "end marker")
    need(int.from_bytes(data[-8:], "little") == len(data), "total length")
    body, sections = Bytes(data[64:-12]), []
    for i in range(n_sections):
        tag, length, crc = body.u8(), body.le(8), body.le(4)
        content = body.take(length)
        need(zlib.crc32(content) == crc, f"CRC of section {i}")
        sections.append((tag, content))
    body.end("container")
    need(engine in (1, 2), "engine")
    if engine == 1:
        need(flags & ~1 == 0 and mode == 0, "classic flags/mode")
        out = classic(sections, flags & 1, size)
    else:
        need(mode == 0, "shared archive: needs its RepaBase")
        need(flags == 0, "experimental flags")
        out = experimental(sections, size)
    need(len(out) == size, f"size {len(out)}, header says {size}")
    need(hashlib.sha256(out).digest() == sha, "SHA-256 MISMATCH")
    return out


# ---------------------------------------------------------------- classic

def classic(sections, shifted, size):
    by_tag = {t: [] for t in range(1, 9)}
    for tag, content in sections:
        need(tag in by_tag, f"classic tag {tag}")
        by_tag[tag].append(content)
    need(len(by_tag[1]) == 1, "one parameter section")
    r = Bytes(by_tag[1][0])
    (bits, strip_blocks, frame_strips, w, h, symbols, n_blocks, n_strips,
     n_frames, n_values) = [r.uv() for _ in range(10)]
    r.end("parameters")
    need(bits in (1, 4, 8, 16, 24, 32), "symbol_bits")
    need(strip_blocks and frame_strips, "zero geometry")
    need((w == 0) == (h == 0), "image size")
    need(symbols * bits % 8 == 0 and symbols * bits // 8 <= size, "symbols")
    need(len(by_tag[7]) <= 1 and len(by_tag[8]) <= 1, "prologue/epilogue")
    trace(f"classic bits={bits} image={bool(w)} shifted={shifted} "
          f"alphabet={n_values > 0} strip={strip_blocks} frame={frame_strips}")

    alphabet, addr = None, bits
    if n_values:
        need(len(by_tag[2]) == 1, "alphabet section")
        need(n_values * bits <= 8 * len(by_tag[2][0]), "alphabet size")
        b = Bits(by_tag[2][0])
        alphabet = b.many(n_values, bits)
        b.end("alphabet")
        addr = width(n_values)
    else:
        need(not by_tag[2], "unexpected alphabet")

    blocks = []
    for i, content in enumerate(by_tag[3]):
        b = Bits(content)
        while len(blocks) < n_blocks and not (
                b.n - b.p < 8 and i + 1 < len(by_tag[3])):
            if b.get(1):
                trace("classic block: local list")
                vals = b.many(b.get(8) + 1, addr)
                idx = b.many(256, width(len(vals)))
                need(max(idx) < len(vals), "local index")
                block = [vals[j] for j in idx]
            else:
                trace("classic block: direct")
                block = b.many(256, addr)
            if alphabet is not None:
                need(max(block) < n_values, "alphabet address")
                block = [alphabet[a] for a in block]
            blocks.append(block)
        b.end("blocks")
    need(len(blocks) == n_blocks, "block count")

    if w:
        need(symbols % (w * h) == 0, "image symbols")
        need(strip_blocks == (w + 15) // 16 and frame_strips == (h + 15) // 16,
             "image geometry")
        total = symbols // (w * h) * strip_blocks * frame_strips
    else:
        total = (symbols + 255) // 256

    def rest(n, m):
        return (n - 1) % m + 1 if n else 0

    def definitions(content, count, per, last, n_targets, what):
        b, seen, out = Bits(content), 0, []
        for i in range(count):
            refs = []
            for _ in range(last if i == count - 1 else per):
                if b.get(1):
                    ref = b.get(width(seen))
                    need(ref < seen, f"{what} reference")
                else:
                    ref, seen = seen, seen + 1
                refs.append(ref)
            out.append(refs)
        b.end(what)
        need(seen == n_targets, f"{what}: seen {seen} of {n_targets}")
        return out

    strips = definitions(b"".join(by_tag[4]), n_strips, strip_blocks,
                         rest(total, strip_blocks), n_blocks, "strips")
    frames = definitions(b"".join(by_tag[5]), n_frames, frame_strips,
                         rest(-(-total // strip_blocks), frame_strips),
                         n_strips, "frames")

    cap = w * h if w else 256 * strip_blocks * frame_strips
    b, seen, done, mask = Bits(b"".join(by_tag[6])), 0, 0, (1 << bits) - 1
    out = []
    while done < symbols:
        delta = 0
        if b.get(1):
            has_delta = b.get(1) if shifted else 0
            ref = b.get(width(seen))
            need(ref < seen, "frame reference")
            if has_delta:
                trace("classic shifted frame")
                delta = b.get(bits)
        else:
            ref, seen = seen, seen + 1
            need(ref < n_frames, "too many frames")
        rows = [[blocks[k] for k in strips[s]] for s in frames[ref]]
        if w:
            frame = [v for y in range(h) for blk in rows[y >> 4]
                     for v in blk[(y & 15) * 16:(y & 15) * 16 + 16]]
            line = strip_blocks * 16
            if line != w:
                frame = [v for y in range(h)
                         for v in frame[y * line:y * line + w]]
        else:
            frame = [v for row in rows for blk in row for v in blk]
        frame = frame[:min(cap, symbols - done)]
        need(len(frame) == min(cap, symbols - done), "short frame")
        if delta:
            frame = [(v + delta) & mask for v in frame]
        out.extend(frame)
        done += len(frame)
    b.end("program")
    need(seen == n_frames, "unused frames")

    if bits >= 8:
        body = b"".join(v.to_bytes(bits // 8, "little") for v in out)
    else:
        body = bytearray()
        per = 8 // bits
        for i in range(0, symbols, per):
            v = 0
            for s in out[i:i + per]:
                v = v << bits | s
            body.append(v)
    return b"".join(by_tag[7]) + bytes(body) + b"".join(by_tag[8])


# ---------------------------------------------------------------- experimental

def experimental(sections, size):
    leaves, graph = [], None
    for tag, content in sections:
        need(tag in (16, 17), f"experimental tag {tag}")
        if tag == 16:
            leaves.append(leaf(content, leaves))
        else:
            need(graph is None, "two graphs")
            graph = content
    need(graph is not None, "no graph")

    r = Bytes(graph)
    codec, length = r.u8(), r.uv()
    trace(f"graph codec {codec}")
    r = Bytes(run_codec(codec, r.rest(), length))
    n = r.uv()
    need(n <= r.left(), "atom count")
    ids, prev = [], 0
    for _ in range(n):
        prev += r.sv()
        need(0 <= prev < len(leaves), "atom leaf")
        ids.append(prev)
    offs = [r.sv() for _ in range(n)]
    lens = [r.uv() for _ in range(n)]
    reps = [r.uv() + 1 for _ in range(n)]
    g = Bytes(r.blob())
    r.end("graph")
    atoms = []
    for i in range(n):
        same = i and ids[i] == ids[i - 1]
        off = offs[i] + (offs[i - 1] + lens[i - 1] if same else 0)
        offs[i] = off
        data = leaves[ids[i]][1]
        need(0 <= off and off + lens[i] <= len(data), "atom range")
        need(lens[i] * reps[i] <= size, "atom repeats")
        if reps[i] > 1:
            trace("atom with repeats")
        atoms.append(data[off:off + lens[i]] * reps[i])

    sigma, n_rules, n_start = g.uv(), g.uv(), g.uv()
    need(sigma == n, "sigma")
    need(n_rules + n_start <= g.left(), "grammar size")
    rule_lens = [g.uv() for _ in range(n_rules)]
    values = atoms
    for i, k in enumerate(rule_lens):
        trace("grammar rule")
        need(k >= 2, "short rule")
        syms = [g.uv() for _ in range(k)]
        need(max(syms) < sigma + i, "forward rule")
        need(sum(len(values[s]) for s in syms) <= size, "rule size")
        values.append(b"".join(values[s] for s in syms))
    start = [g.uv() for _ in range(n_start)]
    g.end("grammar")
    need(not start or max(start) < len(values), "start symbol")
    need(sum(len(values[s]) for s in start) <= size, "output size")
    return b"".join(values[s] for s in start)


def leaf(content, leaves):
    """Returns (kind, bytes)."""
    r = Bytes(content)
    kind, length = r.u8(), r.uv()
    trace(f"leaf type {kind}")

    def base():
        i, off, n = r.uv(), r.uv(), r.uv()
        need(i < len(leaves), "base must be an earlier leaf")
        need(leaves[i][0] not in (1, 2, 3), "base of a forbidden type")
        need(off + n <= len(leaves[i][1]), "base range")
        return leaves[i][1][off:off + n]

    if kind == 0:
        out = packed(r)
    elif kind == 1:
        out = program(r, length)
    elif kind == 2:
        b = base()
        out = apply_delta(b, packed(r), length)
    elif kind == 3:
        b = base()
        out = zstd(r.rest(), length, b)
    elif kind == 4:
        b = program(r, length)
        out = apply_delta(b, packed(r), length)
    else:
        raise Bad(f"leaf type {kind} not supported (5 Video, 6 External)")
    r.end("leaf")
    need(len(out) == length, f"leaf length {len(out)} != {length}")
    return kind, out


def apply_delta(base, delta, length):
    r = Bytes(delta)
    kind = r.u8()
    trace(f"delta kind {kind}")
    if kind == 2:
        out = bytearray()
        while r.left():
            h = r.uv()
            n = h >> 1
            if h & 1:
                off = r.uv()
                need(off + n <= len(base), "delta copy range")
                out += base[off:off + n]
            else:
                out += r.take(n)
            need(len(out) <= length, "delta output")
        return bytes(out)
    need(kind in (0, 1), "delta kind")
    need(len(base) == length, "delta base length")
    out, p = bytearray(base), 0
    while r.left():
        p += r.uv()
        n = r.uv()
        need(p + n <= length, "delta range")
        if kind == 0:
            out[p:p + n] = bytes(a ^ b for a, b in zip(out[p:p + n], r.take(n)))
        else:
            v = r.u8()
            out[p:p + n] = bytes((a + v) & 255 for a in out[p:p + n])
        p += n
    return bytes(out)


# ---------------------------------------------------------------- transforms

def packed(r):
    t = r.u8()
    if t == 1:
        params = r.u8(), r.u8(), r.uv()
    elif t == 2:
        params = (r.uv(),)
    elif t == 3:
        params = r.u8(), r.uv()
    elif t == 4:
        params = (r.u8(),)
    else:
        need(t in (0, 5), f"transform {t}")
        params = ()
    codec, length = r.u8(), r.uv()
    trace(f"packed codec {codec}")
    trace(f"transform {t} {params}")
    d = bytearray(run_codec(codec, r.blob(), length))
    n = len(d)
    if t == 1:
        w, order, dist = params
        need(w in (1, 2, 4, 8) and dist, "delta transform parameters")
        mask = (1 << 8 * w) - 1
        for _ in range(order):
            for i in range(dist, n - w + 1, w):
                v = (int.from_bytes(d[i:i + w], "little")
                     + int.from_bytes(d[i - dist:i - dist + w], "little"))
                d[i:i + w] = (v & mask).to_bytes(w, "little")
    elif t == 2:
        dist, = params
        need(dist, "xor distance")
        for i in range(dist, n):
            d[i] ^= d[i - dist]
    elif t == 3:
        bpp, row = params
        need(bpp and row, "paeth parameters")
        for i in range(n):
            # left neighbour = i - bpp, up = i - row, in the linear buffer
            a = d[i - bpp] if i >= bpp else 0
            b = d[i - row] if i >= row else 0
            c = d[i - row - bpp] if i >= row + bpp else 0
            p = a + b - c
            pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
            pred = a if pa <= pb and pa <= pc else b if pb <= pc else c
            d[i] = (d[i] + pred) & 255
    elif t == 4:
        w, = params
        need(w, "plane width")
        words = n // w
        out = bytearray(d)
        for k in range(w):
            out[k:words * w:w] = d[k * words:(k + 1) * words]
        d = out
    elif t == 5:
        for g in range(0, n - 7, 8):
            src = d[g:g + 8]
            for j in range(8):
                d[g + j] = sum((src[i] >> j & 1) << i for i in range(8))
    return bytes(d)


# ---------------------------------------------------------------- programs

def program(r, length):
    code = r.u8()
    trace(f"program {code}")
    if code == 0:
        period = r.blob()
        need(period or not length, "empty period")
        return (period * (length // max(len(period), 1) + 1))[:length]
    if code == 1:
        step = poly(r)
    elif code == 2:
        w, order = r.u8(), "big" if flag(r) else "little"
        need(w in (1, 2, 4, 8), "word width")
        x, a, c = r.uv(), r.uv(), r.uv()
        mask = (1 << 8 * w) - 1

        def step():
            nonlocal x
            out = (x & mask).to_bytes(w, order)
            x = a * x + c & mask
            return out
    elif code == 3:
        w, n = r.u8(), r.uv()
        need(w in (1, 2, 4, 8) and 1 <= n <= 1024, "xor recurrence")
        taps = r.take((n + 7) // 8)
        taps = [t for t in range(n) if taps[t >> 3] >> (t & 7) & 1]
        words = [r.le(w) for _ in range(n)]
        pos = 0

        def step():
            nonlocal pos
            new = 0
            for t in taps:
                new ^= words[(pos + t) % n]
            out = words[pos].to_bytes(w, "little")
            words[pos] = new
            pos = (pos + 1) % n
            return out
    elif code == 4:
        state, gamma = r.le(8), r.le(8)

        def step():
            nonlocal state
            z = state
            z = (z ^ z >> 30) * 0xbf58476d1ce4e5b9 & M64
            z = (z ^ z >> 27) * 0x94d049bb133111eb & M64
            state = state + gamma & M64
            return (z ^ z >> 31).to_bytes(8, "little")
    elif code == 5:
        cols = []
        for _ in range(r.u8()):
            need(r.u8() == 1, "column program")
            cols.append(poly(r))
        need(cols, "no columns")

        def step():
            return b"".join(c() for c in cols)
    else:
        raise Bad(f"program {code}")
    out = bytearray()
    while len(out) < length:
        out += step()
    return bytes(out[:length])


def flag(r):
    v = r.u8()
    need(v < 2, "be flag")
    return v


def poly(r):
    w, order, n = r.u8(), "big" if flag(r) else "little", r.u8()
    need(w in (1, 2, 4, 8) and 1 <= n <= 5, "poly parameters")
    mask = (1 << 8 * w) - 1
    d = [r.uv() & mask for _ in range(n)]

    def step():
        out = d[0].to_bytes(w, order)
        for i in range(1, n):
            d[i - 1] = d[i - 1] + d[i] & mask
        return out
    return step


# ---------------------------------------------------------------- codecs

def run_codec(codec, data, length):
    if codec == 0:
        out = data
    elif codec == 1:
        out, r = bytearray(), Bytes(data)
        while r.left():
            h = r.uv()
            need(len(out) + (h >> 1) <= length, "RLE overflow")
            out += r.take(1) * (h >> 1) if h & 1 else r.take(h >> 1)
    elif codec == 2:
        out = huffman(data, length)
    elif codec == 3:
        out = rans(data, length)
    elif codec in (4, 5):
        out = order01(data, length, codec == 5)
    elif codec == 6:
        out = context_mixing(data, length)
    elif codec == 7:
        out = zstd(data, length)
    elif codec == 8:
        out = lzma.decompress(data, lzma.FORMAT_XZ)
    elif codec == 9:
        out = command(["brotli", "-d", "-c"], data)
    else:
        raise Bad(f"codec {codec}")
    need(len(out) == length, f"codec {codec} gave {len(out)}, not {length}")
    return bytes(out)


def command(argv, data):
    p = subprocess.run(argv, input=data, capture_output=True)
    need(p.returncode == 0, f"{argv[0]}: {p.stderr.decode(errors='replace')}")
    return p.stdout


def zstd(data, length, dictionary=None):
    argv = ["zstd", "-d", "-c", "-q", "--long=31"]
    if dictionary is None:
        out = command(argv, data)
    else:
        with tempfile.NamedTemporaryFile() as f:
            f.write(dictionary)
            f.flush()
            out = command(argv + ["-D", f.name], data)
    need(len(out) == length, "zstd length")
    return out


def huffman(data, length):
    b = Bits(data)
    lens = b.many(256, 4)
    table, code = {}, 0
    for n in range(1, 16):
        code <<= 1
        for s in range(256):
            if lens[s] == n:
                table[n, code] = s
                code += 1
        need(code <= 1 << n, "oversubscribed Huffman code")
    out = bytearray()
    while len(out) < length:
        n = code = 0
        while (n, code) not in table:
            need(n < 15, "invalid Huffman code")
            code = code << 1 | b.get(1)
            n += 1
        out.append(table[n, code])
    b.end("Huffman")
    return out


def rans(data, length):
    r = Bytes(data)
    freq = [r.uv() for _ in range(256)]
    need(sum(freq) == 4096, "rANS frequencies")
    slot, cum = [], []
    for s, f in enumerate(freq):
        cum.append(len(slot))
        slot += [s] * f
    x, out = r.le(4), bytearray()
    for _ in range(length):
        low = x & 4095
        s = slot[low]
        out.append(s)
        x = freq[s] * (x >> 12) + low - cum[s]
        while x < 1 << 23:
            x = x << 8 | r.u8()
    need(x == 1 << 23, "rANS final state")
    r.end("rANS")
    return out


RATE = [655360 // (10 * n + 16) for n in range(1024)]


def order01(data, length, order1):
    data, pos = data + bytes(4), 4
    end = len(data)
    lo, hi, x = 0, M32, int.from_bytes(data[:4], "big")
    counters = [1 << 31] * (65536 if order1 else 256)
    out, prev = bytearray(), 0
    for _ in range(length):
        c0 = 1
        while c0 < 256:
            k = prev | c0
            c = counters[k]
            p = c >> 16
            p = 1 if p < 1 else p
            mid = lo + ((hi - lo) * p >> 16)
            n, q = c & 1023, c >> 10
            if x <= mid:
                hi = mid
                q += (4194303 - q) * RATE[n] >> 16
                c0 = c0 << 1 | 1
            else:
                lo = mid + 1
                q += -q * RATE[n] >> 16
                c0 <<= 1
            counters[k] = q << 10 | (n + 1 if n < 250 else n)
            while (lo ^ hi) < 1 << 24:
                lo = lo << 8 & M32
                hi = hi << 8 & M32 | 255
                x = x << 8 & M32 | (data[pos] if pos < end else 0)
                pos += 1
        out.append(c0 & 255)
        if order1:
            prev = (c0 & 255) << 8
    return out


# ---------------------------------------------------------------- 10.3

def make_squash():
    table, e = [0] * 4097, 1 << 62           # index x + 2048
    for k in range(2048):
        p = (1 << 78) // ((1 << 62) + e)
        table[2048 + k] = min(p, 65519)
        if k:
            table[2048 - k] = max(65536 - p, 16)
        e = e * 4593706758521714574 >> 62
    table[0], table[4096] = table[1], table[4095]
    return table


def make_stretch(squash):
    out, d = [], 0
    for i in range(4096):
        while d < 4095 and squash[d] < 16 * i + 8:
            d += 1
        out.append(d - 2048)
    return out


def hash32(a, s):
    return ((a + s) * (0x9e3779b97f4a7c15 ^ (s << 32)) & M64) >> 32


def pow2_clamp(n, lo, hi):
    p = lo
    while p < n and p < hi:
        p *= 2
    return p


def context_mixing(data, length):
    squash = make_squash()                   # index x + 2048
    stretch = make_stretch(squash)
    trust = [65536 * (4 * n + 1) // (4 * n + 6) for n in range(1024)]
    N = 9
    data, pos = data + bytes(4), 4
    end = len(data)
    lo, hi, x32 = 0, M32, int.from_bytes(data[:4], "big")

    half = 1 << 31
    o0, o1 = [half] * 256, [half] * 65536
    confidence = [half] * 64
    S = pow2_clamp(2 * length, 1 << 10, 1 << 20)
    table = [0] * (16 * S)
    heads = [0] * pow2_clamp(length, 1 << 8, 1 << 20)
    head_mask = len(heads) - 1
    mix1 = [[81920 // N] * N for _ in range(256)]
    mix2 = [[81920 // N] * N for _ in range(2048)]
    nodes = [squash[max(-2047, min(2047, (i - 16) * 128)) + 2048]
             for i in range(33)]
    apm1, apm2 = nodes * 256, nodes * 65536

    out, c8, word, last = bytearray(), 0, 0, 0
    match_len = match_ptr = 0
    ctx = [hash32(0, i + 1) for i in range(6)]
    slots = [0] * 6
    WMAX = (1 << 19) - 1

    for _ in range(length):
        c0 = 1
        predicted = out[match_ptr] if match_len else 0
        for bit_no in range(8):
            if bit_no & 3 == 0:              # new nibble: choose the slots
                for i in range(6):
                    h = hash32(ctx[i], c0 + 100) if bit_no else ctx[i]
                    tag = h >> 12 | 1
                    a = ((h ^ i << 17) & (S - 1)) * 16
                    b = a ^ 16
                    if table[a] != tag:
                        if table[b] == tag:
                            a = b
                        else:
                            if table[b + 1] & 1023 < table[a + 1] & 1023:
                                a = b
                            table[a] = tag
                            table[a + 1:a + 16] = [half] * 15
                    slots[i] = a
                part = 1
            # inputs
            k1 = last << 8 | c0
            cells = [slots[0] + part, slots[1] + part, slots[2] + part,
                     slots[3] + part, slots[4] + part, slots[5] + part]
            c_0, c_1 = o0[c0], o1[k1]
            xs = [stretch[c_0 >> 20] * trust[c_0 & 1023] >> 16,
                  stretch[c_1 >> 20] * trust[c_1 & 1023] >> 16]
            for a in cells:
                c = table[a]
                xs.append(stretch[c >> 20] * trust[c & 1023] >> 16)
            if match_len:
                guess = predicted >> (7 - bit_no) & 1
                conf = min(match_len, 63)
                s = stretch[confidence[conf] >> 20]
                xs.append(s if guess else -s)
                k = min(match_len.bit_length(), 7)
            else:
                xs.append(0)
                k = 0
            w1, w2 = mix1[c0], mix2[k << 8 | last]
            t1 = t2 = 0
            for v, a, b in zip(xs, w1, w2):
                t1 += a * v >> 8
                t2 += b * v >> 8
            t1 >>= 8
            t2 >>= 8
            t1 = -2047 if t1 < -2047 else 2047 if t1 > 2047 else t1
            t2 = -2047 if t2 < -2047 else 2047 if t2 > 2047 else t2
            x = t1 + t2 >> 1
            node, frac = x + 2048 >> 7, x + 2048 & 127
            a1, a2 = c0 * 33 + node, k1 * 33 + node
            p = (2 * squash[x + 2048]
                 + (apm1[a1] * (128 - frac) + apm1[a1 + 1] * frac >> 7)
                 + (apm2[a2] * (128 - frac) + apm2[a2 + 1] * frac >> 7)) >> 2
            p = 1 if p < 1 else 65535 if p > 65535 else p
            # arithmetic decoder
            mid = lo + ((hi - lo) * p >> 16)
            if x32 <= mid:
                hi, bit, target, goal = mid, 1, 4194303, 65535
            else:
                lo, bit, target, goal = mid + 1, 0, 0, 0
            while (lo ^ hi) < 1 << 24:
                lo = lo << 8 & M32
                hi = hi << 8 & M32 | 255
                x32 = x32 << 8 & M32 | (data[pos] if pos < end else 0)
                pos += 1
            # updates
            e1 = (goal - squash[t1 + 2048]) * 6
            e2 = (goal - squash[t2 + 2048]) * 6
            for i, v in enumerate(xs):
                if v:
                    a = w1[i] + (v * e1 >> 18)
                    w1[i] = -WMAX if a < -WMAX else WMAX if a > WMAX else a
                    a = w2[i] + (v * e2 >> 18)
                    w2[i] = -WMAX if a < -WMAX else WMAX if a > WMAX else a
            if frac > 63:
                a1 += 1
                a2 += 1
            apm1[a1] += goal - apm1[a1] >> 6
            apm2[a2] += goal - apm2[a2] >> 6
            n, q = c_0 & 1023, c_0 >> 10
            o0[c0] = (q + ((target - q) * RATE[n] >> 16)) << 10 | (
                n + 1 if n < 250 else n)
            n, q = c_1 & 1023, c_1 >> 10
            o1[k1] = (q + ((target - q) * RATE[n] >> 16)) << 10 | (
                n + 1 if n < 250 else n)
            for a in cells:
                c = table[a]
                n, q = c & 1023, c >> 10
                table[a] = (q + ((target - q) * RATE[n] >> 16)) << 10 | (
                    n + 1 if n < 120 else n)
            if match_len:
                c = confidence[conf]
                n, q = c & 1023, c >> 10
                q += ((4194303 if guess == bit else 0) - q) * RATE[n] >> 16
                confidence[conf] = q << 10 | (n + 1 if n < 1000 else n)
                if guess != bit:
                    match_len = 0
            c0 = c0 << 1 | bit
            part = part << 1 | bit
        # byte finished
        last = c0 & 255
        out.append(last)
        c8 = (c8 << 8 | last) & M64
        low = last | 32 if 65 <= last <= 90 else last
        if 97 <= low <= 122 or 48 <= last <= 57 or last >= 128:
            word = (word ^ low) * 0x2f0b4c47 & M32
        else:
            word = 0
        for i in range(5):
            ctx[i] = hash32(c8 & (1 << 8 * (i + 2)) - 1, i + 1)
        ctx[5] = hash32(word | last << 32, 6)
        n = len(out)
        if match_len:
            match_len += 1
            match_ptr += 1
        if n >= 6:
            h = hash32(c8 & (1 << 48) - 1, 77) & head_mask
            if match_len == 0:
                match_ptr = heads[h]
                if match_ptr > 0:
                    while (match_len < 400 and match_len < match_ptr
                           and out[match_ptr - 1 - match_len]
                           == out[n - 1 - match_len]):
                        match_len += 1
            heads[h] = n
    return out


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    try:
        out = decode(sys.argv[1])
    except (Bad, lzma.LZMAError) as e:
        sys.exit(f"FAIL {sys.argv[1]}: {e}")
    finally:
        if os.environ.get("KRC_TRACE"):
            for key in sorted(TRACE):
                print(f"  {key}: {TRACE[key]}", file=sys.stderr)
    with open(sys.argv[2], "wb") as f:
        f.write(out)
    print(f"PASS {sys.argv[1]} ({len(out)} bytes)")


if __name__ == "__main__":
    main()
