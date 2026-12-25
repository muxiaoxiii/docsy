pub mod extensions;
pub mod ffmpeg;
pub mod libreoffice;
pub mod managed;
pub mod poppler;
pub mod qpdf;
pub mod word;
pub mod wps;

use serde::Serialize;
use std::io::Read;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const MAX_CAPTURED_OUTPUT_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct ToolStatus {
    pub available: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub install_hint: String,
    pub managed: bool,
    pub source: String,
}

pub trait ExternalTool: Send + Sync {
    fn check(&self) -> ToolStatus;
    fn try_install(&self) -> anyhow::Result<String>;
    fn binary_path(&self) -> anyhow::Result<std::path::PathBuf>;
}

pub use ffmpeg::FfmpegTool;
pub use libreoffice::LibreOfficeTool;
pub use poppler::PopplerTool;
pub use qpdf::QpdfTool;
pub use word::WordTool;
pub use wps::WpsTool;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub fn hidden_command<S: AsRef<std::ffi::OsStr>>(program: S) -> Command {
    let mut command = Command::new(program);
    hide_command_window(&mut command);
    command
}

pub fn hide_command_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

pub fn check_by_name(name: &str) -> ToolStatus {
    match name {
        "qpdf" => QpdfTool.check(),
        "ffmpeg" => FfmpegTool.check(),
        "poppler" => PopplerTool.check(),
        "libreoffice" => LibreOfficeTool.check(),
        "word" => WordTool.check(),
        "wps" => WpsTool.check(),
        _ => ToolStatus {
            available: false,
            path: None,
            version: None,
            install_hint: "未知工具".into(),
            managed: false,
            source: "unknown".into(),
        },
    }
}

fn homebrew_package(name: &str) -> Option<&'static str> {
    match name {
        "ffmpeg" => Some("homebrew-ffmpeg/ffmpeg/ffmpeg-full"),
        "poppler" => Some("poppler"),
        "qpdf" => Some("qpdf"),
        _ => None,
    }
}

/// Prefer full FFmpeg formulas that ship drawtext; fall back to core `ffmpeg`
/// and still verify the filter before reporting success.
fn homebrew_ffmpeg_candidates() -> &'static [&'static str] {
    &[
        "homebrew-ffmpeg/ffmpeg/ffmpeg-full",
        "ffmpeg-full",
        "ffmpeg",
    ]
}

fn homebrew_install_command(packages: &[&str]) -> String {
    let install = format!("brew install {}", packages.join(" "));
    if packages.iter().any(|p| p.contains("ffmpeg")) {
        format!(
            r#"{install} || true
for formula in homebrew-ffmpeg/ffmpeg/ffmpeg-full ffmpeg-full ffmpeg; do
  brew install "$formula" || true
  prefix="$(brew --prefix "$formula" 2>/dev/null || true)"
  [ -n "$prefix" ] && [ -x "$prefix/bin/ffmpeg" ] || continue
  if "$prefix/bin/ffmpeg" -hide_banner -f lavfi -i 'color=c=white:s=320x100:d=0.1' -vf 'drawtext=text=Docsy' -frames:v 1 -f null - 2>/dev/null; then
    exit 0
  fi
done
if command -v ffmpeg >/dev/null 2>&1 && ffmpeg -hide_banner -f lavfi -i 'color=c=white:s=320x100:d=0.1' -vf 'drawtext=text=Docsy' -frames:v 1 -f null - 2>/dev/null; then
  exit 0
fi
echo "未能安装带 drawtext 的 FFmpeg（已尝试 ffmpeg-full 与常见 formula）" >&2
exit 1"#
        )
    } else {
        install
    }
}

