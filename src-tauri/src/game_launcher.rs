use anyhow::Result;

/// The game's process name, as the driver and the macOS backend look it up.
#[cfg(windows)]
pub const GAME_PROCESS_NAME: &str =
    crate::platform::windows::driver_client::ioctls::TARGET_PROCESS_NAME;
#[cfg(target_os = "macos")]
pub const GAME_PROCESS_NAME: &str = "Client-Mac-Shipping";

/// `-krqlv=` 그래픽 프리셋으로 허용되는 값.
pub const GRAPHICS_PRESETS: [&str; 3] = ["sd", "hd", "uhd"];

/// 저장된 그래픽 프리셋과 커스텀 실행 인자로 게임 실행 인자 문자열을 만든다.
/// 프리셋은 `-krqlv=<preset>`으로 앞에 붙이고, 둘 다 없으면 `None`.
pub fn build_launch_args(preset: Option<&str>, launch_args: Option<&str>) -> Option<String> {
    let preset_arg = preset
        .filter(|p| GRAPHICS_PRESETS.contains(p))
        .map(|p| format!("-krqlv={}", p));
    let joined = [preset_arg, launch_args.map(str::to_owned)]
        .into_iter()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!joined.is_empty()).then_some(joined)
}

#[cfg(windows)]
const WIN_RELATIVE: &str = "Program Files\\Wuthering Waves\\Wuthering Waves Game\\Client\\Binaries\\Win64\\Client-Win64-Shipping.exe";

/// 사용자가 설정에 적은 커스텀 실행 인자 문자열을 토큰으로 쪼갠다. 공백으로
/// 나누되 큰따옴표로 묶인 구간은 하나의 인자로 유지한다(경로에 공백이 있는 경우).
/// 예: `-krqlv=uhd "foo bar"` → ["-krqlv=uhd", "foo bar"].
fn split_launch_args(args: Option<&str>) -> Vec<String> {
    let Some(raw) = args else {
        return Vec::new();
    };

    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_token = false;

    for ch in raw.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                has_token = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_token {
                    tokens.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        tokens.push(current);
    }
    tokens
}

#[cfg(target_os = "macos")]
const MACOS_APP_PATH: &str = "/Applications/WutheringWaves.app";

pub fn scan_game_candidates() -> Vec<String> {
    #[cfg(windows)]
    {
        ('A'..='Z')
            .map(|c| format!("{}:\\{}", c, WIN_RELATIVE))
            .filter(|p| std::path::Path::new(p).is_file())
            .collect()
    }
    #[cfg(target_os = "macos")]
    {
        if std::path::Path::new(MACOS_APP_PATH).exists() {
            vec![MACOS_APP_PATH.to_string()]
        } else {
            vec![]
        }
    }
}

/// 게임을 실행만 하고 바로 놓아준다(fire-and-forget). attach는 항상 이름 기반으로
/// 별도 수행되므로(`RtcSupervisor::attach_process`), 여기서는 프로세스 핸들을
/// 붙잡아 둘 필요가 없다.
#[cfg(windows)]
pub fn spawn_game(path: &str, args: Option<&str>) -> Result<()> {
    let game_dir = std::path::Path::new(path)
        .parent()
        .ok_or_else(|| anyhow::anyhow!("잘못된 경로: {}", path))?
        .to_path_buf();

    std::process::Command::new(path)
        .current_dir(&game_dir)
        .args(split_launch_args(args))
        .spawn()
        .map_err(|e| anyhow::anyhow!("게임 실행 실패: {}", e))?;

    Ok(())
}

#[cfg(target_os = "macos")]
pub fn spawn_game(path: &str, args: Option<&str>) -> Result<()> {
    let mut command = std::process::Command::new("open");
    command.arg(path);

    // `open`에 넘긴 인자는 앱(.app)이 아니라 open 자신에게 전달되므로,
    // 커스텀 인자가 있을 때만 `--args` 뒤에 붙여 게임 본체로 전달한다.
    let launch_args = split_launch_args(args);
    if !launch_args.is_empty() {
        command.arg("--args").args(launch_args);
    }

    command
        .spawn()
        .map_err(|e| anyhow::anyhow!("게임 실행 실패: {}", e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_launch_args_presets() {
        assert_eq!(
            build_launch_args(Some("sd"), None).as_deref(),
            Some("-krqlv=sd")
        );
        assert_eq!(
            build_launch_args(Some("hd"), None).as_deref(),
            Some("-krqlv=hd")
        );
        assert_eq!(
            build_launch_args(Some("uhd"), None).as_deref(),
            Some("-krqlv=uhd")
        );
    }

    #[test]
    fn build_launch_args_drops_unknown_preset() {
        assert_eq!(build_launch_args(Some("4k"), None), None);
        assert_eq!(
            build_launch_args(Some(""), Some("-foo")).as_deref(),
            Some("-foo")
        );
    }

    #[test]
    fn build_launch_args_joins_with_one_space() {
        assert_eq!(
            build_launch_args(Some("hd"), Some("-dx12 \"a b\"")).as_deref(),
            Some("-krqlv=hd -dx12 \"a b\"")
        );
    }

    #[test]
    fn build_launch_args_blank_and_empty() {
        assert_eq!(build_launch_args(None, None), None);
        assert_eq!(build_launch_args(None, Some("   ")), None);
        assert_eq!(
            build_launch_args(Some("uhd"), Some("  ")).as_deref(),
            Some("-krqlv=uhd")
        );
    }

    #[test]
    fn split_launch_args_quotes_and_spaces() {
        assert_eq!(split_launch_args(None), Vec::<String>::new());
        assert_eq!(split_launch_args(Some("")), Vec::<String>::new());
        assert_eq!(split_launch_args(Some("  -a   -b  ")), vec!["-a", "-b"]);
        assert_eq!(
            split_launch_args(Some(r#"-krqlv=uhd "foo bar" x"#)),
            vec!["-krqlv=uhd", "foo bar", "x"]
        );
        assert_eq!(split_launch_args(Some(r#""""#)), vec![""]);
    }
}
