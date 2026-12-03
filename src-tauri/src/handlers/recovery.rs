//! A plain way out when the OpenCode service cannot be reached at launch.
//! Four situations, each with a native dialog in ordinary words and three buttons; Retry returns to the
//! page without a relaunch.
use crate::service::{self, locate::LocateError, Mode, ServiceError, ServiceInfo};
use crate::state::AppState;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult};
use tauri_plugin_opener::OpenerExt;

#[derive(Debug, PartialEq, Eq)]
pub enum Kind {
    CliNotFound,
    CliVersion { found: String, expected: String },
    /// The program was found but would not say its version (not an OpenCode CLI).
    CliUnreadable(String),
    /// A service from another OpenCode app is running at a different version.
    OtherService { running: String, expected: String },
    StartFailed(String),
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Choice {
    Choose,
    Retry,
    Quit,
    RestartService,
    OpenLogs,
}

pub fn classify(e: &ServiceError) -> Kind {
    match e {
        ServiceError::Locate(LocateError::NotFound) => Kind::CliNotFound,
        ServiceError::Locate(LocateError::Version(why)) => Kind::CliUnreadable(why.clone()),
        ServiceError::CliVersionMismatch { found, expected } => {
            Kind::CliVersion { found: found.clone(), expected: expected.clone() }
        }
        ServiceError::VersionMismatch { running, expected } => {
            Kind::OtherService { running: running.clone(), expected: expected.clone() }
        }
        other => Kind::StartFailed(other.to_string()),
    }
}

/// The dialog's words and its three buttons, in the order the dialog shows them.
pub struct Prompt {
    pub text: String,
    pub buttons: [(&'static str, Choice); 3],
}

const INSTALL_HINT: &str = "Install it with `brew install opencode` (or `curl -fsSL https://opencode.ai/install | bash`), or choose where it is.";

pub fn prompt(kind: &Kind, log_tail: &str, log_dir: &str) -> Prompt {
    let choose = ("Choose…", Choice::Choose);
    let retry = ("Retry", Choice::Retry);
    let quit = ("Quit", Choice::Quit);
    match kind {
        Kind::CliNotFound => Prompt {
            text: format!("RustyCode needs the OpenCode command-line tool {}. {INSTALL_HINT}", crate::EXPECTED_CLI_VERSION),
            buttons: [choose, retry, quit],
        },
        Kind::CliVersion { found, expected } => Prompt {
            text: format!(
                "RustyCode needs OpenCode {expected}, but the command-line tool it found is {found}. \
                 Run `opencode upgrade {expected}` in a terminal, or choose another copy."
            ),
            buttons: [choose, retry, quit],
        },
        Kind::CliUnreadable(_) => Prompt {
            text: format!(
                "The program RustyCode found did not report an OpenCode version, so it cannot be used. \
                 Choose the OpenCode command-line tool {}. {INSTALL_HINT}",
                crate::EXPECTED_CLI_VERSION
            ),
            buttons: [choose, retry, quit],
        },
        Kind::OtherService { running, expected } => Prompt {
            text: format!(
                "OpenCode {running} is already running in the background (RustyCode needs {expected}). \
                 Quit the other OpenCode app, or restart the service. Restarting also ends that app's open sessions and terminals."
            ),
            buttons: [("Restart service", Choice::RestartService), retry, quit],
        },
        Kind::StartFailed(why) => {
            let tail = if log_tail.is_empty() { "No service log was found.".to_string() } else { format!("Last lines of the service log:\n{log_tail}") };
            Prompt {
                text: format!("The OpenCode service did not start ({why}).\n\n{tail}\n\nLogs are in {log_dir}."),
                buttons: [("Open Logs", Choice::OpenLogs), retry, quit],
            }
        }
    }
}

/// The last `n` lines, leaving out any line that could carry a secret.
pub fn tail_redacted(text: &str, n: usize) -> String {
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| {
            let lower = l.to_lowercase();
            const SECRET_WORDS: [&str; 8] = ["password", "authorization", "token", "secret", "bearer", "api_key", "apikey", "api-key"];
            let credential_in_url = lower.split("://").skip(1).any(|rest| rest.split('/').next().is_some_and(|host| host.contains('@')));
            !SECRET_WORDS.iter().any(|w| lower.contains(w)) && !lower.contains("sk-") && !credential_in_url
        })
        .collect();
    let start = kept.len().saturating_sub(n);
    kept[start..].join("\n")
}

fn log_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".local/share/opencode/log"))
}

fn service_log_tail() -> String {
    let Some(dir) = log_dir() else { return String::new() };
    let newest = std::fs::read_dir(&dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "log"))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
    newest
        .and_then(|e| std::fs::read_to_string(e.path()).ok())
        .map(|t| tail_redacted(&t, 20))
        .unwrap_or_default()
}

fn ask(app: &AppHandle, p: &Prompt) -> Choice {
    let labels = p.buttons.map(|b| b.0.to_string());
    let result = app
        .dialog()
        .message(p.text.clone())
        .title("RustyCode")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::YesNoCancelCustom(labels[0].clone(), labels[1].clone(), labels[2].clone()))
        .blocking_show_with_result();
    match result {
        MessageDialogResult::Custom(label) => p.buttons.iter().find(|b| b.0 == label).map(|b| b.1).unwrap_or(Choice::Quit),
        _ => Choice::Quit,
    }
}

