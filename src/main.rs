mod agents;
mod audit;
mod config;
mod context;
mod dreaming;
mod profile;
mod skill;
mod working;

use clap::{Parser, Subcommand};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Parser)]
#[command(
    version,
    about = "エージェントのプロファイルを管理し、開始時の文脈を組み立てる"
)]
struct Cli {
    /// check・build・context・working の対象（既定はカレントディレクトリ）
    #[arg(long, value_name = "PATH")]
    dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 新しいディレクトリまたは空のディレクトリにプロファイルを作成する
    Init { path: PathBuf },
    /// 設定、基本ファイル、ディレクトリ構成を確認する
    Check {
        /// 生成済みの共通 AGENTS.md が最新のプロファイルと一致するか合わせて確認する
        #[arg(long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
    /// セッションごとに最新の記憶索引を読む共通の AGENTS.md を生成する
    Build {
        /// 出力先のファイル（省略時は標準出力。同じプロファイルの未編集の生成物のみ更新）
        #[arg(long, value_name = "FILE")]
        output: Option<PathBuf>,
        /// 書き換えず、指定した出力先が現在のプロファイルから生成される内容と一致するか確認する
        #[arg(long, requires = "output")]
        check: bool,
        /// 移動前の絶対パスで既存の未編集の生成物を照合する
        #[arg(
            long,
            requires = "output",
            conflicts_with = "check",
            value_name = "DIR"
        )]
        previous_profile: Option<PathBuf>,
    },
    /// 開始時の文脈を Markdown で標準出力に書き出す
    Context {
        /// 指定した作業の引き継ぎだけを添える
        #[arg(long, value_name = "NAME")]
        working: Option<working::Name>,
    },
    /// 作業ごとの引き継ぎを管理する
    #[command(subcommand)]
    Working(WorkingCommand),
    /// Dreaming（内省・索引の棚卸し）の排他ロックを管理する
    #[command(subcommand)]
    Dreaming(DreamingCommand),
    /// 世界樹の忘却（物理削除）後にプロファイルと生成物の残存記述を点検する
    Audit {
        /// 点検対象のトピック名・対象やページ等の UUID・関連語（1つ以上）
        #[arg(required_unless_present = "forget_preview", value_name = "TERM")]
        terms: Vec<String>,
        /// irminsul forget --dry-run --audit-terms の JSON を標準入力から読み込む
        #[arg(long)]
        forget_preview: bool,
        /// 出力済みの共通 AGENTS.md も合わせて点検する
        #[arg(long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
    /// バイナリ同梱の公式 Skill を表示・検証する
    #[command(subcommand)]
    Skill(SkillCommand),
}

