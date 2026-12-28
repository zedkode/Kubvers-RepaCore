mod analyze;
mod archive;
mod baseline;
mod bench;
mod generate;
mod lab;
mod progress;
mod resources;

use anyhow::{Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use repacore_core::io::{Mapped, first_difference, hex, sha256};
use repacore_experimental::{Config, Level, Parts};
use resources::{Resources, parse_duration, parse_size};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Parser)]
#[command(name = "repacore", version, about = "Kubvers RepaCore: offline lossless compression research engine")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Compress a file into a .krc archive
    Compress(CompressArgs),
    /// Rebuild the original file from a .krc archive
    Decompress {
        input: PathBuf,
        /// Destination, or - for standard output
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        force: bool,
        /// Reference database of a shared archive
        #[arg(long)]
        base: Option<PathBuf>,
        #[command(flatten)]
        res: Resources,
    },
    /// Show what a file consists of and which algorithms may help; writes nothing
    Analyze {
        input: PathBuf,
        /// Search for periods on the graphics processor (needs a build with --features gpu)
        #[arg(long, conflicts_with = "cpu_only")]
        gpu: bool,
        /// Search for periods on the processor (the default)
        #[arg(long)]
        cpu_only: bool,
        #[command(flatten)]
        res: Resources,
    },
    /// Compare two files byte by byte and by SHA-256
    Verify { original: PathBuf, restored: PathBuf },
    /// Show the structure of an archive
    Inspect { input: PathBuf },
    /// Measure methods on files, each in its own process, and append the rows to a JSON-lines file
    Benchmark {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// `classic`, `experimental[:LEVEL[:PART+PART]]` (parts switched off), or a reference codec
        #[arg(long, value_delimiter = ',', default_value = "classic,experimental:normal")]
        algorithms: Vec<String>,
        /// Both engines at every level and all reference codecs
        #[arg(long)]
        all_engines: bool,
        /// Label stored with the rows, e.g. mp4 or text
        #[arg(long, default_value = "file")]
        kind: String,
        #[arg(long, default_value_t = 3)]
        repeat: u32,
        /// Where the rows are appended
        #[arg(long)]
        json: Option<PathBuf>,
        /// Directory for the temporary archives
        #[arg(long)]
        work: Option<PathBuf>,
        #[command(flatten)]
        res: Resources,
    },
    /// Benchmark the files of a directory, except those still being written
    BenchmarkDirectory {
        dir: PathBuf,
        #[arg(long)]
        recursive: bool,
        #[arg(long, value_parser = parse_size, default_value = "1G")]
        max_size: u64,
        #[arg(long, value_delimiter = ',', default_value = "classic,experimental:normal,zstd:19")]
        algorithms: Vec<String>,
        #[arg(long, default_value_t = 1)]
        repeat: u32,
        #[arg(long)]
        json: Option<PathBuf>,
        #[command(flatten)]
        res: Resources,
    },
    /// Compare methods on one file, one run each
    Compare {
        input: PathBuf,
        #[arg(long, value_delimiter = ',', default_value = "classic,experimental,zstd,lzma,brotli")]
        algorithms: Vec<String>,
        #[command(flatten)]
        res: Resources,
    },
    /// Search for better engine settings on one part of the data and judge them on another
    Research {
        input: PathBuf,
        #[arg(long, default_value_t = 20)]
        iterations: u32,
        #[arg(long, value_parser = parse_duration, default_value = "10m")]
        time_budget: Duration,
        /// Files never used for the search; without them every other megabyte of the input is held back
        #[arg(long, value_delimiter = ',')]
        validation: Vec<PathBuf>,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Where every trial is appended, also the failed ones
        #[arg(long)]
        json: Option<PathBuf>,
        #[command(flatten)]
        res: Resources,
    },
    /// Work with a reference database
    #[command(subcommand)]
    Database(Database),
    /// Turn benchmark rows into a table
    Report {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(long, value_enum, default_value = "markdown")]
        format: Format,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Write deterministic synthetic test data
    #[command(hide = true)]
    Generate {
        #[arg(long)]
        kind: generate::Kind,
        #[arg(long, value_parser = parse_size)]
        size: u64,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Run a reference compressor (used by the benchmark)
    #[command(hide = true)]
    Codec { algorithm: String, direction: baseline::Direction, input: PathBuf, output: PathBuf },
}

