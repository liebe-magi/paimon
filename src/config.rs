use serde::Deserialize;
use thiserror::Error;

pub struct Config {
    pub irminsul: Option<Irminsul>,
}

pub enum Irminsul {
    Mcp { connection: String },
    Remote,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    schema_version: u32,
    irminsul: Option<RawIrminsul>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawIrminsul {
    #[serde(default)]
    transport: Transport,
    connection: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Transport {
    #[default]
    Mcp,
    Remote,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("TOML の構文または設定項目が不正です{0}")]
    Invalid(String),
    #[error("未対応の schema_version です（対応版は 1）")]
    Version,
    #[error(
        "irminsul.connection には空白・制御文字・バッククォートを含まない接続名を指定してください"
    )]
    Connection,
    #[error(
        "irminsul.transport が remote の場合は connection を指定できません（接続先は IRMINSUL_REMOTE_URL で設定します）"
    )]
    RemoteConnection,
}

pub fn parse(text: &str) -> Result<Config, ConfigError> {
    // TOML のエラー本文には誤って書かれた認証情報が含まれる可能性がある。
    let config: RawConfig = toml::from_str(text).map_err(|err| {
        let location = err.span().map(|span| {
            let line = text.as_bytes()[..span.start]
                .iter()
                .filter(|&&b| b == b'\n')
                .count()
                + 1;
            format!("（{line} 行目）")
        });
        ConfigError::Invalid(location.unwrap_or_default())
    })?;
    if config.schema_version != 1 {
        return Err(ConfigError::Version);
    }
    let irminsul = config.irminsul.map(resolve).transpose()?;
    Ok(Config { irminsul })
}

fn resolve(raw: RawIrminsul) -> Result<Irminsul, ConfigError> {
    match (raw.transport, raw.connection) {
        (Transport::Mcp, Some(connection))
            if !connection.is_empty()
                && !connection
                    .contains(|c: char| c.is_whitespace() || c.is_control() || c == '`') =>
        {
            Ok(Irminsul::Mcp { connection })
        }
        (Transport::Mcp, _) => Err(ConfigError::Connection),
        (Transport::Remote, None) => Ok(Irminsul::Remote),
        // 接続先を決めるのは環境変数なので、効かない接続名で選べたように見せない。
        (Transport::Remote, Some(_)) => Err(ConfigError::RemoteConnection),
    }
}
