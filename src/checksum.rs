//! SHA-256 checksum files created by MCommander and compatible tools.

use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Ok,
    Missing,
    ReadError,
    Mismatch,
    Invalid,
}

impl Status {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Missing => "Not found",
            Self::ReadError => "Read error",
            Self::Mismatch => "Wrong checksum",
            Self::Invalid => "Invalid entry",
        }
    }
}

pub(crate) struct ManifestReport {
    pub title: String,
    pub rows: Vec<(Status, String)>,
}

#[derive(Default)]
pub(crate) struct Report {
    pub manifests: Vec<ManifestReport>,
    pub ok: usize,
    pub missing: usize,
    pub read_errors: usize,
    pub mismatches: usize,
    pub invalid: usize,
}

impl Report {
    pub(crate) fn errors(&self) -> usize {
        self.missing + self.read_errors + self.mismatches + self.invalid
    }
}

pub(crate) fn is_manifest(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("sha256"))
        || path.file_name().is_some_and(|name| name.eq_ignore_ascii_case("SHA256SUMS"))
}

pub(crate) fn sha256_file(path: &Path, cancel: Option<&AtomicBool>) -> io::Result<String> {
    let mut file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Expected a regular file"));
    }
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(format!("{:x}", hash.finalize()));
        }
        hash.update(&buf[..n]);
    }
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse_line(line: &str) -> Option<(&str, &str)> {
    // GNU-style hash first, preserving spaces inside the filename.
    if let Some((hash, name)) = line.split_once([' ', '\t'])
        && is_sha256(hash)
    {
        let name = name.strip_prefix(['*', ' ']).unwrap_or(name);
        return (!name.is_empty()).then_some((name, hash));
    }
    // Tagged format, or the filename-first format also accepted by Total Commander.
    if let Some((name, hash)) = line.strip_prefix("SHA256 (").and_then(|line| line.rsplit_once(") = ")) {
        return (!name.is_empty() && is_sha256(hash)).then_some((name, hash));
    }
    let (name, hash) = line.rsplit_once([' ', '\t'])?;
    (!name.is_empty() && is_sha256(hash)).then_some((name, hash))
}

fn check_line(dir: &Path, line: &str, number: usize, cancel: &AtomicBool) -> (Status, String) {
    let Some((name, expected)) = parse_line(line) else {
        return (Status::Invalid, format!("Line {number}: expected a SHA-256 digest and a filename"));
    };
    let relative = Path::new(name);
    let relative_path = relative.components().all(|part| match part {
        // Win32 can normalize component names ending in spaces or dots.
        Component::Normal(segment) => !segment.to_string_lossy().ends_with([' ', '.']),
        Component::CurDir => true,
        _ => false,
    });
    if name.contains([':', '\0']) || !relative_path {
        return (Status::Invalid, format!("Line {number}: expected a relative filename in the checksum folder ({name})"));
    }
    match sha256_file(&dir.join(relative), Some(cancel)) {
        Ok(actual) if expected.eq_ignore_ascii_case(&actual) => (Status::Ok, name.into()),
        Ok(_) => (Status::Mismatch, name.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (Status::Missing, name.into()),
        Err(e) => (Status::ReadError, format!("{name}: {e}")),
    }
}

/// Returns no report if the user closed the running check.
pub(crate) fn verify(paths: &[PathBuf], cancel: &AtomicBool) -> Option<Report> {
    let mut report = Report::default();
    for path in paths {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let title = path.display().to_string();
        let mut rows = Vec::new();
        match fs::read(path) {
            Ok(bytes) => {
                let text = crate::ini::decode_tc_text(&bytes, windows::Win32::Globalization::CP_ACP);
                let dir = path.parent().unwrap_or_else(|| Path::new("."));
                for (i, line) in text.lines().enumerate() {
                    if cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    let start = line.trim_start();
                    if !start.is_empty() && !start.starts_with([';', '#']) {
                        rows.push(check_line(dir, line, i + 1, cancel));
                    }
                }
                if rows.is_empty() {
                    rows.push((Status::Invalid, "No checksum entries found".into()));
                }
            }
            Err(e) => rows.push((Status::ReadError, e.to_string())),
        }
        for (status, _) in &rows {
            match status {
                Status::Ok => report.ok += 1,
                Status::Missing => report.missing += 1,
                Status::ReadError => report.read_errors += 1,
                Status::Mismatch => report.mismatches += 1,
                Status::Invalid => report.invalid += 1,
            }
        }
        report.manifests.push(ManifestReport { title, rows });
    }
    (!cancel.load(Ordering::Relaxed)).then_some(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn verifies_multiple_manifests_relative_to_their_own_directories() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let sub = dir.join("sub");
        fs::create_dir(&sub).unwrap();
        let file = dir.join("файл с пробелами.txt");
        fs::write(&file, b"abc").unwrap();
        assert_eq!(sha256_file(&file, None).unwrap(), ABC);
        fs::write(sub.join("файл с пробелами.txt"), b"changed").unwrap();
        let first = dir.join("a.SHA256");
        let second = sub.join("SHA256SUMS");
        let upper = ABC.to_ascii_uppercase();
        fs::write(&first, format!("\u{feff}; Comment\r\n{upper} *файл с пробелами.txt\r\n{ABC}  missing file.txt\r\n{ABC} *sub\r\n")).unwrap();
        fs::write(&second, format!("файл с пробелами.txt {ABC}\n{ABC} *../файл с пробелами.txt\n{ABC} *.. /file.txt\ninvalid\n")).unwrap();

        assert!(is_manifest(&first) && is_manifest(&second));
        let report = verify(&[first, second], &AtomicBool::new(false)).unwrap();
        assert_eq!((report.ok, report.missing, report.read_errors, report.mismatches, report.invalid), (1, 1, 1, 1, 3));
        assert_eq!(report.errors(), 6);
    }

    #[test]
    fn reports_empty_and_unreadable_manifests_and_honors_cancel() {
        let temp = tempfile::tempdir().unwrap();
        let empty = temp.path().join("empty.sha256");
        let missing = temp.path().join("missing.sha256");
        fs::write(&empty, "# no entries\n").unwrap();
        let paths = [empty, missing];
        let report = verify(&paths, &AtomicBool::new(false)).unwrap();
        assert_eq!((report.ok, report.invalid, report.read_errors), (0, 1, 1));
        assert!(verify(&paths, &AtomicBool::new(true)).is_none());
    }
}
