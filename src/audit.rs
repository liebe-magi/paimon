use crate::profile;
use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, open, openat, statat};
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};
use thiserror::Error;

const ROOT_FILES: &[&str] = &[
    "paimon.toml",
    "IDENTITY.md",
    "SOUL.md",
    "AGENTS.md",
    "USER.md",
    "MEMORY.md",
];

const SCAN_DIRS: &[&str] = &[
    "memory/index",
    "memory/working",
    "dreaming/reports",
    "dreaming/proposals",
    "skills",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub path: String,
    pub line: usize,
    pub term: String,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("点検する語を1つ以上指定してください（空白のみや NUL は不可）")]
    InvalidTerm,
    #[error("{0}: {1}")]
    Io(PathBuf, #[source] io::Error),
    #[error("{0}: シンボリックリンクでない通常ファイルまたはディレクトリが必要です")]
    UnsupportedEntry(PathBuf),
    #[error("{}", format_hits(.0))]
    Found(Vec<Hit>),
}

fn format_hits(hits: &[Hit]) -> String {
    let mut out = format!("残存が見つかりました（{} 件）:", hits.len());
    for hit in hits {
        out.push_str(&format!("\n  {}:{} ({})", hit.path, hit.line, hit.term));
    }
    out
}

fn prepare_terms(terms: &[String]) -> Result<Vec<(String, String)>, Error> {
    if terms.is_empty() {
        return Err(Error::InvalidTerm);
    }
    let mut prepared = Vec::with_capacity(terms.len());
    for term in terms {
        let trimmed = term.trim();
        if trimmed.is_empty() || trimmed.contains('\0') {
            return Err(Error::InvalidTerm);
        }
        let lower = trimmed.to_lowercase();
        if !prepared.iter().any(|(_, existing)| existing == &lower) {
            prepared.push((trimmed.to_owned(), lower));
        }
    }
    Ok(prepared)
}

// 削除済み情報の本文を出力に複製しないよう、一致したパス・行番号・検索語だけを記録する。
fn scan_text(label: &str, body: &str, terms: &[(String, String)], hits: &mut Vec<Hit>) {
    for (idx, line) in body.lines().enumerate() {
        let lower = line.to_lowercase();
        for (display, needle) in terms {
            if lower.contains(needle) {
                hits.push(Hit {
                    path: label.to_owned(),
                    line: idx + 1,
                    term: display.clone(),
                });
            }
        }
    }
}

fn read_regular_at(dir: &File, name: &str, display: &Path) -> Result<String, Error> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let mut file = File::from(
        openat(dir, name, flags, Mode::empty()).map_err(|e| Error::Io(display.into(), e.into()))?,
    );
    let meta = file.metadata().map_err(|e| Error::Io(display.into(), e))?;
    if !meta.is_file() {
        return Err(Error::UnsupportedEntry(display.into()));
    }
    let mut body = String::new();
    file.read_to_string(&mut body)
        .map_err(|e| Error::Io(display.into(), e))?;
    Ok(body)
}

fn open_dir_at(dir: &File, rel: &str, display: &Path) -> Result<File, Error> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let mut current = dir.try_clone().map_err(|e| Error::Io(display.into(), e))?;
    for part in rel.split('/') {
        let next = openat(&current, part, flags, Mode::empty())
            .map_err(|e| Error::Io(display.into(), e.into()))?;
        current = File::from(next);
    }
    Ok(current)
}

fn scan_dir(
    dir: &File,
    rel_prefix: &str,
    terms: &[(String, String)],
    hits: &mut Vec<Hit>,
) -> Result<(), Error> {
    let mut names = Vec::new();
    for entry in Dir::read_from(dir).map_err(|e| Error::Io(PathBuf::from(rel_prefix), e.into()))? {
        let entry = entry.map_err(|e| Error::Io(PathBuf::from(rel_prefix), e.into()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if matches!(name.as_str(), "." | "..") {
            continue;
        }
        names.push(name);
    }
    names.sort();
    for name in names {
        let rel = format!("{rel_prefix}/{name}");
        let display = PathBuf::from(&rel);
        let meta = statat(dir, name.as_str(), AtFlags::SYMLINK_NOFOLLOW)
            .map_err(|e| Error::Io(display.clone(), e.into()))?;
        match FileType::from_raw_mode(meta.st_mode) {
            FileType::RegularFile => {
                let body = read_regular_at(dir, &name, &display)?;
                scan_text(&rel, &body, terms, hits);
            }
            FileType::Directory => {
                let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
                let sub = openat(dir, name.as_str(), flags, Mode::empty())
                    .map_err(|e| Error::Io(display.clone(), e.into()))?;
                scan_dir(&File::from(sub), &rel, terms, hits)?;
            }
            _ => return Err(Error::UnsupportedEntry(display)),
        }
    }
    Ok(())
}

pub fn run(root: &Path, terms: &[String], output: Option<&Path>) -> Result<(), Error> {
    let prepared = prepare_terms(terms)?;
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let root_fd = File::from(
        open(root.components().as_path(), flags, Mode::empty())
            .map_err(|e| Error::Io(root.into(), e.into()))?,
    );

    let mut hits = Vec::new();
    for &name in ROOT_FILES {
        let body = read_regular_at(&root_fd, name, &root.join(name))?;
        scan_text(name, &body, &prepared, &mut hits);
    }
    for &rel in SCAN_DIRS {
        let dir = open_dir_at(&root_fd, rel, &root.join(rel))?;
        scan_dir(&dir, rel, &prepared, &mut hits)?;
    }
    if let Some(path) = output {
        let mut file = profile::open_document(path).map_err(|e| Error::Io(path.into(), e))?;
        let meta = file.metadata().map_err(|e| Error::Io(path.into(), e))?;
        if !meta.is_file() {
            return Err(Error::UnsupportedEntry(path.into()));
        }
        let mut body = String::new();
        file.read_to_string(&mut body)
            .map_err(|e| Error::Io(path.into(), e))?;
        let label = path.display().to_string();
        scan_text(&label, &body, &prepared, &mut hits);
    }

    if hits.is_empty() {
        Ok(())
    } else {
        Err(Error::Found(hits))
    }
}
