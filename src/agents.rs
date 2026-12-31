use crate::{
    config::Irminsul,
    context,
    profile::{self, Profile},
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

// 別のプロファイルの生成物や、生成後に人が編集した指示を置き換えない。
fn header(root: &Path, body: &str) -> String {
    let digest = Sha256::new()
        .chain_update(root.as_os_str().as_encoded_bytes())
        .chain_update([0])
        .chain_update(body)
        .finalize();
    format!("<!-- paimon build {digest:x} -->")
}

pub fn render(profile: &Profile, root: &Path) -> io::Result<String> {
    let path = root
        .to_str()
        .filter(|s| !s.contains(|c: char| c.is_control() || c == '`'))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "プロファイルのパスには制御文字・バッククォートを含まない UTF-8 が必要です",
            )
        })?;
    let mut body = context::preamble(profile, "共通の起動指示");
    body.push('\n');
    body.push_str(&format!(include_str!("../assets/session.md"), root = path));
    let tools = match &profile.config.irminsul {
        Some(Irminsul::Mcp { .. }) => Some([
            "`irminsul`",
            "`memory_get`（複数なら対応時に `memory_get_many`）",
            "`memory_search`",
            "`memory_record` または `memory_correct`",
            "ツール成功後",
        ]),
        Some(Irminsul::Remote) => Some([
            "`irminsul-remote`",
            "`irminsul remote inspect`（複数なら対応時に `irminsul remote inspect-many`）",
            "`irminsul remote search`",
            "`irminsul remote record` または `irminsul remote correct`",
            "コマンド成功後",
        ]),
        None => None,
    };
    if let Some([skill, get, search, write, done]) = tools {
        body.push_str(&format!("- 世界樹の照会・記録は {skill} Skill に従う。索引には参照条件と対象・ページ・節・記録の UUID または従来のトピックを残す。既知の参照は {get}で解決し、未知の話題は {search} で探す。候補や移動先を照合し、接続できない場合と該当記録がない場合を区別する。\n"));
        body.push_str(&format!("- 会話や作業中に本人の新しい事実、所有や状態の変化、今後の判断に効く決定理由、所有機器や運用に影響する重要な一次観測を得たら、明示的な保存依頼がなくても {write} で自律的に記録・更新し、{done}に応答内で記録内容を短く報告する（新トピックを作ったときは `MEMORY.md` にもポインタを追記する）。\n"));
    } else {
        body.push_str("- 世界樹の接続は未指定。別の接続を選ばず、世界樹での確認が必要な事実は未確認と伝える。\n");
    }
    for (name, text) in &profile.documents {
        if matches!(*name, "IDENTITY.md" | "SOUL.md" | "AGENTS.md") {
            context::document(&mut body, name, text);
        }
    }
    Ok(format!("{}\n{body}", header(root, &body)))
}

fn resolve_output(root: &Path, path: &Path) -> io::Result<(PathBuf, PathBuf)> {
    // file_name() は末尾の / や /. を取り除くので、ディレクトリ指定のまま書き込まない。
    let raw = path.as_os_str().as_encoded_bytes();
    let name = path
        .file_name()
        .filter(|_| !raw.ends_with(b"/") && !raw.ends_with(b"/."))
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "出力先のファイル名が必要です")
        })?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    if parent.starts_with(root) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "出力先はプロファイルの外に指定してください",
        ));
    }
    let target = parent.join(name);
    Ok((parent, target))
}

fn read_generated(root: &Path, target: &Path) -> io::Result<Option<String>> {
    match profile::open_document(target) {
        Ok(file) => {
            let meta = file.metadata()?;
            if !meta.is_file() || meta.nlink() != 1 {
                return Err(io::Error::other(
                    "リンクのない通常ファイルだけを対象にできます",
                ));
            }
            let previous = io::read_to_string(file)?;
            if previous
                .split_once('\n')
                .is_none_or(|(line, body)| line != header(root, body))
            {
                return Err(io::Error::other(
                    "同じプロファイルの未編集の生成物ではありません",
                ));
            }
            Ok(Some(previous))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn check(root: &Path, path: &Path, expected: &str) -> io::Result<()> {
    let (_, target) = resolve_output(root, path)?;
    let Some(previous) = read_generated(root, &target)? else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "出力ファイルが見つかりません。`paimon build --output` で生成してください",
        ));
    };
    if previous != expected {
        return Err(io::Error::other(
            "生成物が古くなっています。`paimon build --output` で再生成してください",
        ));
    }
    Ok(())
}

pub fn save(
    root: &Path,
    path: &Path,
    text: &str,
    previous_profile: Option<&Path>,
) -> io::Result<()> {
    if previous_profile.is_some_and(|old| !old.is_absolute()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "--previous-profile には移動前の正規化済み絶対パスを指定してください",
        ));
    }
    let (parent, target) = resolve_output(root, path)?;
    // 置換でファイルが入れ替わっても、既存の生成物の照合から公開までを直列化する。
    let dir = File::open(&parent)?;
    dir.lock()?;
    let replace = read_generated(previous_profile.unwrap_or(root), &target)?.is_some();
    if previous_profile.is_some() && !replace {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "移動前の生成物が見つかりません",
        ));
    }
    let mut tmp = NamedTempFile::new_in(&parent)?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    if replace {
        tmp.persist(target)?;
    } else {
        tmp.persist_noclobber(target)?;
    }
    Ok(())
}