#[derive(Subcommand)]
enum DreamingCommand {
    /// プロファイルの Dreaming 排他ロックを取得し、トークンを出力する
    Lock {
        /// ロックの有効期間（秒、60〜604800、既定: 1800）。期限切れのロックは次回取得時に自動回収される
        #[arg(long, value_name = "SECS")]
        ttl: Option<u64>,
    },
    /// 保持中のトークンで Dreaming 排他ロックの有効期限を延長する
    Renew {
        /// lock 時に受け取ったトークン
        token: String,
        /// 延長後の有効期間（秒、60〜604800、既定: 1800）
        #[arg(long, value_name = "SECS")]
        ttl: Option<u64>,
    },
    /// 取得したトークン（または --force）で Dreaming 排他ロックを解除する
    Unlock {
        /// lock 時に受け取ったトークン
        #[arg(required_unless_present = "force", conflicts_with = "force")]
        token: Option<String>,
        /// 異常終了後などにトークンなしでロックを強制解除する
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum SkillCommand {
    /// 同梱された公式 Skill の Markdown を表示する
    Show {
        /// 表示する Skill 名（既定: paimon。dreaming も指定可）
        #[arg(default_value = "paimon")]
        name: String,
        /// 先頭に SHA-256 を一行追加する
        #[arg(long)]
        with_revision: bool,
    },
    /// 配置済みの Skill ファイルがバイナリ同梱版と一致するか確認する
    Check {
        /// 検査対象の SKILL.md のパス
        path: PathBuf,
        /// 照合する Skill 名（既定: paimon。dreaming も指定可）
        #[arg(default_value = "paimon")]
        name: String,
    },
}

#[derive(Subcommand)]
enum WorkingCommand {
    /// 作業名を一行ずつ表示する
    List,
    /// 作業メモを Markdown で表示する
    Show {
        name: working::Name,
        /// 先頭に本文の版を一行追加する
        #[arg(long)]
        with_revision: bool,
    },
    /// 標準入力の Markdown を保存し、新しい版を出力する
    Save {
        name: working::Name,
        /// 読み込んだ版と一致する場合だけ更新する（省略時は新規作成のみ）
        #[arg(long, value_name = "REVISION")]
        if_match: Option<String>,
    },
    /// 読み込んだ版と一致する場合だけ完了した作業メモを削除する
    Remove {
        name: working::Name,
        /// 削除前に確認した本文の版
        #[arg(long, value_name = "REVISION")]
        if_match: String,
    },
}

fn working_command(dir: &Path, command: WorkingCommand) -> Result<String, working::Error> {
    let store = working::Working::open(dir)?;
    match command {
        WorkingCommand::List => Ok(store.list()?),
        WorkingCommand::Show {
            name,
            with_revision,
        } => {
            let note = store.show(&name)?;
            if with_revision {
                Ok(format!("{}\n{}", working::revision(&note.body), note.body))
            } else {
                Ok(note.body)
            }
        }
        WorkingCommand::Save { name, if_match } => {
            let body = io::read_to_string(io::stdin().lock())?;
            let revision = store.save(&name, &body, if_match.as_deref())?;
            Ok(format!("{revision}\n"))
        }
        WorkingCommand::Remove { name, if_match } => {
            store.remove(&name, &if_match)?;
            Ok(format!("作業メモを削除しました　{}.md\n", name.as_str()))
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let dir = cli.dir.as_deref().unwrap_or(Path::new("."));
    let output = match cli.command {
        Command::Init { path } => {
            if cli.dir.is_some() {
                return Err("init の作成先は --dir を付けずに指定してください".into());
            }
            profile::init(&path)?;
            format!("プロファイルを作成しました　{}\n", path.display())
        }
        Command::Check { output } => {
            profile::check(dir)?;
            if let Some(path) = output {
                let profile = profile::load(dir)?;
                let root = dir.canonicalize()?;
                let text = agents::render(&profile, &root)?;
                agents::check(&root, &path, &text)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                format!(
                    "プロファイルと生成物に問題はありません　{} / {}\n",
                    dir.display(),
                    path.display()
                )
            } else {
                format!("プロファイルに問題はありません　{}\n", dir.display())
            }
        }
        Command::Build {
            output,
            check,
            previous_profile,
        } => {
            let profile = profile::load(dir)?;
            let root = dir.canonicalize()?;
            let text = agents::render(&profile, &root)?;
            if let Some(path) = output {
                if check {
                    agents::check(&root, &path, &text)
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    format!("共通の指示は最新です　{}\n", path.display())
                } else {
                    agents::save(&root, &path, &text, previous_profile.as_deref())
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    format!("共通の指示を生成しました　{}\n", path.display())
                }
            } else {
                text
            }
        }
        Command::Context { working } => {
            let profile = profile::load(dir)?;
            let note = working
                .map(|name| working::Working::open(dir)?.show(&name))
                .transpose()?;
            context::render(&profile, note.as_ref())
        }
        Command::Working(command) => {
            profile::load_config(dir)?;
            working_command(dir, command)?
        }
        Command::Dreaming(command) => {
            profile::load_config(dir)?;
            match command {
                DreamingCommand::Lock { ttl } => {
                    let token = dreaming::lock(dir, ttl)?;
                    format!("{token}\n")
                }
                DreamingCommand::Renew { token, ttl } => {
                    let expires = dreaming::renew(dir, &token, ttl)?;
                    format!("Dreaming ロックを延長しました（expires_at_unix={expires}）\n")
                }
                DreamingCommand::Unlock { token, force } => {
                    match dreaming::unlock(dir, token.as_deref(), force)? {
                        dreaming::UnlockOutcome::Released => {
                            "Dreaming ロックを解除しました\n".to_owned()
                        }
                        dreaming::UnlockOutcome::Forced(summary) => {
                            format!("Dreaming ロックを強制解除しました（{summary}）\n")
                        }
                        dreaming::UnlockOutcome::NotLocked => {
                            "Dreaming ロックは設定されていません\n".to_owned()
                        }
                    }
                }
            }
        }
        Command::Audit {
            mut terms,
            output,
            forget_preview,
        } => {
            profile::check(dir)?;
            if forget_preview {
                terms.extend(audit::read_forget_preview(std::io::stdin().lock())?);
            }
            audit::run(dir, &terms, output.as_deref())?;
            "指定された語は点検した本文で見つかりませんでした\n".to_owned()
        }
        Command::Skill(command) => {
            if cli.dir.is_some() {
                return Err("skill は --dir を付けずに実行してください".into());
            }
            match command {
                SkillCommand::Show {
                    name,
                    with_revision,
                } => skill::show(&name, with_revision)?,
                SkillCommand::Check { path, name } => skill::check(&path, &name)?,
            }
        }
    };
    io::stdout().lock().write_all(output.as_bytes())?;
    Ok(())
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("paimon: {err}");
            ExitCode::FAILURE
        }
    }
}
