//! `compare FILE`: both kernels on the processor and on the GPU, five runs each, medians.
use repacore_gpu::{Gpu, hash_cpu, search_cpu};
use std::time::Instant;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let d = std::fs::read(std::env::args().nth(1).ok_or("usage: compare FILE")?)?;
    let start = Instant::now();
    let gpu = Gpu::new()?;
    println!("{}, ready after {:.0} ms", gpu.name, start.elapsed().as_secs_f64() * 1e3);
    for (name, most, cpu) in [
        ("hash of 4 KiB blocks", 64 << 20, hash_cpu as fn(&[u8], usize) -> Vec<u32>),
        ("search of 4096 periods in 64 KiB blocks", 16 << 20, search_cpu),
    ] {
        let d = &d[..d.len().min(most) >> 16 << 16];
        println!("{name}, {} MiB:", d.len() >> 20);
        let want = cpu(d, 8);
        for threads in [1, 8] {
            let t = (0..5)
                .map(|_| {
                    let t = Instant::now();
                    assert!(cpu(d, threads) == want);
                    t.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            println!("  processor, {threads} threads: {:.1} ms", median(t));
        }
        let (mut up, mut run) = (Vec::new(), Vec::new());
        for _ in 0..5 {
            let (got, t) = if most == 64 << 20 { gpu.hash(d)? } else { gpu.search(d)? };
            assert!(got == want, "the GPU gives other results");
            up.push(t.upload.as_secs_f64() * 1e3);
            run.push(t.compute.as_secs_f64() * 1e3);
        }
        println!("  GPU: upload {:.1} ms, compute and read back {:.1} ms, same results", median(up), median(run));
    }
    Ok(())
}
