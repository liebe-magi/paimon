use rustix::fs::{AtFlags, Mode, OFlags, open, openat, unlinkat};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::unix::fs::MetadataExt,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use thiserror::Error;

const LOCK_FILE: &str = ".lock";

#[derive(Debug, Error)]
pub enum Error {
    #[error("dreaming: {0}")]
    Io(#[from] io::Error),
    #[error(
        "別の Dreaming が実行中です（{0}）。終了を待つか、異常終了後なら dreaming unlock --force で解除してください"
    )]
    Locked(String),
    #[error(
        "ロックのトークンが一致しません。取得したトークンを確認するか --force を指定してください"
    )]
    Conflict,
}

fn open_dreaming_dir(root: &Path) -> io::Result<File> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let root = open(root.components().as_path(), flags, Mode::empty())?;
    let dir = openat(root, "dreaming", flags, Mode::empty())?;
    Ok(dir.into())
}

fn generate_token(now_nanos: u128) -> io::Result<String> {
    let mut random = [0u8; 16];
    File::open("/dev/urandom")?.read_exact(&mut random)?;
    let digest = Sha256::new()
        .chain_update(random)
        .chain_update(std::process::id().to_le_bytes())
        .chain_update(now_nanos.to_le_bytes())
        .finalize();
    Ok(format!("{digest:x}"))
}

fn read_lock(dir: &File) -> io::Result<Option<String>> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    match openat(dir, LOCK_FILE, flags, Mode::empty()) {
        Ok(fd) => {
            let mut file = File::from(fd);
            let meta = file.metadata()?;
            if !meta.is_file() || meta.nlink() != 1 {
                return Err(io::Error::other("リンクのない通常ファイルが必要です"));
            }
            let mut body = String::new();
            file.read_to_string(&mut body)?;
            Ok(Some(body))
        }
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn describe_lock(body: &str) -> String {
    let details: Vec<_> = body
        .lines()
        .filter(|line| !line.starts_with("token="))
        .collect();
    if details.is_empty() {
        "詳細不明".to_owned()
    } else {
        details.join(", ")
    }
}

pub fn lock(root: &Path) -> Result<String, Error> {
    let dir = open_dreaming_dir(root)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let token = generate_token(now.as_nanos())?;
    let payload = format!(
        "token={token}\npid={}\nacquired_at_unix={}\n",
        std::process::id(),
        now.as_secs()
    );
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
    match openat(&dir, LOCK_FILE, flags, Mode::RUSR | Mode::WUSR) {
        Ok(fd) => {
            let mut file = File::from(fd);
            file.write_all(payload.as_bytes())?;
            file.sync_all()?;
            Ok(token)
        }
        Err(rustix::io::Errno::EXIST) => {
            let summary = read_lock(&dir)
                .ok()
                .flatten()
                .map(|b| describe_lock(&b))
                .unwrap_or_else(|| "詳細不明".to_owned());
            Err(Error::Locked(summary))
        }
        Err(e) => Err(Error::Io(e.into())),
    }
}

pub fn unlock(root: &Path, token: Option<&str>, force: bool) -> Result<bool, Error> {
    let dir = open_dreaming_dir(root)?;
    // 解除時のトークン照合と削除を直列化する。
    dir.lock()?;
    let Some(body) = read_lock(&dir)? else {
        return Ok(false);
    };
    if !force {
        let saved = body.lines().find_map(|line| line.strip_prefix("token="));
        if saved.is_none() || saved != token {
            return Err(Error::Conflict);
        }
    }
    unlinkat(&dir, LOCK_FILE, AtFlags::empty()).map_err(io::Error::from)?;
    Ok(true)
}