#[cfg(target_os = "macos")]
fn install_via_homebrew_background(name: &str) -> anyhow::Result<String> {
    let brew_bin = if std::path::Path::new("/opt/homebrew/bin/brew").exists() {
        "/opt/homebrew/bin/brew"
    } else if std::path::Path::new("/usr/local/bin/brew").exists() {
        "/usr/local/bin/brew"
    } else {
        "brew"
    };

    if name == "ffmpeg" {
        let mut last_error = String::from("未知错误");
        for formula in homebrew_ffmpeg_candidates() {
            let mut cmd = hidden_command(brew_bin);
            cmd.arg("install").arg(formula);
            cmd.env("HOMEBREW_API_DOMAIN", "https://mirrors.ustc.edu.cn/homebrew-bottles/api");
            cmd.env("HOMEBREW_BOTTLE_DOMAIN", "https://mirrors.ustc.edu.cn/homebrew-bottles");
            cmd.env("HOMEBREW_NO_AUTO_UPDATE", "1");
            cmd.env("NONINTERACTIVE", "1");
            match cmd.output() {
                Ok(output) if output.status.success() => {
                    validate_tool(name)?;
                    if FfmpegTool.binary_path_with_drawtext().is_ok() {
                        return Ok(format!("FFmpeg（{formula}）安装成功"));
                    }
                    last_error = format!("{formula} 安装后仍无 drawtext");
                }
                Ok(output) => last_error = command_failure_detail(&output),
                Err(error) => last_error = error.to_string(),
            }
        }
        anyhow::bail!("未安装可用的 drawtext FFmpeg：{last_error}");
    }

    let package = homebrew_package(name).ok_or_else(|| anyhow::anyhow!("未知工具: {name}"))?;

    let mut cmd = hidden_command(brew_bin);
    cmd.arg("install");
    cmd.arg(package);
    cmd.env("HOMEBREW_API_DOMAIN", "https://mirrors.ustc.edu.cn/homebrew-bottles/api");
    cmd.env("HOMEBREW_BOTTLE_DOMAIN", "https://mirrors.ustc.edu.cn/homebrew-bottles");
    cmd.env("HOMEBREW_NO_AUTO_UPDATE", "1");
    cmd.env("NONINTERACTIVE", "1");

    let output = cmd.output()?;
    if !output.status.success() {
        anyhow::bail!(command_failure_detail(&output));
    }
    validate_tool(name)?;
    Ok(format!("{} 安装成功", name))
}

pub fn install_by_name(name: &str) -> anyhow::Result<String> {
    #[cfg(target_os = "macos")]
    if has_homebrew() {
        return install_via_homebrew_background(name);
    }

    let installed = match name {
        "qpdf" => QpdfTool.try_install(),
        "ffmpeg" => FfmpegTool.try_install(),
        "poppler" => PopplerTool.try_install(),
        _ => anyhow::bail!("不支持自动安装 {}", name),
    }?;
    validate_tool(name)?;
    Ok(installed)
}

pub fn validate_tool(name: &str) -> anyhow::Result<ToolStatus> {
    let status = check_by_name(name);
    if status.available {
        Ok(status)
    } else {
        anyhow::bail!("工具文件已安装但无法运行：{}", status.install_hint.trim())
    }
}

pub fn command_failure_detail(output: &Output) -> String {
    let code = output
        .status
        .code()
        .map(|value| value.to_string())
        .unwrap_or_else(|| "未知".to_string());
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let detail = stderr
        .lines()
        .chain(stdout.lines())
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim();
    if detail.is_empty() {
        format!("退出码 {code}，命令未返回错误文本")
    } else {
        let detail = detail.chars().take(300).collect::<String>();
        format!("退出码 {code}：{detail}")
    }
}

