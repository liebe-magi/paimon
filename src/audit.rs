use crate::profile;
use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, open, openat, statat};
use std::{
    collections::HashSet,
    fs::File,
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::Path,
};
use thiserror::Error;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub label: String,
    pub line: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub label: String,
    pub reason: String,
}

#[derive(Debug, Default)]
pub struct Report {
    pub hits: Vec<Hit>,
    pub skipped: Vec<Skipped>,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("点検する語を1つ以上指定してください（空文字・空白のみ・改行・NUL は不可）")]
    InvalidTerm,
    #[error("irminsul forget --dry-run --audit-terms の JSON を標準入力で指定してください")]
    InvalidPreview,
    #[error("点検対象のプロファイルを読み込めません。構成は paimon check で確認してください")]
    InvalidProfile,
    #[error("{0}: {1}")]
    Io(String, #[source] io::Error),
    #[error("{}", format_report(.0))]
    Findings(Report),
}

fn format_report(report: &Report) -> String {
    let mut sections = Vec::new();
    if !report.hits.is_empty() {
        let mut section = format!("残存が見つかりました（{} 件）:", report.hits.len());
        for hit in &report.hits {
            if let Some(line) = hit.line {
                section.push_str(&format!("\n  {}:{}", hit.label, line));
            } else {
                section.push_str(&format!("\n  {}（名前）", hit.label));
            }
        }
        sections.push(section);
    }
    if !report.skipped.is_empty() {
        let mut section = format!(
            "点検できなかった項目があります（{} 件）:",
            report.skipped.len()
        );
        for item in &report.skipped {
            section.push_str(&format!("\n  {}: {}", item.label, item.reason));
        }
        sections.push(section);
    }
    sections.join("\n")
}

// Irminsul 側の検索正規化（NFKC + 小文字化）に揃える。
fn normalize(s: &str) -> String {
    s.nfkc().collect::<String>().to_lowercase()
}

pub fn read_forget_preview(input: impl Read) -> Result<Vec<String>, Error> {
    #[derive(serde::Deserialize)]
    struct Preview {
        dry_run: bool,
        audit_terms: Vec<String>,
    }
    let preview: Preview = serde_json::from_reader(input).map_err(|_| Error::InvalidPreview)?;
    if !preview.dry_run || preview.audit_terms.is_empty() {
        return Err(Error::InvalidPreview);
    }
    Ok(preview.audit_terms)
}

fn prepare_terms(terms: &[String]) -> Result<Vec<String>, Error> {
    if terms.is_empty() {
        return Err(Error::InvalidTerm);
    }
    let mut prepared = Vec::with_capacity(terms.len());
    for term in terms {
        if term.contains(['\0', '\n', '\r']) {
            return Err(Error::InvalidTerm);
        }
        let normalized = normalize(term.trim());
        if normalized.is_empty() {
            return Err(Error::InvalidTerm);
        }
        if let Ok(id) = uuid::Uuid::try_parse(&normalized) {
            // Irminsul が受理するハイフンあり・なしを同じ参照として点検する。
            prepared.push(id.hyphenated().to_string());
            prepared.push(id.simple().to_string());
        }
        prepared.push(normalized);
    }
    prepared.sort_unstable();
    prepared.dedup();
    Ok(prepared)
}

fn contains_term(text: &str, terms: &[String]) -> bool {
    let normalized = normalize(text);
    terms.iter().any(|needle| normalized.contains(needle))
}

