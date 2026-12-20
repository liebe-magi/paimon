use serde::Deserialize;
use thiserror::Error;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    schema_version: u32,
    pub irminsul: Option<Irminsul>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Irminsul {
    pub connection: String,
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
}

pub fn parse(text: &str) -> Result<Config, ConfigError> {
    // TOML のエラー本文には誤って書かれた認証情報が含まれる可能性がある。
    let config: Config = toml::from_str(text).map_err(|err| {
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
    if let Some(tree) = &config.irminsul {
        let name = &tree.connection;
        if name.is_empty()
            || name.contains(|c: char| c.is_whitespace() || c.is_control() || c == '`')
        {
            return Err(ConfigError::Connection);
        }
    }
    Ok(config)
}
