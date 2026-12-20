use rustix::fs::{
    AtFlags, Dir, FileType, Mode, OFlags, RenameFlags, open, openat, renameat, renameat_with,
    statat, unlinkat,
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::unix::fs::MetadataExt,
    path::Path,
    str::FromStr,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("memory/working: {0}")]
    Io(#[from] io::Error),
    #[error("memory/working/{0}: {1}")]
    Read(String, #[source] io::Error),
    #[error("空の作業メモや NUL を含む本文は保存できません")]
    InvalidBody,
    #[error(
        "{0} は既にあります。working show --with-revision で確認し、更新時は --if-match に読んだ版を指定してください"
    )]
    Exists(String),
    #[error("{0} は読み込み後に変更されました。working show --with-revision で読み直してください")]
    Conflict(String),
}

// コマンド引数と一覧で同じ規則を使い、パスを作業名として受け付けない。
#[derive(Clone)]
pub struct Name(String);

impl Name {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Name {
    type Err = &'static str;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        if !name.starts_with(char::is_alphanumeric)
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
        {
            return Err(
                "作業名は文字か数字で始め、文字・数字・ハイフン・下線を使ってください（拡張子なし）",
            );
        }
        Ok(Self(name.to_owned()))
    }
}

pub struct Note {
    pub filename: String,
    pub body: String,
}

pub fn revision(body: &str) -> String {
    format!("{:x}", Sha256::digest(body.as_bytes()))
}

pub struct Working {
    dir: File,
}

impl Working {
    pub fn open(root: &Path) -> io::Result<Self> {
        // パスの途中にあるリンクを辿らず、以降の操作も開いたディレクトリに限定する。
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let root = open(root.components().as_path(), flags, Mode::empty())?;
        let memory = openat(root, "memory", flags, Mode::empty())?;
        let dir = openat(memory, "working", flags, Mode::empty())?;
        Ok(Self { dir: dir.into() })
    }

    pub fn list(&self) -> io::Result<String> {
        let mut names = Vec::new();
        for entry in Dir::read_from(&self.dir)? {
            let entry = entry?;
            let Some(name) = entry
                .file_name()
                .to_str()
                .ok()
                .and_then(|s| s.strip_suffix(".md"))
                .and_then(|s| s.parse::<Name>().ok())
            else {
                continue;
            };
            let meta = statat(&self.dir, entry.file_name(), AtFlags::SYMLINK_NOFOLLOW)?;
            if FileType::from_raw_mode(meta.st_mode) == FileType::RegularFile && meta.st_nlink == 1
            {
                names.push(name.0);
            }
        }
        names.sort();
        Ok(names.into_iter().map(|s| s + "\n").collect())
    }

    fn read(&self, filename: &str) -> io::Result<String> {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let mut file = File::from(openat(&self.dir, filename, flags, Mode::empty())?);
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 {
            return Err(io::Error::other("リンクのない通常ファイルが必要です"));
        }
        let mut body = String::new();
        file.read_to_string(&mut body)?;
        Ok(body)
    }

    pub fn show(&self, name: &Name) -> Result<Note, Error> {
        let filename = format!("{}.md", name.0);
        let body = self
            .read(&filename)
            .map_err(|e| Error::Read(filename.clone(), e))?;
        Ok(Note { filename, body })
    }

    pub fn save(self, name: &Name, body: &str, expected: Option<&str>) -> Result<String, Error> {
        if body.trim().is_empty() || body.contains('\0') {
            return Err(Error::InvalidBody);
        }
        let filename = format!("{}.md", name.0);
        let temp = format!(".paimon-{}.tmp", std::process::id());
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
        let mut file = File::from(
            openat(&self.dir, &temp, flags, Mode::RUSR | Mode::WUSR).map_err(io::Error::from)?,
        );
        let result = (|| {
            file.write_all(body.as_bytes())?;
            file.sync_all()?;

            // 置換でメモの inode が変わるため、版の照合と公開の間は親をロックする。
            self.dir.lock()?;
            if let Some(expected) = expected {
                let current = self.show(name)?;
                if revision(&current.body) != expected {
                    return Err(Error::Conflict(filename));
                }
                renameat(&self.dir, &temp, &self.dir, &filename).map_err(io::Error::from)?;
            } else {
                match renameat_with(
                    &self.dir,
                    &temp,
                    &self.dir,
                    &filename,
                    RenameFlags::NOREPLACE,
                ) {
                    Ok(()) => {}
                    Err(rustix::io::Errno::EXIST) => return Err(Error::Exists(filename)),
                    Err(e) => return Err(Error::Io(e.into())),
                }
            }
            Ok(revision(body))
        })();
        if result.is_err() {
            let _ = unlinkat(&self.dir, &temp, AtFlags::empty());
        }
        result
    }

    pub fn remove(self, name: &Name, expected: &str) -> Result<(), Error> {
        let filename = format!("{}.md", name.0);
        // 削除直前に通常セッションが更新していないか、親ディレクトリをロックして版を照合する。
        self.dir.lock()?;
        let current = self.show(name)?;
        if revision(&current.body) != expected {
            return Err(Error::Conflict(filename));
        }
        unlinkat(&self.dir, &filename, AtFlags::empty()).map_err(io::Error::from)?;
        Ok(())
    }
}