pub fn command_output_with_timeout(
    command: &mut Command,
    timeout: Duration,
) -> anyhow::Result<Output> {
    hide_command_window(command);
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let (tx, rx) = mpsc::channel();
    let stdout_reader = child
        .stdout
        .take()
        .map(|pipe| spawn_stream_reader(pipe, OutputStream::Stdout, tx.clone()));
    let stderr_reader = child
        .stderr
        .take()
        .map(|pipe| spawn_stream_reader(pipe, OutputStream::Stderr, tx));

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut dummy_activity = Instant::now();
    let start = Instant::now();

    loop {
        drain_output_chunks(&rx, &mut stdout, &mut stderr, &mut dummy_activity);
        if let Err(cancel_err) = crate::operations::check_current_cancelled() {
            child.kill().ok();
            child.wait().ok();
            join_reader(stdout_reader);
            join_reader(stderr_reader);
            return Err(cancel_err);
        }
        if child.try_wait()?.is_some() {
            let status = child.wait()?;
            join_reader(stdout_reader);
            join_reader(stderr_reader);
            drain_output_chunks(&rx, &mut stdout, &mut stderr, &mut dummy_activity);
            return Ok(Output {
                status,
                stdout,
                stderr,
            });
        }
        if start.elapsed() >= timeout {
            child.kill().ok();
            child.wait().ok();
            join_reader(stdout_reader);
            join_reader(stderr_reader);
            anyhow::bail!("命令执行超时");
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

pub fn command_output_with_idle_timeout(
    command: &mut Command,
    idle_timeout: Duration,
) -> anyhow::Result<Output> {
    hide_command_window(command);
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let (tx, rx) = mpsc::channel();
    let stdout_reader = child
        .stdout
        .take()
        .map(|pipe| spawn_stream_reader(pipe, OutputStream::Stdout, tx.clone()));
    let stderr_reader = child
        .stderr
        .take()
        .map(|pipe| spawn_stream_reader(pipe, OutputStream::Stderr, tx));
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut last_activity = Instant::now();

    loop {
        drain_output_chunks(&rx, &mut stdout, &mut stderr, &mut last_activity);
        if let Err(cancel_err) = crate::operations::check_current_cancelled() {
            child.kill().ok();
            child.wait().ok();
            join_reader(stdout_reader);
            join_reader(stderr_reader);
            return Err(cancel_err);
        }
        if child.try_wait()?.is_some() {
            let status = child.wait()?;
            join_reader(stdout_reader);
            join_reader(stderr_reader);
            drain_output_chunks(&rx, &mut stdout, &mut stderr, &mut last_activity);
            return Ok(Output {
                status,
                stdout,
                stderr,
            });
        }
        if last_activity.elapsed() >= idle_timeout {
            child.kill().ok();
            child.wait().ok();
            join_reader(stdout_reader);
            join_reader(stderr_reader);
            drain_output_chunks(&rx, &mut stdout, &mut stderr, &mut last_activity);
            anyhow::bail!("命令连续 {} 秒没有输出，已中止", idle_timeout.as_secs());
        }
        thread::sleep(Duration::from_millis(30));
    }
}

enum OutputStream {
    Stdout,
    Stderr,
}

enum OutputChunk {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
}

fn spawn_stream_reader<R: Read + Send + 'static>(
    mut reader: R,
    stream: OutputStream,
    sender: mpsc::Sender<OutputChunk>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buffer = [0_u8; 8192];
        while let Ok(read) = reader.read(&mut buffer) {
            if read == 0 {
                break;
            }
            let chunk = match stream {
                OutputStream::Stdout => OutputChunk::Stdout(buffer[..read].to_vec()),
                OutputStream::Stderr => OutputChunk::Stderr(buffer[..read].to_vec()),
            };
            if sender.send(chunk).is_err() {
                break;
            }
        }
    })
}

fn drain_output_chunks(
    receiver: &mpsc::Receiver<OutputChunk>,
    stdout: &mut Vec<u8>,
    stderr: &mut Vec<u8>,
    last_activity: &mut Instant,
) {
    while let Ok(chunk) = receiver.try_recv() {
        match chunk {
            OutputChunk::Stdout(bytes) => {
                let remaining = MAX_CAPTURED_OUTPUT_BYTES.saturating_sub(stdout.len());
                if remaining > 0 {
                    stdout.extend_from_slice(&bytes[..bytes.len().min(remaining)]);
                }
            }
            OutputChunk::Stderr(bytes) => {
                let remaining = MAX_CAPTURED_OUTPUT_BYTES.saturating_sub(stderr.len());
                if remaining > 0 {
                    stderr.extend_from_slice(&bytes[..bytes.len().min(remaining)]);
                }
            }
        }
        *last_activity = Instant::now();
    }
}

fn join_reader(handle: Option<thread::JoinHandle<()>>) {
    if let Some(handle) = handle {
        handle.join().ok();
    }
}

/// Drain a subprocess pipe without allowing diagnostic output to grow without
/// bound. The reader always consumes the complete stream, but retains at most
/// the first MiB for error reporting.
pub(crate) fn spawn_bounded_output_reader<R: Read + Send + 'static>(
    mut reader: R,
) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut captured = Vec::new();
        let mut buffer = [0_u8; 8192];
        while let Ok(read) = reader.read(&mut buffer) {
            if read == 0 {
                break;
            }
            let remaining = MAX_CAPTURED_OUTPUT_BYTES.saturating_sub(captured.len());
            captured.extend_from_slice(&buffer[..read.min(remaining)]);
        }
        captured
    })
}

