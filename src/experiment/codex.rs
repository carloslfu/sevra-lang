//! Optional local Codex CLI adapter for a user-initiated programming study.
//! No auth file reads. No API fallback. No arbitrary model-supplied commands.
//! The caller must independently check plan eligibility, credits and billing.
use super::{Completion, Failure, Identity, Prompt, Provider, Usage};
use serde_json::Value;
use std::{
    fs::File,
    io::{self, Read, Seek, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const MODEL: &str = "gpt-6.3-astra";
const MAX_STREAM: u64 = 1024 * 1024;

pub struct Codex {
    version: String,
    timeout: Duration,
}

fn command(cwd: &Path) -> Command {
    let mut cmd = Command::new("codex");
    cmd.current_dir(cwd).env_clear().stdin(Stdio::null());
    for name in [
        "HOME",
        "PATH",
        "USER",
        "LANG",
        "TMPDIR",
        "CODEX_HOME",
        "VOLTA_HOME",
        "SystemRoot",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "TEMP",
        "TMP",
    ] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    cmd
}

fn logged_in(status: &str) -> bool {
    status.trim() == "Logged in using ChatGPT"
}

fn options(cmd: &mut Command) {
    cmd.args([
        "exec",
        "--ignore-user-config",
        "--ephemeral",
        "--json",
        "--strict-config",
        "--skip-git-repo-check",
        "--sandbox",
        "read-only",
        "--model",
        MODEL,
        "-c",
        "forced_login_method=\"chatgpt\"",
        "-c",
        "model_provider=\"openai\"",
        "-c",
        "model_reasoning_effort=\"low\"",
        "-c",
        "web_search=\"disabled\"",
        "-c",
        "approval_policy=\"never\"",
        "-c",
        "project_doc_max_bytes=0",
    ]);
    for feature in [
        "apps",
        "hooks",
        "multi_agent",
        "multi_agent_v2",
        "unified_exec",
        "shell_tool",
        "in_app_browser",
        "image_generation",
        "skill_search",
        "view_image",
        "skill_mcp_dependency_install",
        "memories",
        "shell_snapshot",
    ] {
        cmd.args(["--disable", feature]);
    }
}

// Anonymous temporary files avoid blocking on a full pipe. Never publish or
// print the raw stream, which may contain metadata or private diagnostics.
fn capture(mut cmd: Command, timeout: Duration) -> io::Result<(bool, String, String)> {
    fn contents(mut file: File) -> io::Result<String> {
        file.rewind()?;
        let mut buf = String::new();
        file.take(MAX_STREAM + 1).read_to_string(&mut buf)?;
        if buf.len() as u64 > MAX_STREAM {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(buf)
    }
    let out = tempfile::tempfile()?;
    let err = tempfile::tempfile()?;
    let mut child = cmd
        .stdout(out.try_clone()?)
        .stderr(err.try_clone()?)
        .spawn()?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None)
                if start.elapsed() < timeout
                    && [&out, &err]
                        .iter()
                        .all(|f| f.metadata().is_ok_and(|m| m.len() <= MAX_STREAM)) =>
            {
                std::thread::sleep(Duration::from_millis(50))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(if start.elapsed() >= timeout {
                    io::ErrorKind::TimedOut
                } else {
                    io::ErrorKind::InvalidData
                }
                .into());
            }
        }
    };
    Ok((status.success(), contents(out)?, contents(err)?))
}

fn authentication(dir: &Path) -> io::Result<bool> {
    let mut cmd = command(dir);
    cmd.args(["login", "status"]);
    let (ok, out, err) = capture(cmd, Duration::from_secs(10))?;
    Ok(ok && logged_in(&(out + &err)))
}
impl Codex {
    /// Check the CLI and login mode without sending a model request. This
    /// cannot prove account entitlement or remaining allowance.
    pub fn preflight() -> std::result::Result<Identity, Failure> {
        let dir = tempfile::tempdir().map_err(|_| Failure::Unavailable)?;
        let check = |cmd| capture(cmd, Duration::from_secs(10)).map_err(|_| Failure::Unavailable);
        let mut cmd = command(dir.path());
        cmd.arg("--version");
        let (ok, out, _) = check(cmd)?;
        let version = out.trim();
        if !ok || !version.starts_with("codex-cli ") || version.len() > 80 || version.contains('\n')
        {
            return Err(Failure::Unavailable);
        }
        let mut help = command(dir.path());
        options(&mut help);
        help.arg("--help");
        let (ok, out, _) = check(help)?;
        if !ok
            || ![
                "--ignore-user-config",
                "--output-schema",
                "--json",
                "--ephemeral",
            ]
            .iter()
            .all(|flag| out.contains(flag))
        {
            return Err(Failure::Unavailable);
        }
        if !authentication(dir.path()).unwrap_or(false) {
            return Err(Failure::Authentication);
        }
        Ok(Self {
            version: version.into(),
            timeout: Duration::ZERO,
        }
        .identity())
    }
    /// Construction deliberately requires explicit opt-in by the host.
    pub fn connect(
        allow_subscription_usage: bool,
        timeout: Duration,
    ) -> std::result::Result<Self, Failure> {
        if !allow_subscription_usage || !(5..=300).contains(&timeout.as_secs()) {
            return Err(Failure::Unavailable);
        }
        Ok(Self {
            version: Self::preflight()?.client,
            timeout,
        })
    }
    fn invoke(&self, request: &Prompt) -> io::Result<Completion> {
        let dir = tempfile::tempdir()?;
        if !authentication(dir.path())? {
            return Ok(Completion::failed(Failure::Authentication));
        }
        let schema = dir.path().join("response.schema.json");
        std::fs::write(&schema, request.schema.to_string())?;
        let mut input = tempfile::tempfile()?;
        input.write_all(request.text.as_bytes())?;
        input.rewind()?;
        let mut cmd = command(dir.path());
        options(&mut cmd);
        cmd.arg("--output-schema").arg(schema).arg("-").stdin(input);
        let (ok, out, err) = capture(cmd, self.timeout)?;
        Ok(parse(ok, &out, &err))
    }
}
impl Provider for Codex {
    fn identity(&self) -> Identity {
        Identity {
            provider: "codex-chatgpt".into(),
            model: MODEL.into(),
            effort: "low".into(),
            client: self.version.clone(),
        }
    }
    fn generate(&mut self, request: &Prompt) -> Completion {
        match self.invoke(request) {
            Ok(completion) => completion,
            Err(err) => Completion::failed(match err.kind() {
                io::ErrorKind::TimedOut => Failure::Timeout,
                io::ErrorKind::NotFound => Failure::Unavailable,
                io::ErrorKind::InvalidData => Failure::Protocol,
                _ => Failure::Transport,
            }),
        }
    }
}

