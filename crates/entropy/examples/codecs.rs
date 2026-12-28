//! Size and speed of every codec on (the first 8 MiB of) a file: `codecs FILE`.
use repacore_entropy::Codec;
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).expect("usage: codecs FILE");
    let mut d = std::fs::read(path).expect("readable file");
    d.truncate(8 << 20);
    for c in Codec::ALL {
        let t = Instant::now();
        let e = c.encode(&d).expect("encode");
        let (a, t) = (t.elapsed().as_secs_f64(), Instant::now());
        assert!(c.decode(&e, d.len()).expect("decode") == d);
        let mb = d.len() as f64 / 1e6;
        println!("{c:?}: {} bytes, {:.1} MB/s, back {:.1} MB/s", e.len(), mb / a, mb / t.elapsed().as_secs_f64());
    }
}