pub(crate) fn finish_bounded_output_reader(handle: Option<thread::JoinHandle<Vec<u8>>>) -> Vec<u8> {
    handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default()
}

pub fn has_homebrew() -> bool {
    #[cfg(target_os = "macos")]
    {
        for path in ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"] {
            if std::path::Path::new(path).exists() {
                return true;
            }
        }
        managed::find_on_path("brew").is_some()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

pub fn run_in_terminal(command: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;

        let script_path = crate::util::fs::temp_named_path("docsy_run", "sh");
        let script_str = script_path.to_string_lossy().to_string();
        // Single-quote script path to prevent $, `, or " expansion inside TMPDIR.
        let single_quoted = format!("'{}'", script_str.replace('\'', "'\\''"));
        let script_content = format!(
            "#!/bin/bash\nDOCSY_TEMP_SCRIPT={single_quoted}\ntrap 'rm -f \"$DOCSY_TEMP_SCRIPT\"' EXIT INT TERM\n{command}\n"
        );
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o700)
            .open(&script_path)?;
        file.write_all(script_content.as_bytes())?;
        file.sync_all()?;
        drop(file);

        let script = r#"on run argv
    set scriptPath to item 1 of argv
    tell application "Terminal"
        activate
        do script "/bin/bash " & quoted form of scriptPath
    end tell
end run"#;
        let mut cmd = hidden_command("osascript");
        cmd.arg("-e").arg(script).arg(&script_str);
        let output = command_output_with_timeout(&mut cmd, Duration::from_secs(15))?;
        if !output.status.success() {
            let _ = std::fs::remove_file(&script_path);
            anyhow::bail!(command_failure_detail(&output));
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = command;
        anyhow::bail!("当前系统不支持通过终端自动安装")
    }
}

fn wrap_terminal_script(title: &str, body: &str, tool_name: &str) -> String {
    format!(
        r#"clear
echo "=== Docsy: {title} ==="
echo ""
{body}
STATUS=$?
echo ""
if [ $STATUS -eq 0 ]; then
    echo "========================================="
    echo "  🎉 {tool_name} 安装成功！"
    echo "  Docsy 正在实时检测并同步状态，窗口即将自动关闭..."
    echo "========================================="
    sleep 1
    MY_TTY=$(tty)
    osascript -e "tell application \"Terminal\" to close (every window whose tty of selected tab is \"$MY_TTY\")"
else
    echo "========================================="
    echo "  ❌ 安装未完成或遇到错误（退出码: $STATUS）。"
    echo "  请查看上方日志排查原因。按回车键退出..."
    echo "========================================="
    read -r
    MY_TTY=$(tty)
    osascript -e "tell application \"Terminal\" to close (every window whose tty of selected tab is \"$MY_TTY\")"
fi
"#
    )
}

fn homebrew_bootstrap_sh() -> &'static str {
    r#": # 自动检查并确保 Homebrew 运行环境与国内极速镜像
if [ "$(uname -m)" = "arm64" ]; then
    BREW_PREFIX="/opt/homebrew"
else
    BREW_PREFIX="/usr/local/Homebrew"
fi

if [ -f /opt/homebrew/bin/brew ]; then
    eval "$(/opt/homebrew/bin/brew shellenv)"
elif [ -f /usr/local/bin/brew ]; then
    eval "$(/usr/local/bin/brew shellenv)"
fi

