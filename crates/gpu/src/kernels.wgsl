@group(0) @binding(0) var<storage, read> data: array<u32>;
@group(0) @binding(1) var<storage, read_write> result: array<u32>;

@compute @workgroup_size(64)
fn hash(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x * 2u + 1u >= arrayLength(&result)) { return; }
    var h = vec2<u32>(0x9e3779b9u, 0x85ebca6bu);
    for (var i = 0u; i < 1024u; i++) {
        let w = data[id.x * 1024u + i];
        h = (h ^ vec2<u32>(w, (w << 16u) | (w >> 16u))) * vec2<u32>(0xcc9e2d51u, 0x1b873593u);
        h ^= h >> vec2<u32>(15u, 13u);
    }
    result[id.x * 2u] = h.x;
    result[id.x * 2u + 1u] = h.y;
}

// x: distance - 1, y: block.
@compute @workgroup_size(64)
fn search(@builtin(global_invocation_id) id: vec3<u32>) {
    let lag = id.x + 1u;
    let base = id.y * 16384u;
    let words = lag >> 2u;
    let bits = (lag & 3u) * 8u;
    var n = 0u;
    var low = data[base];
    for (var i = words + 1u; i < 16384u; i++) {
        let high = data[base + i - words];
        let earlier = select((low >> ((32u - bits) & 31u)) | (high << bits), high, bits == 0u);
        low = high;
        let x = data[base + i] ^ earlier;
        // One set bit for every zero byte.
        n += countOneBits(~(((x & 0x7f7f7f7fu) + 0x7f7f7f7fu) | x | 0x7f7f7f7fu));
    }
    result[id.y * 4096u + id.x] = n;
}
