use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags, open, openat, renameat_with, unlinkat};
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
pub const DEFAULT_TTL_SECS: u64 = 1800;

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

pub enum UnlockOutcome {
    NotLocked,
    Released,
    Forced(String),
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

fn now_duration() -> std::time::Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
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

fn parse_expires_at(body: &str) -> Option<u64> {
    body.lines()
        .find_map(|line| line.strip_prefix("expires_at_unix="))
        .and_then(|value| value.parse::<u64>().ok())
}

fn is_expired(body: &str, now_secs: u64) -> bool {
    parse_expires_at(body).is_some_and(|exp| exp <= now_secs)
}

// 競合エラーや強制解除メッセージにトークンを含めない。
fn describe_lock(body: &str, now_secs: u64) -> String {
    let mut details: Vec<String> = body
        .lines()
        .filter(|line| !line.starts_with("token=") && !line.is_empty())
        .map(str::to_owned)
        .collect();
    if let Some(exp) = parse_expires_at(body) {
        let state = if exp <= now_secs { "expired" } else { "active" };
        details.push(format!("state={state}"));
    }
    if details.is_empty() {
        "詳細不明".to_owned()
    } else {
        details.join(", ")
    }
}

pub fn lock(root: &Path, ttl_secs: Option<u64>) -> Result<String, Error> {
    let ttl = ttl_secs.unwrap_or(DEFAULT_TTL_SECS);
    let dir = open_dreaming_dir(root)?;
    let now = now_duration();
    let now_secs = now.as_secs();
    let expires_secs = now_secs.saturating_add(ttl);
    let token = generate_token(now.as_nanos())?;
    let payload = format!(
        "token={token}\npid={}\nacquired_at_unix={now_secs}\nexpires_at_unix={expires_secs}\n",
        std::process::id(),
    );

    // 一時ファイルへ書き切ってから原子配置し、空や書きかけのロックファイルを残さない。
    let temp = format!(".lock-{}.tmp", std::process::id());
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
    let mut file =
        File::from(openat(&dir, &temp, flags, Mode::RUSR | Mode::WUSR).map_err(io::Error::from)?);
    let result = (|| {
        file.write_all(payload.as_bytes())?;
        file.sync_all()?;
        drop(file);

        // 失効ロックの点検・回収と新規ロックの公開を親ディレクトリのロックで直列化する。
        dir.lock()?;
        if let Some(existing) = read_lock(&dir)? {
            if is_expired(&existing, now_secs) {
                unlinkat(&dir, LOCK_FILE, AtFlags::empty()).map_err(io::Error::from)?;
            } else {
                return Err(Error::Locked(describe_lock(&existing, now_secs)));
            }
        }
        match renameat_with(&dir, &temp, &dir, LOCK_FILE, RenameFlags::NOREPLACE) {
            Ok(()) => Ok(token),
            Err(rustix::io::Errno::EXIST) => {
                let summary = read_lock(&dir)
                    .ok()
                    .flatten()
                    .map(|b| describe_lock(&b, now_secs))
                    .unwrap_or_else(|| "詳細不明".to_owned());
                Err(Error::Locked(summary))
            }
            Err(e) => Err(Error::Io(e.into())),
        }
    })();
    if result.is_err() {
        let _ = unlinkat(&dir, &temp, AtFlags::empty());
    }
    result
}

pub fn unlock(root: &Path, token: Option<&str>, force: bool) -> Result<UnlockOutcome, Error> {
    let dir = open_dreaming_dir(root)?;
    // 解除時のトークン照合と削除を直列化する。
    dir.lock()?;
    let Some(body) = read_lock(&dir)? else {
        return Ok(UnlockOutcome::NotLocked);
    };
    let now_secs = now_duration().as_secs();
    if !force {
        let saved = body.lines().find_map(|line| line.strip_prefix("token="));
        if saved.is_none() || saved != token {
            return Err(Error::Conflict);
        }
    }
    unlinkat(&dir, LOCK_FILE, AtFlags::empty()).map_err(io::Error::from)?;
    if force {
        Ok(UnlockOutcome::Forced(describe_lock(&body, now_secs)))
    } else {
        Ok(UnlockOutcome::Released)
    }
}
