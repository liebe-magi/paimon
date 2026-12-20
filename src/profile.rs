use crate::config::{self, Config, ConfigError};
use rustix::fs::{Mode, OFlags, open};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use thiserror::Error;

const CONFIG: &str = "paimon.toml";
const DOCUMENTS: &[(&str, &str)] = &[
    ("IDENTITY.md", include_str!("../assets/profile/IDENTITY.md")),
    ("SOUL.md", include_str!("../assets/profile/SOUL.md")),
    ("AGENTS.md", include_str!("../assets/profile/AGENTS.md")),
    ("USER.md", include_str!("../assets/profile/USER.md")),
    ("MEMORY.md", include_str!("../assets/profile/MEMORY.md")),
];

const DIRECTORIES: &[&str] = &[
    "memory",
    "memory/index",
    "memory/working",
    "dreaming",
    "dreaming/reports",
    "dreaming/proposals",
    "skills",
];

pub struct Profile {
    pub config: Config,
    pub documents: Vec<(&'static str, String)>,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}: {1}")]
    Io(PathBuf, #[source] io::Error),
    #[error("{0}: 既存の項目があるため初期化できません")]
    Exists(PathBuf),
    #[error("{0}: シンボリックリンクでないディレクトリが必要です")]
    Directory(PathBuf),
    #[error("{0}: 通常ファイルが必要です")]
    File(PathBuf),
    #[error("{0}: {1}")]
    Config(PathBuf, #[source] ConfigError),
}

fn directory(path: &Path) -> Result<(), Error> {
    // 末尾の / や /. を残すと、symlink_metadata でもリンク先を検査してしまう。
    let path = path.components().as_path();
    let meta = path
        .symlink_metadata()
        .map_err(|e| Error::Io(path.into(), e))?;
    if !meta.is_dir() {
        return Err(Error::Directory(path.into()));
    }
    Ok(())
}

pub fn init(root: &Path) -> Result<(), Error> {
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);
    match builder.create(root) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            directory(root)?;
            // 未知のファイルがある場合も、既存の設定にテンプレートを混ぜない。
            let first = fs::read_dir(root)
                .and_then(|mut entries| entries.next().transpose())
                .map_err(|e| Error::Io(root.into(), e))?;
            if let Some(entry) = first {
                return Err(Error::Exists(entry.path()));
            }
        }
        Err(e) => return Err(Error::Io(root.into(), e)),
    }

    for name in DIRECTORIES {
        let path = root.join(name);
        builder.create(&path).map_err(|e| Error::Io(path, e))?;
    }
    let config = (CONFIG, include_str!("../assets/profile/paimon.toml"));
    for (name, body) in std::iter::once(config).chain(DOCUMENTS.iter().copied()) {
        let path = root.join(name);
        File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .and_then(|mut file| file.write_all(body.as_bytes()))
            .map_err(|e| Error::Io(path, e))?;
    }
    Ok(())
}

pub fn open_document(path: &Path) -> io::Result<File> {
    // リンク経由で別の人格を読み込まず、FIFO にも待たされないようにする。
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    Ok(File::from(open(path, flags, Mode::empty())?))
}

fn read(path: &Path) -> Result<String, Error> {
    let mut file = open_document(path).map_err(|e| Error::Io(path.into(), e))?;
    let meta = file.metadata().map_err(|e| Error::Io(path.into(), e))?;
    if !meta.is_file() {
        return Err(Error::File(path.into()));
    }
    let mut body = String::new();
    file.read_to_string(&mut body)
        .map_err(|e| Error::Io(path.into(), e))?;
    Ok(body)
}

pub fn load_config(root: &Path) -> Result<Config, Error> {
    directory(root)?;
    let path = root.join(CONFIG);
    config::parse(&read(&path)?).map_err(|e| Error::Config(path, e))
}

pub fn load(root: &Path) -> Result<Profile, Error> {
    let config = load_config(root)?;
    let mut documents = Vec::new();
    for &(name, _) in DOCUMENTS {
        documents.push((name, read(&root.join(name))?));
    }
    Ok(Profile { config, documents })
}

pub fn check(root: &Path) -> Result<(), Error> {
    load(root)?;
    for name in DIRECTORIES {
        directory(&root.join(name))?;
    }
    Ok(())
}