if ! command -v brew >/dev/null 2>&1 && [ ! -f "$BREW_PREFIX/bin/brew" ]; then
    echo "============================================================"
    echo "  Docsy: 正在为您内置部署 Homebrew (中国科大/清华极速镜像免确认版)"
    echo "============================================================"
    echo ""

    if [ ! -d "$BREW_PREFIX" ] || [ ! -w "$BREW_PREFIX" ]; then
        echo "--> 1/3: 正在初始化 Homebrew 安装目录..."
        echo "⚠️  若系统提示 Password:，请直接盲敲输入电脑开机密码并按回车（输密码不显字符属于正常机制）："
        sudo mkdir -p "$BREW_PREFIX" || { echo "❌ 创建目录 $BREW_PREFIX 失败，已安全终止"; exit 1; }
        sudo chown -R "$(whoami):admin" "$BREW_PREFIX" || { echo "❌ 设置目录权限失败，已安全终止"; exit 1; }
    fi

    echo "--> 2/3: 正在通过高速 CDN 节点极速拉取部署 Homebrew 核心..."
    cd "$BREW_PREFIX" || { echo "❌ 无法进入 $BREW_PREFIX，已安全终止"; exit 1; }
    if [ "$(pwd -P)" != "$BREW_PREFIX" ]; then
        echo "❌ 当前工作目录与目标 $BREW_PREFIX 不一致，拒绝执行 git reset"
        exit 1
    fi
    git init -q || exit 1
    git config remote.origin.url "https://mirrors.ustc.edu.cn/brew.git" || exit 1
    git config remote.origin.fetch "+refs/heads/*:refs/remotes/origin/*" || exit 1
    git fetch --depth=1 origin main || {
        echo "中科大源受阻，自动切换为清华大学镜像重试..."
        git config remote.origin.url "https://mirrors.tuna.tsinghua.edu.cn/git/homebrew/brew.git" || exit 1
        git fetch --depth=1 origin main || { echo "❌ 拉取 Homebrew 仓库失败"; exit 1; }
    }
    git reset --hard FETCH_HEAD || exit 1

    if [ "$(uname -m)" != "arm64" ] && [ ! -f /usr/local/bin/brew ]; then
        sudo mkdir -p /usr/local/bin || exit 1
        sudo ln -sf "$BREW_PREFIX/bin/brew" /usr/local/bin/brew || exit 1
    fi

    echo "--> 3/3: 正在配置终端国内极速镜像源与环境变量..."
    eval "$("$BREW_PREFIX/bin/brew" shellenv)"

    ZPROFILE="$HOME/.zprofile"
    touch "$ZPROFILE"
    if ! grep -q 'brew shellenv' "$ZPROFILE" 2>/dev/null; then
        echo "eval \"\$($BREW_PREFIX/bin/brew shellenv)\"" >> "$ZPROFILE"
    fi
    if ! grep -q 'HOMEBREW_API_DOMAIN' "$ZPROFILE" 2>/dev/null; then
        echo 'export HOMEBREW_API_DOMAIN="https://mirrors.ustc.edu.cn/homebrew-bottles/api"' >> "$ZPROFILE"
        echo 'export HOMEBREW_BOTTLE_DOMAIN="https://mirrors.ustc.edu.cn/homebrew-bottles"' >> "$ZPROFILE"
        echo 'export HOMEBREW_BREW_GIT_REMOTE="https://mirrors.ustc.edu.cn/brew.git"' >> "$ZPROFILE"
    fi
fi

# 全局开启非交互及国内极速镜像通道
export HOMEBREW_API_DOMAIN="https://mirrors.ustc.edu.cn/homebrew-bottles/api"
export HOMEBREW_BOTTLE_DOMAIN="https://mirrors.ustc.edu.cn/homebrew-bottles"
export HOMEBREW_BREW_GIT_REMOTE="https://mirrors.ustc.edu.cn/brew.git"
export HOMEBREW_NO_AUTO_UPDATE=1
export HOMEBREW_NO_INSTALL_CLEANUP=1
export NONINTERACTIVE=1
"#
}

fn homebrew_ustc_install_script() -> String {
    format!(
        r#"clear
{bootstrap}
BREW_BIN="/opt/homebrew/bin/brew"
[ ! -f "$BREW_BIN" ] && BREW_BIN="/usr/local/bin/brew"

if [ -f "$BREW_BIN" ]; then
    echo ""
    echo "============================================================"
    echo "  🎉 Homebrew 已成功内置部署就绪（中科大/清华极速镜像）！"
    echo "  Docsy 正在实时检测状态，窗口即将自动关闭..."
    echo "============================================================"
    sleep 1
    MY_TTY=$(tty)
    osascript -e "tell application \"Terminal\" to close (every window whose tty of selected tab is \"$MY_TTY\")"
else
    echo ""
    echo "============================================================"
    echo "  ❌ Homebrew 部署未完成，请查看上方日志排查。"
    echo "  按回车键退出..."
    echo "============================================================"
    read -r
    MY_TTY=$(tty)
    osascript -e "tell application \"Terminal\" to close (every window whose tty of selected tab is \"$MY_TTY\")"
fi
"#,
        bootstrap = homebrew_bootstrap_sh()
    )
}