fn safe_label(path: &str, terms: &[String]) -> String {
    const HIDDEN: &str = "[伏字]";
    // パスの区切りを跨ぐ検索語は、パス全体を伏せる。
    let normalized = normalize(path);
    if terms
        .iter()
        .any(|term| term.contains('/') && normalized.contains(term))
    {
        return HIDDEN.to_owned();
    }
    path.split('/')
        .map(|part| {
            if contains_term(part, terms) {
                HIDDEN
            } else {
                part
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn scan_text(label: &str, body: &str, terms: &[String], hits: &mut Vec<Hit>) {
    for (idx, line) in body.lines().enumerate() {
        if contains_term(line, terms) {
            hits.push(Hit {
                label: label.to_owned(),
                line: Some(idx + 1),
            });
        }
    }
}

fn read_regular_at(dir: &File, name: &str) -> Result<(String, (u64, u64)), String> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let mut file = File::from(
        openat(dir, name, flags, Mode::empty()).map_err(|e| io::Error::from(e).to_string())?,
    );
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("通常ファイルではありません".to_owned());
    }
    let mut body = String::new();
    file.read_to_string(&mut body).map_err(|e| e.to_string())?;
    Ok((body, (meta.dev(), meta.ino())))
}

fn should_skip_entry(rel: &str) -> bool {
    // 私有 Git 履歴は削除対象外として報告境界で案内し、Dreaming の排他ロックおよび一時ファイルは対象外とする。
    rel == ".git"
        || rel == "dreaming/.lock"
        || (rel.starts_with("dreaming/.lock-") && rel.ends_with(".tmp"))
}

fn scan_dir(
    dir: &File,
    rel_prefix: &str,
    terms: &[String],
    scanned_inodes: &mut HashSet<(u64, u64)>,
    report: &mut Report,
) {
    let mut names = Vec::new();
    let entries = match Dir::read_from(dir) {
        Ok(entries) => entries,
        Err(e) => {
            report.skipped.push(Skipped {
                label: if rel_prefix.is_empty() {
                    ".".to_owned()
                } else {
                    safe_label(rel_prefix, terms)
                },
                reason: io::Error::from(e).to_string(),
            });
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                report.skipped.push(Skipped {
                    label: if rel_prefix.is_empty() {
                        ".".to_owned()
                    } else {
                        safe_label(rel_prefix, terms)
                    },
                    reason: io::Error::from(e).to_string(),
                });
                continue;
            }
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if matches!(name.as_str(), "." | "..") {
            continue;
        }
        names.push(name);
    }
    names.sort();
    for name in names {
        let rel = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{rel_prefix}/{name}")
        };
        if should_skip_entry(&rel) {
            continue;
        }
        let label = safe_label(&rel, terms);
        // 親ディレクトリの名前だけが一致した場合は、子ごとにその一致を数えない。
        let normalized_path = normalize(&rel);
        let normalized_parent = normalize(rel_prefix);
        if contains_term(&name, terms)
            || terms.iter().any(|term| {
                term.contains('/')
                    && normalized_path.contains(term)
                    && !normalized_parent.contains(term)
            })
        {
            report.hits.push(Hit {
                label: label.clone(),
                line: None,
            });
        }
        let meta = match statat(dir, name.as_str(), AtFlags::SYMLINK_NOFOLLOW) {
            Ok(meta) => meta,
            Err(e) => {
                report.skipped.push(Skipped {
                    label,
                    reason: io::Error::from(e).to_string(),
                });
                continue;
            }
        };
        match FileType::from_raw_mode(meta.st_mode) {
            FileType::RegularFile => match read_regular_at(dir, &name) {
                Ok((body, file_id)) => {
                    scanned_inodes.insert(file_id);
                    scan_text(&label, &body, terms, &mut report.hits);
                }
                Err(reason) => report.skipped.push(Skipped { label, reason }),
            },
            FileType::Directory => {
                let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
                match openat(dir, name.as_str(), flags, Mode::empty()) {
                    Ok(sub) => scan_dir(&File::from(sub), &rel, terms, scanned_inodes, report),
                    Err(e) => report.skipped.push(Skipped {
                        label,
                        reason: io::Error::from(e).to_string(),
                    }),
                }
            }
            _ => report.skipped.push(Skipped {
                label,
                reason: "シンボリックリンクまたは非対応エントリのため未点検".to_owned(),
            }),
        }
    }
}

fn scan_output(
    path: &Path,
    terms: &[String],
    scanned_inodes: &HashSet<(u64, u64)>,
    report: &mut Report,
) {
    let raw_path = path.to_string_lossy();
    let label = format!("output:{}", safe_label(&raw_path, terms));
    let name_matched = contains_term(&raw_path, terms);
    let mut file = match profile::open_document(path) {
        Ok(file) => file,
        Err(e) => {
            if name_matched {
                report.hits.push(Hit {
                    label: label.clone(),
                    line: None,
                });
            }
            report.skipped.push(Skipped {
                label,
                reason: e.to_string(),
            });
            return;
        }
    };
    let meta = match file.metadata() {
        Ok(meta) => meta,
        Err(e) => {
            if name_matched {
                report.hits.push(Hit {
                    label: label.clone(),
                    line: None,
                });
            }
            report.skipped.push(Skipped {
                label,
                reason: e.to_string(),
            });
            return;
        }
    };
    if !meta.is_file() {
        if name_matched {
            report.hits.push(Hit {
                label: label.clone(),
                line: None,
            });
        }
        report.skipped.push(Skipped {
            label,
            reason: "通常ファイルではありません".to_owned(),
        });
        return;
    }
    // --output がプロファイル内の同一ファイルを指す場合は、名前・本文とも二重計上を避ける。
    if scanned_inodes.contains(&(meta.dev(), meta.ino())) {
        return;
    }
    if name_matched {
        report.hits.push(Hit {
            label: label.clone(),
            line: None,
        });
    }
    let mut body = String::new();
    if let Err(e) = file.read_to_string(&mut body) {
        report.skipped.push(Skipped {
            label,
            reason: e.to_string(),
        });
        return;
    }
    scan_text(&label, &body, terms, &mut report.hits);
}

pub fn run(root: &Path, terms: &[String], output: Option<&Path>) -> Result<(), Error> {
    let prepared = prepare_terms(terms)?;
    // 通常のプロファイルエラーに含まれる生のパスは点検結果に混ぜない。
    profile::check(root).map_err(|_| Error::InvalidProfile)?;
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let root_fd = File::from(
        open(root.components().as_path(), flags, Mode::empty())
            .map_err(|e| Error::Io(safe_label(&root.to_string_lossy(), &prepared), e.into()))?,
    );

    let mut report = Report::default();
    let mut scanned_inodes = HashSet::new();
    scan_dir(&root_fd, "", &prepared, &mut scanned_inodes, &mut report);
    if let Some(path) = output {
        scan_output(path, &prepared, &scanned_inodes, &mut report);
    }

    if report.hits.is_empty() && report.skipped.is_empty() {
        Ok(())
    } else {
        Err(Error::Findings(report))
    }
}
