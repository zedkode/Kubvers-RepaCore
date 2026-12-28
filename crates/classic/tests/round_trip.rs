use proptest::prelude::*;
use repacore_classic::{Params, compress, decompress, detect, inspect};
use repacore_core::krc::Archive;
use repacore_core::{Limits, Result};
use std::io::Cursor;

fn pack(data: &[u8], p: &Params) -> Vec<u8> {
    compress(data, p, Cursor::new(Vec::new()), &mut |_, _| ()).unwrap().0.into_inner()
}

fn unpack(krc: &[u8]) -> Result<Vec<u8>> {
    let lim = Limits { memory: 1 << 28, output: 1 << 28 };
    let mut out = Vec::new();
    decompress(&Archive::parse(krc, &lim)?, &lim, &mut out, &mut |_| ())?;
    Ok(out)
}

fn noise(n: usize, seed: u64) -> Vec<u8> {
    let mut x = seed | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 32) as u8
        })
        .collect()
}

#[test]
fn edge_sizes_for_every_symbol_width() {
    for bits in [1, 4, 8, 16, 24, 32] {
        for n in [0, 1, 2, 3, 31, 32, 255, 256, 257, 16383, 16384, 16385, 700_001] {
            let data = noise(n, n as u64);
            let p = Params { symbol_bits: bits, ..Params::default() };
            assert_eq!(unpack(&pack(&data, &p)).unwrap(), data, "{bits} bits, {n} bytes");
        }
    }
}

#[test]
fn patent_picture_in_both_geometries() {
    // 976 x 640 pixels: 61 blocks per line exactly, or 64 with 48 padded columns.
    let mut data = b"HDR!".to_vec();
    for frame in 0..5u32 {
        for y in 0..640u32 {
            for x in 0..976u32 {
                data.push(((x / 40 + y / 40 + frame / 2) % 7) as u8 * 30);
            }
        }
    }
    for strip in [61, 64] {
        let p = Params::image(976, 640, 8, Some(strip), 4);
        assert_eq!((p.strip_blocks, p.frame_strips), (strip, 40));
        let krc = pack(&data, &p);
        assert_eq!(unpack(&krc).unwrap(), data);
        let lim = Limits::default();
        let info = inspect(&Archive::parse(&krc, &lim).unwrap(), &lim).unwrap();
        assert_eq!(info.unique_frames, 3, "frames 0/1 and 2/3 are identical");
        assert!(krc.len() < data.len() / 100);
    }
}

#[test]
fn colour_pixels_and_partial_frames() {
    let mut data = noise(50, 3);
    data.extend((0..100 * 37 * 3 * 2 + 11).map(|i| (i / 300 % 5) as u8));
    for bits in [24, 32] {
        let p = Params::image(100, 37, bits, None, 50);
        assert_eq!(unpack(&pack(&data, &p)).unwrap(), data);
    }
}

#[test]
fn duplicates_are_stored_once_at_every_level() {
    let frame = noise(64 * 40 * 256, 9);
    let data = frame.repeat(6);
    let (_, st) = compress(&data, &Params::default(), Cursor::new(Vec::new()), &mut |_, _| ()).unwrap();
    assert_eq!((st.blocks, st.unique_blocks), (64 * 40 * 6, 64 * 40));
    assert_eq!((st.strips, st.unique_strips), (240, 40));
    assert_eq!((st.frames, st.unique_frames), (6, 1));
}

#[test]
fn example_two_equals_one_minus_twenty() {
    // NL1005930C2: image 2 is image 1 with 20 subtracted from every pixel.
    let one = noise(64 * 40 * 256, 5);
    let two: Vec<u8> = one.iter().map(|v| v.wrapping_sub(20)).collect();
    let data = [one.clone(), two, one].concat();
    let p = Params { offset_frames: true, ..Params::default() };
    let (out, st) = compress(&data, &p, Cursor::new(Vec::new()), &mut |_, _| ()).unwrap();
    assert_eq!((st.unique_frames, st.offset_frames), (1, 1));
    assert_eq!(unpack(&out.into_inner()).unwrap(), data);
}

#[test]
fn bounded_index_still_round_trips() {
    let data = [noise(200_000, 1), noise(200_000, 1)].concat();
    let p = Params { max_index: 10, ..Params::default() };
    assert_eq!(unpack(&pack(&data, &p)).unwrap(), data);
}

#[test]
fn bitmap_and_wave_are_recognised() {
    let mut bmp = vec![0u8; 54];
    bmp[..2].copy_from_slice(b"BM");
    bmp[10] = 54;
    bmp[18] = 32;
    bmp[22] = 16;
    bmp[28] = 24;
    bmp.extend(noise(32 * 16 * 3, 2));
    let p = detect(&bmp);
    assert_eq!(p.image.map(|i| (i.width, i.height, i.header)), Some((32, 16, 54)));
    assert_eq!(unpack(&pack(&bmp, &p)).unwrap(), bmp);
    let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0".to_vec();
    wav.extend([0; 10]);
    wav.extend([16, 0]);
    wav.extend(noise(5001, 4));
    assert_eq!(detect(&wav).symbol_bits, 16);
}

/// Damaged payloads with repaired checksums reach the decoder itself; it must fail cleanly.
#[test]
fn damaged_payloads_never_panic() {
    let data = [b"abcabcabd".repeat(3000), noise(30_000, 8)].concat();
    for p in [Params::default(), Params { offset_frames: true, strip_blocks: 3, frame_strips: 2, ..Params::default() }]
    {
        let krc = pack(&data, &p);
        let lim = Limits { memory: 1 << 26, output: 1 << 26 };
        let mut rng = noise(16 * 4000, 77).into_iter();
        for _ in 0..4000 {
            let mut n = || rng.next().unwrap() as usize;
            let mut w = repacore_core::krc::Writer::new(Cursor::new(Vec::new())).unwrap();
            let a = Archive::parse(&krc, &lim).unwrap();
            let victim = n() % a.sections.len();
            for (i, s) in a.sections.iter().enumerate() {
                let mut b = s.payload.to_vec();
                if i == victim && !b.is_empty() {
                    let at = (n() << 16 | n() << 8 | n()) % b.len();
                    match n() % 3 {
                        0 => b[at] ^= 1 << (n() % 8),
                        1 => b.truncate(at),
                        _ => b[at] = n() as u8,
                    }
                }
                w.section(s.tag, &b).unwrap();
            }
            let bad = w.finish(&a.header).unwrap().0.into_inner();
            if let Ok(out) = unpack(&bad) {
                assert_eq!(out, data);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]
    #[test]
    fn anything_round_trips(
        seed in prop::collection::vec(any::<u8>(), 0..600),
        times in 1usize..60,
        bits in prop::sample::select(vec![1u32, 4, 8, 16, 24, 32]),
        strip in 1u32..70,
        frames in 1u32..5,
        offset_frames in any::<bool>(),
    ) {
        let data = seed.repeat(times);
        let p = Params { symbol_bits: bits, strip_blocks: strip, frame_strips: frames, offset_frames, ..Params::default() };
        prop_assert_eq!(unpack(&pack(&data, &p)).unwrap(), data);
    }
}