pub fn install_tools_via_terminal(tools: &[String]) -> anyhow::Result<()> {
    if tools.is_empty() {
        return Ok(());
    }
    if tools.len() == 1 && tools[0] == "homebrew" {
        return run_in_terminal(&homebrew_ustc_install_script());
    }

    let mut packages = Vec::new();
    let mut names = Vec::new();

    for t in tools {
        match t.as_str() {
            "ffmpeg" => {
                packages.push(homebrew_package(t).unwrap());
                names.push("FFmpeg（含 drawtext）");
            }
            "poppler" => {
                packages.push(homebrew_package(t).unwrap());
                names.push("Poppler");
            }
            "qpdf" => {
                packages.push(homebrew_package(t).unwrap());
                names.push("Qpdf");
            }
            _ => {}
        }
    }

    if packages.is_empty() {
        anyhow::bail!("不支持通过终端安装所选组件: {}", tools.join(", "));
    }

    let pkgs_str = packages.join(" ");
    let names_str = names.join("、");

    let body = format!(
        r#"{bootstrap}
echo "--> 正在通过 Homebrew 安装所选组件: {pkgs_str}..."
{install_command}"#,
        bootstrap = homebrew_bootstrap_sh(),
        pkgs_str = pkgs_str,
        install_command = homebrew_install_command(&packages)
    );

    let script = wrap_terminal_script(
        &format!("正在安装 {}", names_str),
        &body,
        &names_str,
    );
    run_in_terminal(&script)
}

pub fn install_via_terminal(tool_name: &str) -> anyhow::Result<()> {
    let tools: Vec<String> = tool_name
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    install_tools_via_terminal(&tools)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn exit_status(code: i32) -> std::process::ExitStatus {
        use std::os::unix::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(code << 8)
    }

    #[cfg(windows)]
    fn exit_status(code: u32) -> std::process::ExitStatus {
        use std::os::windows::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(code)
    }

    #[cfg(unix)]
    #[test]
    fn homebrew_install_command_tolerates_missing_full_formula_and_requires_drawtext() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::util::fs::temp_named_path("docsy-brew-test", "dir");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let _guard = crate::util::fs::TempDirGuard::new(dir.clone()).unwrap();
        let binary = dir.join("bin/ffmpeg");
        let command = homebrew_install_command(&["poppler"]);
        assert!(!command.contains("drawtext"));
        let ff_command = homebrew_install_command(&[homebrew_package("ffmpeg").unwrap(), "poppler"]);
        assert!(ff_command.contains("drawtext"));
        assert!(ff_command.contains("ffmpeg-full"));
        // Fake brew installs nothing useful; script must fail after drawtext checks.
        let script = format!(r#"brew() {{ return 1; }}
command() {{ return 1; }}
{ff_command}"#);
        std::fs::write(&binary, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
        let status = Command::new("/bin/bash").args(["-c", &script])
            .env("DOCSY_TEST_PREFIX", &dir)
            .status().unwrap();
        assert_eq!(status.code(), Some(1));
        let _ = command;
    }

    #[test]
    fn command_failure_includes_exit_code_when_stderr_is_empty() {
        let output = Output {
            status: exit_status(7),
            stdout: Vec::new(),
            stderr: Vec::new(),
        };
        assert_eq!(
            command_failure_detail(&output),
            "退出码 7，命令未返回错误文本"
        );
    }

    #[test]
    fn command_failure_prefers_first_stderr_line() {
        let output = Output {
            status: exit_status(2),
            stdout: b"stdout detail".to_vec(),
            stderr: b"stderr detail\nmore".to_vec(),
        };
        assert_eq!(command_failure_detail(&output), "退出码 2：stderr detail");
    }

    #[test]
    fn bounded_output_reader_drains_but_caps_diagnostics() {
        let input = std::io::Cursor::new(vec![b'x'; MAX_CAPTURED_OUTPUT_BYTES + 4096]);
        let output = finish_bounded_output_reader(Some(spawn_bounded_output_reader(input)));
        assert_eq!(output.len(), MAX_CAPTURED_OUTPUT_BYTES);
    }
}
