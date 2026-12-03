//! Find or start the OpenCode background service (the same one OpenCode.app uses).
pub mod locate;
pub mod probe;
pub mod registration;
pub mod shell_env;

use probe::ProbeResult;
use registration::Registration;
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The running service must be exactly the expected version.
    Strict,
    /// Any version is accepted.
    Reconnect,
}

#[derive(Clone)]
pub struct ServiceInfo {
    pub url: String,
    pub password: Option<String>,
    pub version: String,
}

impl fmt::Debug for ServiceInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceInfo")
            .field("url", &self.url)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("version", &self.version)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("a service is running at version {running}, expected {expected}")]
    VersionMismatch { running: String, expected: String },
    #[error("the installed CLI is version {found}, expected {expected}")]
    CliVersionMismatch { found: String, expected: String },
    #[error("the service answered 404 (incompatible)")]
    Incompatible,
    #[error("the service answered 500 (failed)")]
    Failed,
    #[error("the service did not become ready in time (last probe: {0})")]
    Timeout(String),
    #[error(transparent)]
    Locate(#[from] locate::LocateError),
    #[error("could not start the service: {0}")]
    Start(String),
}

const READY_TIMEOUT: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(100);

/// A patch release (2.4.3 vs 2.4.4) is accepted; a different major or minor is not.
/// Auto-updates of OpenCode.app move the shared service by patch releases, and the bridge does not change inside one.
pub fn compatible(found: &str, expected: &str) -> bool {
    let line = |v: &str| {
        let mut parts = v.trim_start_matches('v').split('.');
        Some((parts.next()?.to_string(), parts.next()?.to_string()))
    };
    matches!((line(found), line(expected)), (Some(a), Some(b)) if a == b)
}

fn accept(mode: Mode, expected: &str, reg: &Registration, version: String) -> Result<ServiceInfo, ServiceError> {
    if mode == Mode::Strict && !compatible(&version, expected) {
        // Never kill it: it may belong to OpenCode.app.
        return Err(ServiceError::VersionMismatch { running: version, expected: expected.to_string() });
    }
    Ok(ServiceInfo { url: reg.url.clone(), password: reg.password.clone(), version })
}

async fn start_service(cli: &Path, env: &HashMap<String, String>) -> Result<(), ServiceError> {
    let started = tokio::process::Command::new(cli)
        .args(["service", "start"])
        .env_clear()
        .envs(env)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .status();
    match tokio::time::timeout(Duration::from_secs(60), started).await {
        Ok(Ok(st)) if st.success() => return Ok(()),
        other => log::warn!("`service start` did not succeed ({}); falling back to `serve --service`", match other {
            Ok(Ok(st)) => st.to_string(),
            Ok(Err(e)) => e.to_string(),
            Err(_) => "timed out".into(),
        }),
    }
    let mut cmd = std::process::Command::new(cli);
    cmd.args(["serve", "--service"])
        .env_clear()
        .envs(env)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.spawn().map(|_| ()).map_err(|e| ServiceError::Start(e.to_string()))
}

pub async fn ensure(expected_version: &str, mode: Mode) -> Result<ServiceInfo, ServiceError> {
    ensure_with(expected_version, mode, None).await
}

/// `cli_override` is the user's saved `cliPath`; it wins over the search when it points at a program.
pub async fn ensure_with(expected_version: &str, mode: Mode, cli_override: Option<&Path>) -> Result<ServiceInfo, ServiceError> {
    let shell = shell_env::login_shell_env().await;
    let login_path = shell.as_ref().and_then(|m| m.get("PATH")).cloned();
    let env = shell_env::service_env(shell, std::env::vars().collect());
    let reg_path = registration::registration_path(&env);
    let client = probe::client();

    let mut last;
    let mut started = false;
    let deadline = Instant::now() + READY_TIMEOUT;
    loop {
        let result = match registration::read_registration(&reg_path) {
            Some(reg) => {
                let r = probe::probe(&client, &reg).await;
                log::info!("service probe: url={} pid={} -> {:?}", reg.url, reg.pid, r);
                match r {
                    ProbeResult::Ready { version, .. } => return accept(mode, expected_version, &reg, version),
                    ProbeResult::Incompatible => return Err(ServiceError::Incompatible),
                    ProbeResult::Failed => return Err(ServiceError::Failed),
                    other => other,
                }
            }
            None => ProbeResult::Unreachable,
        };
        last = format!("{result:?}");
        if result == ProbeResult::Unreachable && !started {
            let cli: PathBuf = locate::locate_cli(cli_override, login_path.as_deref())?;
            if mode == Mode::Strict {
                let found = locate::cli_version(&cli).await?;
                if !compatible(&found, expected_version) {
                    return Err(ServiceError::CliVersionMismatch { found, expected: expected_version.to_string() });
                }
            }
            start_service(&cli, &env).await?;
            started = true;
        }
        if Instant::now() >= deadline {
            return Err(ServiceError::Timeout(last));
        }
        tokio::time::sleep(POLL).await;
    }
}

pub async fn stop(cli_override: Option<&Path>) -> Result<(), ServiceError> {
    run_service_command("stop", cli_override).await
}

/// `opencode service restart`: the same service OpenCode.app uses, so every session in it restarts.
pub async fn restart(cli_override: Option<&Path>) -> Result<(), ServiceError> {
    run_service_command("restart", cli_override).await
}

async fn run_service_command(sub: &str, cli_override: Option<&Path>) -> Result<(), ServiceError> {
    let shell = shell_env::login_shell_env().await;
    let login_path = shell.as_ref().and_then(|m| m.get("PATH")).cloned();
    let env = shell_env::service_env(shell, std::env::vars().collect());
    let cli = locate::locate_cli(cli_override, login_path.as_deref())?;
    let status = tokio::process::Command::new(cli)
        .args(["service", sub])
        .env_clear()
        .envs(&env)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .map_err(|e| ServiceError::Start(e.to_string()))?;
    if status.success() {
        Ok(())
    } else {
        Err(ServiceError::Start(format!("`service {sub}` exited with {status}")))
    }
}

#[cfg(test)]
mod tests {
    use super::compatible;

    #[test]
    fn patch_releases_are_compatible_and_minor_or_major_changes_are_not() {
        assert!(compatible("2.4.3", "2.4.4"));
        assert!(compatible("2.4.4", "2.4.4"));
        assert!(compatible("v2.4.9", "2.4.4"));
        assert!(!compatible("2.5.0", "2.4.4"));
        assert!(!compatible("3.4.4", "2.4.4"));
        assert!(!compatible("garbage", "2.4.4"));
        assert!(!compatible("", "2.4.4"));
    }
}