fn classify(text: &str) -> Failure {
    let lower = text.to_ascii_lowercase();
    if [
        "usage_limit",
        "usage limit",
        "quota",
        "rate limit",
        "rate_limit",
        "429",
        "out of credits",
    ]
    .iter()
    .any(|s| lower.contains(s))
    {
        Failure::Quota
    } else if [
        "401",
        "403",
        "login",
        "sign in",
        "authentication",
        "unauthorized",
    ]
    .iter()
    .any(|s| lower.contains(s))
    {
        Failure::Authentication
    } else {
        Failure::Transport
    }
}

fn parse(ok: bool, stream: &str, err: &str) -> Completion {
    let mut usage = None;
    let mut message = None;
    let mut failure = None;
    for line in stream.lines().filter(|s| !s.trim().is_empty()) {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            failure = Some(Failure::Protocol);
            continue;
        };
        match event["type"].as_str() {
            Some("thread.started" | "turn.started") => {}
            Some("item.started" | "item.updated" | "item.completed") => {
                let item = &event["item"];
                match item["type"].as_str() {
                    Some("agent_message") if event["type"] == "item.completed" => {
                        message = item["text"]
                            .as_str()
                            .and_then(|s| serde_json::from_str::<Value>(s).ok())
                    }
                    Some("reasoning" | "agent_message") => {}
                    _ => failure = Some(Failure::UnexpectedTool),
                }
            }
            Some("turn.completed") => {
                if usage.is_some() {
                    failure = Some(Failure::Protocol)
                }
                let mut raw = event["usage"].clone();
                if let Some(keys) = raw.as_object_mut() {
                    keys.entry("reasoning_output_tokens").or_insert(0.into());
                }
                usage = serde_json::from_value::<Usage>(raw).ok();
            }
            Some("error" | "turn.failed") => failure = Some(classify(line)),
            _ => failure = Some(Failure::Protocol),
        }
    }
    if !ok {
        let status = classify(err);
        if failure.is_none() || status == Failure::Quota {
            failure = Some(status)
        }
    }
    let result = match (failure, message, usage) {
        (Some(f), _, _) => Err(f),
        (None, Some(json), Some(_)) => Ok(json),
        _ => Err(Failure::Protocol),
    };
    Completion { result, usage }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_api_key_fallback_or_implicit_activation() {
        assert!(!logged_in("Logged in using an API key"));
        assert!(!logged_in("Logged in using ChatGPT\nanything else"));
        assert!(Codex::connect(false, Duration::from_secs(60)).is_err());
        let mut cmd = command(Path::new("."));
        options(&mut cmd);
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy()).collect();
        for flag in [
            "--ignore-user-config",
            "read-only",
            "forced_login_method=\"chatgpt\"",
            "--ephemeral",
            "shell_tool",
            "hooks",
        ] {
            assert!(args.iter().any(|a| a == flag))
        }
        assert!(
            cmd.get_envs()
                .all(|(k, _)| !k.to_string_lossy().contains("API_KEY"))
        );
    }

    #[test]
    fn only_a_single_structured_turn_is_accepted() {
        let stream = r#"{"type":"thread.started","thread_id":"omitted"}
{"type":"turn.started"}
{"type":"item.completed","item":{"type":"agent_message","text":"{\"program\":\"query finish\"}"}}
{"type":"turn.completed","usage":{"input_tokens":30,"cached_input_tokens":8,"output_tokens":20,"reasoning_output_tokens":4}}"#;
        let completion = parse(true, stream, "");
        assert_eq!(completion.result.unwrap()["program"], "query finish");
        assert_eq!(completion.usage.unwrap().total(), 50);
        let tool = r#"{"type":"item.started","item":{"type":"command_execution"}}"#;
        assert_eq!(
            parse(true, &format!("{tool}\n{stream}"), "").result,
            Err(Failure::UnexpectedTool)
        );
        assert_eq!(
            parse(true, &format!("{stream}\n{stream}"), "").result,
            Err(Failure::Protocol)
        );
        assert_eq!(
            parse(
                false,
                r#"{"type":"turn.failed","error":{"message":"usage limit"}}"#,
                ""
            )
            .result,
            Err(Failure::Quota)
        );
        assert_eq!(
            parse(false, "", "401 unauthorized").result,
            Err(Failure::Authentication)
        );
        assert_eq!(parse(true, "", "").result, Err(Failure::Protocol));
    }
}