/// Shows the dialog for `error` until the service is reachable or the user quits.
pub async fn recover(app: &AppHandle, mode: Mode, mut error: ServiceError) -> Result<ServiceInfo, ServiceError> {
    let state = app.state::<AppState>();
    loop {
        let kind = classify(&error);
        log::warn!("service unreachable at launch: {kind:?}");
        let log_dir_text = log_dir().map(|d| d.display().to_string()).unwrap_or_default();
        let p = prompt(&kind, &service_log_tail(), &log_dir_text);
        let handle = app.clone();
        let choice = tauri::async_runtime::spawn_blocking(move || ask(&handle, &p)).await.unwrap_or(Choice::Quit);
        match choice {
            Choice::Quit => {
                app.exit(0);
                return Err(error);
            }
            Choice::Retry => {}
            Choice::OpenLogs => {
                if let Some(d) = log_dir() {
                    let _ = app.opener().open_path(d.display().to_string(), None::<&str>);
                }
                continue;
            }
            Choice::Choose => {
                let handle = app.clone();
                let picked = tauri::async_runtime::spawn_blocking(move || {
                    handle.dialog().file().set_title("Choose the OpenCode command-line tool").blocking_pick_file().and_then(|f| f.into_path().ok())
                })
                .await
                .ok()
                .flatten();
                let Some(path) = picked else { continue };
                match service::locate::cli_version(&path).await {
                    Ok(found) if service::compatible(&found, crate::EXPECTED_CLI_VERSION) => {
                        state.settings.set_string("cliPath", &path.display().to_string());
                    }
                    Ok(found) => {
                        error = ServiceError::CliVersionMismatch { found, expected: crate::EXPECTED_CLI_VERSION.to_string() };
                        continue;
                    }
                    Err(e) => {
                        error = ServiceError::Locate(e);
                        continue;
                    }
                }
            }
            Choice::RestartService => {
                let cli = state.settings.get_string("cliPath").map(PathBuf::from);
                if let Err(e) = service::restart(cli.as_deref()).await {
                    error = e;
                    continue;
                }
            }
        }
        let cli = state.settings.get_string("cliPath").map(PathBuf::from);
        match service::ensure_with(crate::EXPECTED_CLI_VERSION, mode, cli.as_deref()).await {
            Ok(info) => return Ok(info),
            Err(e) => error = e,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(kind: &Kind) -> String {
        prompt(kind, "", "/logs").text
    }

    #[test]
    fn each_error_kind_says_what_to_do() {
        assert!(text(&Kind::CliNotFound).contains("brew install opencode"));
        assert!(text(&Kind::CliNotFound).contains(crate::EXPECTED_CLI_VERSION));
        let v = text(&Kind::CliVersion { found: "2.5.0".into(), expected: "2.4.3".into() });
        assert!(v.contains("2.5.0") && v.contains("2.4.3") && v.contains("opencode upgrade 2.4.3"));
        let o = text(&Kind::OtherService { running: "2.5.0".into(), expected: "2.4.3".into() });
        assert!(o.contains("already running") && o.contains("restart the service"));
        assert!(text(&Kind::CliUnreadable("x".into())).contains("did not report an OpenCode version"));
    }

    #[test]
    fn buttons_match_the_situation() {
        let labels = |k: &Kind| prompt(k, "", "").buttons.map(|b| b.0);
        assert_eq!(labels(&Kind::CliNotFound), ["Choose…", "Retry", "Quit"]);
        assert_eq!(labels(&Kind::OtherService { running: "a".into(), expected: "b".into() }), ["Restart service", "Retry", "Quit"]);
        assert_eq!(labels(&Kind::StartFailed("x".into())), ["Open Logs", "Retry", "Quit"]);
    }

    #[test]
    fn errors_are_classified() {
        assert_eq!(classify(&ServiceError::Locate(LocateError::NotFound)), Kind::CliNotFound);
        assert_eq!(
            classify(&ServiceError::VersionMismatch { running: "a".into(), expected: "b".into() }),
            Kind::OtherService { running: "a".into(), expected: "b".into() }
        );
        assert!(matches!(classify(&ServiceError::Failed), Kind::StartFailed(_)));
    }

    #[test]
    fn the_log_tail_never_shows_a_secret() {
        let log = "start\nOPENCODE_SERVER_PASSWORD=hunter2\nAuthorization: Basic abc\nfine line\nPassword reset\nOPENAI_API_KEY=sk-abc\nx-api-key: z\nGET /x?token=1\nhttp://user:pw@host/x\nlast";
        let out = tail_redacted(log, 20);
        assert!(!out.to_lowercase().contains("password"));
        assert!(!out.to_lowercase().contains("authorization"));
        assert_eq!(out, "start\nfine line\nlast");
    }

    #[test]
    fn the_log_tail_keeps_only_the_last_lines() {
        let log: String = (1..=30).map(|n| format!("line {n}\n")).collect();
        let out = tail_redacted(&log, 20);
        assert_eq!(out.lines().count(), 20);
        assert!(out.starts_with("line 11") && out.ends_with("line 30"));
    }

    #[test]
    fn the_failed_start_dialog_shows_the_redacted_tail_and_folder() {
        let p = prompt(&Kind::StartFailed("timeout".into()), "some line", "/logs");
        assert!(p.text.contains("some line") && p.text.contains("/logs"));
    }
}
