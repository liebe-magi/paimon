use crate::profile;
use sha2::{Digest, Sha256};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
};
use thiserror::Error;

const PAIMON_SKILL: &str = include_str!("../.agents/skills/paimon/SKILL.md");
const DREAMING_SKILL: &str = include_str!("../.agents/skills/paimon-dreaming/SKILL.md");

#[derive(Debug, Error)]
pub enum Error {
    #[error("未対応の Skill 名です（指定可能: paimon, dreaming）")]
    Unknown,
    #[error("{0}: {1}")]
    Io(PathBuf, #[source] io::Error),
    #[error("{0}: 通常ファイルが必要です")]
    File(PathBuf),
    #[error("{path}: Skill が一致しません（{name}、期待 {expected}、実際 {actual}）")]
    Mismatch {
        name: &'static str,
        path: PathBuf,
        expected: String,
        actual: String,
    },
}

pub fn revision(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn embedded(name: &str) -> Result<(&'static str, &'static str), Error> {
    match name {
        "paimon" => Ok(("paimon", PAIMON_SKILL)),
        "dreaming" | "paimon-dreaming" => Ok(("paimon-dreaming", DREAMING_SKILL)),
        _ => Err(Error::Unknown),
    }
}

pub fn show(name: &str, with_revision: bool) -> Result<String, Error> {
    let (_, markdown) = embedded(name)?;
    if with_revision {
        Ok(format!("{}\n{markdown}", revision(markdown.as_bytes())))
    } else {
        Ok(markdown.to_owned())
    }
}

pub fn check(path: &Path, name: &str) -> Result<String, Error> {
    let (canonical, markdown) = embedded(name)?;
    let mut file = profile::open_document(path).map_err(|e| Error::Io(path.into(), e))?;
    let meta = file.metadata().map_err(|e| Error::Io(path.into(), e))?;
    if !meta.is_file() {
        return Err(Error::File(path.into()));
    }
    let mut actual_bytes = Vec::new();
    file.read_to_end(&mut actual_bytes)
        .map_err(|e| Error::Io(path.into(), e))?;
    let expected = revision(markdown.as_bytes());
    let actual = revision(&actual_bytes);
    if actual != expected {
        return Err(Error::Mismatch {
            name: canonical,
            path: path.into(),
            expected,
            actual,
        });
    }
    Ok(format!(
        "Skill は一致しています（{canonical}: {expected}）\n"
    ))
}
