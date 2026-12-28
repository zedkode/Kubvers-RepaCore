//! Files: read-only mapping, atomic output, SHA-256 and exact comparison.

use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

/// Maps a file read-only. Empty files, which cannot be mapped, become an empty slice.
pub enum Mapped {
    Empty,
    Map(memmap2::Mmap),
}

impl Mapped {
    pub fn open(path: &Path) -> Result<Self> {
        let f = File::open(path)?;
        if !f.metadata()?.is_file() {
            return Err(Error::Unsupported(format!("{} is not a regular file", path.display())));
        }
        if f.metadata()?.len() == 0 {
            return Ok(Self::Empty);
        }
        // SAFETY: the mapping is read-only. A file changed by another process while mapped could
        // yield torn data; the SHA-256 stored in the archive is checked on every decompression.
        Ok(Self::Map(unsafe { memmap2::Mmap::map(&f)? }))
    }
}

impl std::ops::Deref for Mapped {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Self::Empty => &[],
            Self::Map(m) => m,
        }
    }
}

/// Writes to a temporary sibling and renames it into place only on `commit`.
pub struct AtomicFile {
    tmp: PathBuf,
    dest: PathBuf,
    file: Option<BufWriter<File>>,
}

impl AtomicFile {
    /// Refuses to replace an existing file unless `force` is set.
    pub fn create(dest: &Path, force: bool) -> Result<Self> {
        if !force && dest.exists() {
            return Err(Error::Unsupported(format!("{} already exists (use --force to replace it)", dest.display())));
        }
        let name =
            dest.file_name().ok_or_else(|| Error::Unsupported(format!("{} has no file name", dest.display())))?;
        let mut tmp_name = std::ffi::OsString::from(".");
        tmp_name.push(name);
        tmp_name.push(format!(".{}.tmp", std::process::id()));
        let tmp = dest.with_file_name(tmp_name);
        let f = OpenOptions::new().read(true).write(true).create_new(true).open(&tmp)?;
        Ok(Self { tmp, dest: dest.into(), file: Some(BufWriter::with_capacity(1 << 20, f)) })
    }

    pub fn writer(&mut self) -> &mut BufWriter<File> {
        self.file.as_mut().expect("file is open until commit")
    }

    /// The file so far, for checking it before it takes its final name.
    pub fn written(&mut self) -> Result<&Path> {
        self.writer().flush()?;
        Ok(&self.tmp)
    }

    /// Gives a file that failed its check another name, so that it can be examined.
    pub fn keep_as(mut self, other: &Path) -> Result<()> {
        self.dest = other.into();
        self.commit()
    }

    pub fn commit(mut self) -> Result<()> {
        if let Some(w) = self.file.take() {
            let f = w.into_inner().map_err(|e| Error::Io(e.into_error()))?;
            f.sync_all()?;
            std::fs::rename(&self.tmp, &self.dest)?;
            sync_dir(&self.dest)?;
        }
        self.tmp = PathBuf::new();
        Ok(())
    }
}

/// Makes a rename of `file` survive a power failure.
pub fn sync_dir(file: &Path) -> Result<()> {
    let dir = file.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    Ok(File::open(dir)?.sync_all()?)
}

impl Drop for AtomicFile {
    fn drop(&mut self) {
        if !self.tmp.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// SHA-256 over output as it is produced.
#[derive(Default)]
pub struct Hasher(Sha256);

impl Hasher {
    pub fn update(&mut self, b: &[u8]) {
        self.0.update(b);
    }
    pub fn finish(self) -> [u8; 32] {
        self.0.finalize().into()
    }
}

/// Offset of the first difference, or `None` when both files are identical.
pub fn first_difference(a: &Path, b: &Path) -> Result<Option<u64>> {
    let (mut fa, mut fb) = (File::open(a)?, File::open(b)?);
    let (mut ba, mut bb) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    let mut at = 0u64;
    loop {
        let (na, nb) = (fill(&mut fa, &mut ba)?, fill(&mut fb, &mut bb)?);
        let n = na.min(nb);
        if ba[..n] != bb[..n] {
            let i = (0..n).find(|&i| ba[i] != bb[i]).unwrap_or(n);
            return Ok(Some(at + i as u64));
        }
        if na != nb {
            return Ok(Some(at + n as u64));
        }
        if n == 0 {
            return Ok(None);
        }
        at += n as u64;
    }
}

fn fill(f: &mut File, buf: &mut [u8]) -> Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}
