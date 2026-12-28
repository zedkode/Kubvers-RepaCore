//! Measures H.264 recompression alone: `cargo run --release --example recompress FILE [MAX_NALS]`.

use repacore_avc::{Nal, ParameterSets, decode, encode};

fn main() {
    let mut args = std::env::args().skip(1);
    let file = repacore_core::io::Mapped::open(args.next().expect("file").as_ref()).expect("readable file");
    let most = args.next().map_or(usize::MAX, |n| n.parse().expect("number"));
    let movie = repacore_mp4::parse(&file);
    let t = movie.tracks.iter().find(|t| t.nal_prefix > 0).expect("an H.264 track");
    let sets = ParameterSets::new(t.parameter_sets.iter().map(Vec::as_slice));
    let nals: Vec<Nal> = t.nals(&file).into_iter().take(most).map(|(at, len)| Nal { at, len }).collect();
    let end = if most == usize::MAX { file.len() } else { nals.last().map_or(0, |n| n.at + n.len) };
    let data = &file[..end];
    let start = std::time::Instant::now();
    let e = encode(data, &nals, t.nal_prefix, &sets, &mut |_| {});
    let packed = start.elapsed();
    let start = std::time::Instant::now();
    let same = decode(&e.plan, &e.rest, &e.bins, t.nal_prefix, &sets, data.len()).is_ok_and(|d| d == data);
    let s = e.stats;
    println!(
        "slices {}/{} | slice bytes {} -> {} ({:.3}%) | rest {} plan {} | {:.1}s / {:.1}s | identical {same}",
        s.modelled,
        s.slices,
        s.modelled_bytes,
        e.bins.len(),
        100.0 * (1.0 - e.bins.len() as f64 / s.modelled_bytes.max(1) as f64),
        e.rest.len(),
        e.plan.len(),
        packed.as_secs_f64(),
        start.elapsed().as_secs_f64(),
    );
}
