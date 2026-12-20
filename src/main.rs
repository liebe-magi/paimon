mod agents;
mod config;
mod context;
mod profile;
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
    Check,
    /// セッションごとに最新の記憶索引を読む共通の AGENTS.md を生成する
    Build {
        /// 出力先のファイル（省略時は標準出力。同じプロファイルの未編集の生成物のみ更新）
        #[arg(long, value_name = "FILE")]
        output: Option<PathBuf>,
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
        Command::Check => {
            profile::check(dir)?;
            format!("プロファイルに問題はありません　{}\n", dir.display())
        }
        Command::Build { output } => {
            let profile = profile::load(dir)?;
            let root = dir.canonicalize()?;
            let text = agents::render(&profile, &root)?;
            if let Some(path) = output {
                agents::save(&root, &path, &text)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                format!("共通の指示を生成しました　{}\n", path.display())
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
