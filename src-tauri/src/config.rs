//! config.json: the only module that reads or writes it, and the defaults for
//! what it leaves out. A missing file is an `Err`; every use reads the file
//! again and every save overwrites the whole file.

use std::path::PathBuf;

use anyhow::{Context, Result};
use tauri::{AppHandle, Manager};
use tokio::fs::{create_dir_all, read_to_string, write};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalStorageConfig {
    pub ip: Option<String>,
    pub port: Option<u16>,
    pub use_secure_connection: Option<bool>,
    pub auto_attach_enabled: Option<bool>,
    pub start_in_tray: Option<bool>,
    pub game_path: Option<String>,
    pub launch_args: Option<String>,
    pub graphics_preset: Option<String>,
    /// 연결된 게임이 종료되면 트래커도 함께 종료한다 (기본: 꺼짐).
    pub exit_with_game: Option<bool>,
    /// 가장 가까운 핀을 체크하는 키(예: `F9`, `Ctrl+Shift+Q`). 없으면 F9, 빈 문자열이면 꺼짐.
    pub check_nearest_key: Option<String>,
    /// 가장 가까운 핀의 설명을 열고 닫는 키. 없으면 F10, 빈 문자열이면 꺼짐.
    pub view_nearest_key: Option<String>,
}

impl Default for LocalStorageConfig {
    fn default() -> LocalStorageConfig {
        LocalStorageConfig {
            ip: None,
            port: None,
            use_secure_connection: None,
            auto_attach_enabled: None,
            start_in_tray: None,
            game_path: None,
            launch_args: None,
            graphics_preset: None,
            exit_with_game: None,
            check_nearest_key: None,
            view_nearest_key: None,
        }
    }
}

/// Local signaling server address when config.json does not set one.
pub const DEFAULT_HOST: &str = "127.0.0.1";
pub const DEFAULT_PORT: u16 = 46821;

/// The local signaling server's (ip, port) from config, with defaults.
pub fn listen_addr(config: &LocalStorageConfig) -> (String, u16) {
    (
        config.ip.clone().unwrap_or(String::from(DEFAULT_HOST)),
        config.port.unwrap_or(DEFAULT_PORT),
    )
}

pub async fn load(app_handle: AppHandle) -> Result<LocalStorageConfig> {
    let app_config_dir = config_path(app_handle).await?;
    let file = read_to_string(&app_config_dir)
        .await
        .context("Failed to open config file")?;
    serde_json::from_str::<LocalStorageConfig>(file.as_str()).context("Failed to parse config file")
}

pub async fn save(app_handle: AppHandle, data: LocalStorageConfig) -> Result<()> {
    let app_config_dir = config_path(app_handle).await?;
    write(
        &app_config_dir,
        serde_json::to_string(&data).context("Failed to serialize config to write")?,
    )
    .await
    .context("Failed to write config")?;
    Ok(())
}

async fn config_path(app_handle: AppHandle) -> Result<PathBuf> {
    let res = app_handle
        .path()
        .app_config_dir()
        .context("Failed to retrieve config directory path")?;
    create_dir_all(&res)
        .await
        .context("Failed to create config base directory")?;
    Ok(res.join("config.json"))
}

/// `load`, with an all-`None` config when the file is missing or broken.
pub async fn load_or_default(app_handle: AppHandle) -> LocalStorageConfig {
    load(app_handle).await.unwrap_or_default()
}
