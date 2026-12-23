use std::{
    path::Path,
    process::{Command, ExitStatus},
};

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};

use crate::{
    store::Store,
    template::{Resolved, Shell, validate_command},
};

pub fn execute(store: &Store, id: i64, resolved: &Resolved) -> Result<i32> {
    #[cfg(windows)]
    let _console = ConsoleInterrupt::install();
    let result = run(resolved);
    match result {
        Ok(status) => {
            let code = status.code().unwrap_or(130);
            store.finish(id, Some(code), None)?;
            Ok(code)
        }
        Err(error) => {
            store.finish(id, None, Some(&format!("{error:#}")))?;
            Err(error)
        }
    }
}

#[cfg(windows)]
struct ConsoleInterrupt(bool);

#[cfg(windows)]
impl ConsoleInterrupt {
    fn install() -> Self {
        use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
        // The shell receives Ctrl+C too. Keep the recorder alive until the shell exits.
        Self(unsafe { SetConsoleCtrlHandler(Some(handle_interrupt), 1) } != 0)
    }
}

#[cfg(windows)]
impl Drop for ConsoleInterrupt {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
        if self.0 {
            unsafe { SetConsoleCtrlHandler(Some(handle_interrupt), 0) };
        }
    }
}

#[cfg(windows)]
unsafe extern "system" fn handle_interrupt(event: u32) -> windows_sys::core::BOOL {
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT};
    i32::from(matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT))
}

fn run(resolved: &Resolved) -> Result<ExitStatus> {
    validate_command(resolved.shell, &resolved.command)?;
    ensure!(
        Path::new(&resolved.cwd).is_dir(),
        "No existe el directorio {}",
        resolved.cwd
    );
    let mut process = Command::new(resolved.shell.executable());
    process.current_dir(&resolved.cwd);
    match resolved.shell {
        Shell::Powershell | Shell::Pwsh => {
            let script = format!(
                "{}\nif ($?) {{ exit 0 }}\nif ($LASTEXITCODE) {{ exit $LASTEXITCODE }}\nexit 1",
                resolved.command
            );
            let encoded = STANDARD.encode(
                script
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<_>>(),
            );
            process.args(["-NoLogo", "-NoProfile", "-EncodedCommand", &encoded]);
        }
        Shell::Cmd => {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                process.args(["/D", "/V:OFF", "/S", "/C"]);
                process.raw_arg(format!("\"{}\"", resolved.command));
            }
            #[cfg(not(windows))]
            anyhow::bail!("cmd requiere Windows");
        }
        Shell::Bash => {
            process.args(["-c", &resolved.command]);
        }
    }
    process
        .status()
        .with_context(|| format!("No se pudo ejecutar {}", resolved.shell.executable()))
}
#[derive(
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Debug,
    clap::ValueEnum,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum ConsoleMode {
    Warp,
    Interactive,
    Reuse,
    Close,
    #[default]
    Pause,
}