#[derive(Subcommand)]
enum Database {
    /// Size and contents
    Stats { dir: PathBuf },
    /// Decode everything and check it
    Verify { dir: PathBuf },
    /// Rewrite a shared archive so that it no longer needs the database
    Export {
        archive: PathBuf,
        #[arg(long)]
        base: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        force: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Markdown,
    Csv,
    Json,
}

#[derive(Clone, Copy, ValueEnum, PartialEq)]
enum Engine {
    Classic,
    Experimental,
}

#[derive(Clone, Copy, ValueEnum, PartialEq)]
enum Mode {
    /// The archive holds everything
    Standalone,
    /// New data goes to a reference database, which the archive then needs
    Shared,
}

#[derive(Clone, Copy, ValueEnum)]
enum LevelArg {
    Fast,
    Normal,
    Maximum,
}

#[derive(Args)]
struct CompressArgs {
    input: PathBuf,
    #[arg(short, long)]
    output: Option<PathBuf>,
    #[arg(long, value_enum, default_value = "experimental")]
    engine: Engine,
    /// Decode the finished archive and compare it with the input (the default)
    #[arg(long, overrides_with = "no_verify")]
    verify: bool,
    /// Do not decode the finished archive again
    #[arg(long)]
    no_verify: bool,
    #[arg(long)]
    force: bool,
    #[arg(long, value_enum, default_value = "standalone")]
    mode: Mode,
    /// Directory of the reference database for --mode shared
    #[arg(long, required_if_eq("mode", "shared"))]
    base: Option<PathBuf>,
    #[command(flatten)]
    classic: ClassicArgs,
    #[command(flatten)]
    experimental: ExperimentalArgs,
    #[command(flatten)]
    res: Resources,
}

#[derive(Args, Clone)]
struct ExperimentalArgs {
    #[arg(long, value_enum, default_value = "normal")]
    level: LevelArg,
    /// Algorithms to switch on in addition to those of the level
    #[arg(long, value_delimiter = ',', value_parser = Parts::named)]
    enable: Vec<Parts>,
    /// Algorithms to switch off
    #[arg(long, value_delimiter = ',', value_parser = Parts::named)]
    disable: Vec<Parts>,
    /// Use only these algorithms
    #[arg(long, value_delimiter = ',', value_parser = Parts::named)]
    only: Vec<Parts>,
    /// Average deduplication segment, a power of two
    #[arg(long, value_parser = parse_size)]
    chunk: Option<u64>,
    /// Largest literal leaf
    #[arg(long, value_parser = parse_size)]
    block: Option<u64>,
    /// Largest video leaf
    #[arg(long, value_parser = parse_size)]
    segment: Option<u64>,
    /// Segments of fixed length instead of content-defined ones
    #[arg(long)]
    fixed_segments: bool,
}

impl ExperimentalArgs {
    fn config(&self, res: &Resources) -> Config {
        let level = match self.level {
            LevelArg::Fast => Level::Fast,
            LevelArg::Normal => Level::Normal,
            LevelArg::Maximum => Level::Maximum,
        };
        let mut c = Config::new(level, res.threads());
        if !self.only.is_empty() {
            c.parts = Parts::NONE;
        }
        c.parts = self.only.iter().chain(&self.enable).fold(c.parts, |p, &x| p.with(x));
        c.parts = self.disable.iter().fold(c.parts, |p, &x| p.without(x));
        let set = |to: &mut usize, v: Option<u64>| *to = v.map_or(*to, |v| v as usize);
        set(&mut c.chunk, self.chunk);
        set(&mut c.block, self.block);
        set(&mut c.segment, self.segment);
        if self.fixed_segments {
            c.cutting = repacore_dag::chunk::Cutting::Fixed;
        }
        c.deadline = res.deadline();
        c.memory = res.memory_limit;
        // Each thread holds one leaf, its coded forms and the models.
        c.threads = c.threads.min((res.memory_limit as usize / (c.segment.max(c.block) * 6 + (192 << 20))).max(1));
        c
    }
}

#[derive(Args, Clone)]
struct ClassicArgs {
    /// Classic: width of an elementary value (1, 4, 8, 16, 24, 32); default from the content
    #[arg(long)]
    symbol_bits: Option<u32>,
    /// Classic: pixel geometry as WIDTHxHEIGHT, with optional header bytes as WIDTHxHEIGHT+N
    #[arg(long, value_parser = parse_geometry)]
    image: Option<(u32, u32, u64)>,
    /// Classic: blocks per strip (64 in the patent, 61 for unpadded 976-pixel lines)
    #[arg(long)]
    strip_blocks: Option<u32>,
    /// Classic: also use "2 = 1 - 20" of the earlier patent NL1005930C2
    #[arg(long)]
    offset_frames: bool,
}

fn parse_geometry(s: &str) -> Result<(u32, u32, u64), String> {
    let (dim, header) = s.split_once('+').unwrap_or((s, "0"));
    let parsed = dim.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?, header.parse().ok()?)));
    parsed.ok_or_else(|| format!("bad geometry: {s}"))
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Compress(a) => archive::compress(&a),
        Cmd::Decompress { input, output, force, base, res } => {
            archive::decompress(&input, &output, force, base.as_deref(), &res)
        }
        Cmd::Analyze { input, gpu, cpu_only: _, res } => analyze::run(&input, gpu, res.threads()),
        Cmd::Verify { original, restored } => {
            if let Some(at) = first_difference(&original, &restored)? {
                bail!("FAILED: files differ, first difference at byte {at}");
            }
            let (a, b) = (sha256(&Mapped::open(&original)?), sha256(&Mapped::open(&restored)?));
            if a != b {
                bail!("FAILED: SHA-256 differs");
            }
            println!("IDENTICAL, sha256 {}", hex(&a));
            Ok(())
        }
        Cmd::Inspect { input } => archive::inspect(&input),
        Cmd::Benchmark { inputs, algorithms, all_engines, kind, repeat, json, work, res } => {
            let methods = if all_engines { bench::ALL.map(String::from).to_vec() } else { algorithms };
            bench::table(&inputs, &methods, &kind, repeat, json.as_deref(), work, &res)
        }
        Cmd::BenchmarkDirectory { dir, recursive, max_size, algorithms, repeat, json, res } => {
            let files = bench::files(&dir, recursive, max_size)?;
            bench::table(&files, &algorithms, "director", repeat, json.as_deref(), None, &res)
        }
        Cmd::Compare { input, algorithms, res } => bench::table(&[input], &algorithms, "file", 1, None, None, &res),
        Cmd::Research { input, iterations, time_budget, validation, seed, json, res } => {
            lab::run(&input, &validation, iterations, time_budget, seed, json.as_deref(), &res)
        }
        Cmd::Database(d) => archive::database(&d),
        Cmd::Report { inputs, format, output } => {
            let rows = inputs.iter().map(|i| bench::read(i)).collect::<Result<Vec<_>>>()?.concat();
            let text = match format {
                Format::Markdown => bench::markdown(&rows),
                Format::Csv => bench::csv(&rows),
                Format::Json => serde_json::to_string_pretty(&rows)?,
            };
            match output {
                Some(o) => std::fs::write(o, text)?,
                None => print!("{text}"),
            }
            Ok(())
        }
        Cmd::Generate { kind, size, output } => generate::write(kind, size, &output),
        Cmd::Codec { algorithm, direction, input, output } => baseline::run(&algorithm, direction, &input, &output),
    }
}
