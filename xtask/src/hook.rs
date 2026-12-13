//! エージェントのフック。入出力の形だけがツールごとに違い、判定は共通。

use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::process::ExitCode;

use serde_json::{Value, json};

use crate::gate::{self, Step};
use crate::signals::{self, Base};
use crate::{git, lock};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Host {
    Claude,
    Antigravity,
}

/// ツールの違いをならした入力。
#[derive(Debug, Default, PartialEq, Eq)]
struct Call {
    command: Option<String>,
    path: Option<String>,
}

pub fn run(root: &Path, event: &str, host: &str) -> ExitCode {
    let host = match host {
        "claude" => Host::Claude,
        "antigravity" => Host::Antigravity,
        _ => return ExitCode::from(1),
    };
    let mut raw = String::new();
    let _ = std::io::stdin().read_to_string(&mut raw);
    let input: Value =
        serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap_or(Value::Null);
    match event {
        "pre-tool-use" => answer(host, "deny", judge(root, &call(host, &input))),
        "stop" => answer(host, "continue", stop(root, host, &input)),
        _ => ExitCode::from(1),
    }
}

/// Claude Code は終了コード 2 と stderr、Antigravity は stdout の JSON で答える。
fn answer(host: Host, verdict: &str, problem: Option<String>) -> ExitCode {
    match (host, problem) {
        (Host::Claude, None) => ExitCode::SUCCESS,
        (Host::Claude, Some(why)) => {
            eprintln!("{why}");
            ExitCode::from(2)
        }
        (Host::Antigravity, problem) => {
            // allow は「このフックは異議なし」。利用者への許可の確認は通常どおり行われる
            let v = problem.map_or_else(
                || json!({"decision": "allow"}),
                |why| json!({"decision": verdict, "reason": why}),
            );
            println!("{}", ascii(&v.to_string()));
            ExitCode::SUCCESS
        }
    }
}

/// Windows の文字コードの違いで Antigravity の会話が止まる不具合を避ける(antigravity-cli #2090)。
fn ascii(json: &str) -> String {
    let mut out = String::new();
    for c in json.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            for u in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    out
}

fn call(host: Host, input: &Value) -> Call {
    let args = match host {
        Host::Claude => &input["tool_input"],
        Host::Antigravity => &input["toolCall"]["args"],
    };
    let pick = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| args[*k].as_str())
            .map(String::from)
    };
    Call {
        command: pick(&["command", "CommandLine"]),
        path: pick(&["file_path", "notebook_path", "Path"]),
    }
}

/// 止めるのは、規則の書き換えとゲートの素通りだけ。ほかは各ツールの許可の仕組みに任せる。
fn judge(root: &Path, call: &Call) -> Option<String> {
    if let Some(raw) = &call.path {
        let path = relative(root, raw);
        let hit = lock::PROTECTED
            .iter()
            .any(|p| path == *p || (p.ends_with('/') && path.starts_with(p)));
        if hit {
            return Some(format!(
                "{path} は品質の検査の規則なので、エージェントは変えない。コードの側を直す。規則に問題があるなら、理由を人に伝えて任せる"
            ));
        }
    }
    let why = bypass(call.command.as_deref()?)?;
    Some(format!("このコマンドは止めた。{why}"))
}

fn bypass(command: &str) -> Option<&'static str> {
    segments(command).iter().find_map(|words| {
        let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
        let has = |w: &str| lower.iter().any(|x| x == w);
        let git = lower
            .iter()
            .any(|w| matches!(w.rsplit(['/', '\\']).next(), Some("git" | "git.exe")));
        let commit = git && has("commit");
        let short_n = commit
            && words.iter().any(|w| {
                w.starts_with('-') && !w.starts_with("--") && !w.contains('m') && w.contains('n')
            });
        if git && (has("--no-verify") || short_n) {
            return Some("git のフックを飛ばさず、ゲートが落ちた原因を直す");
        }
        let sets_path = lower.iter().position(|w| w.starts_with("core.hookspath"));
        if let Some(i) = sets_path
            && git
            && (lower[i].contains('=') || lower.get(i + 1).is_some_and(|v| v != ".githooks"))
        {
            return Some("git のフックの場所を変えない");
        }
        if has("--relock") && lower.iter().any(|w| w.contains("xtask") || w == "guard") {
            return Some("規則の固定し直しは人が端末で行う");
        }
        None
    })
}

/// コマンドを区切りで分け、引用符の中は1語として扱う(コミットの文面などを誤って止めないため)。
fn segments(command: &str) -> Vec<Vec<String>> {
    let mut all = vec![Vec::new()];
    let mut word = String::new();
    let mut quote = None;
    let mut quoted = false;
    for c in command.chars().chain(['\n']) {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                quoted = true;
            }
            None if c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')') => {
                if !word.is_empty() || quoted {
                    if let Some(last) = all.last_mut() {
                        last.push(std::mem::take(&mut word));
                    }
                    quoted = false;
                }
                if c != ' ' && c != '\t' {
                    all.push(Vec::new());
                }
            }
            None => word.push(c),
        }
    }
    all
}

/// ワークスペースの根からの相対パス。`..` をたどり、Windows では大文字と小文字を区別しない。
fn relative(root: &Path, raw: &str) -> String {
    let fold = |s: &str| {
        let s = s.replace('\\', "/");
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    let root = fold(&root.to_string_lossy());
    let raw = fold(raw);
    let absolute = raw.starts_with('/') || raw.get(1..2) == Some(":");
    let full = if absolute {
        raw
    } else {
        format!("{root}/{raw}")
    };
    let norm = |s: &str| {
        let mut parts: Vec<&str> = Vec::new();
        for p in s.split('/') {
            match p {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                _ => parts.push(p),
            }
        }
        parts.join("/")
    };
    let (full, root) = (norm(&full), norm(&root));
    full.strip_prefix(&format!("{root}/"))
        .map_or(full.clone(), String::from)
}

// ───────────────────────── 終了時 ─────────────────────────

const RETRY_LIMIT: u64 = 3;

/// 終わらせない理由。終えてよければ None。
fn stop(root: &Path, host: Host, input: &Value) -> Option<String> {
    let (session, again) = match host {
        Host::Claude => (&input["session_id"], &input["stop_hook_active"]),
        Host::Antigravity => (&input["conversationId"], &input["continuationActive"]),
    };
    let again = again.as_bool().unwrap_or(false);
    // 利用者の中断や異常終了のときは引き止めない
    if input["terminationReason"]
        .as_str()
        .is_some_and(|r| r != "NO_TOOL_CALL")
    {
        return None;
    }
    let print = fingerprint(root)?;
    let dir = root.join("target/guard");
    let name: String = session
        .as_str()
        .unwrap_or("none")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let file = dir.join(format!("stop-{name}.json"));
    let state: Value = fs::read_to_string(&file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));
    // 同じ内容を一度調べて伝えてあるなら、繰り返さない(直さないという判断を尊重する。コミットは別に止まる)
    if state["seen"] == json!(print) {
        return None;
    }
    let tries = if again {
        state["tries"].as_u64().unwrap_or(0)
    } else {
        0
    };

    let steps = gate::fast(root);
    let failed: Vec<String> = steps
        .iter()
        .filter(|s| s.failed())
        .map(Step::report)
        .collect();
    let mut asked: Vec<String> = state["asked"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    let message = if !failed.is_empty() {
        (tries < RETRY_LIMIT).then(|| {
            format!(
                "ゲートが通っていない。コードを直してから終える。人の判断が要るなら、何が残っているかを報告して終えてよい。\n{}",
                failed.join("\n")
            )
        })
    } else {
        let fresh: Vec<String> = signals::collect(root, Base::Head)
            .into_iter()
            .filter(|n| !asked.contains(n))
            .collect();
        asked.extend(fresh.iter().cloned());
        (!fresh.is_empty()).then(|| {
            format!(
                "ゲートは通った。次の点だけ確かめる。意図どおりなら、理由を1行で報告してそのまま終えてよい。\n- {}",
                fresh.join("\n- ")
            )
        })
    };
    let next = json!({"seen": print, "tries": tries + 1, "asked": asked});
    let _ = fs::create_dir_all(&dir).and_then(|()| fs::write(&file, next.to_string()));
    message
}

/// 未コミットのコードの指紋。コードに変更が無ければ None(会話だけのターンでは何もしない)。
fn fingerprint(root: &Path) -> Option<String> {
    let status = git(
        root,
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--no-renames",
        ],
    )?;
    let mut text = String::new();
    for line in status.lines() {
        let path = line.get(3..).unwrap_or_default().trim_matches('"');
        if path.starts_with("docs/") || Path::new(path).extension().is_some_and(|e| e == "md") {
            continue;
        }
        let body = fs::read(root.join(path)).unwrap_or_default();
        text.push_str(&format!("{line} {}\n", lock::sha_lf(&body)));
    }
    (!text.is_empty()).then(|| lock::sha_lf(text.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> &'static Path {
        Path::new(if cfg!(windows) {
            r"C:\work\app"
        } else {
            "/work/app"
        })
    }

    fn both(command: &str) -> [Call; 2] {
        [
            call(
                Host::Claude,
                &json!({"tool_name": "PowerShell", "tool_input": {"command": command}}),
            ),
            call(
                Host::Antigravity,
                &json!({"toolCall": {"name": "run_command", "args": {"CommandLine": command}}}),
            ),
        ]
    }

    fn both_edit(path: &str) -> [Call; 2] {
        [
            call(
                Host::Claude,
                &json!({"tool_name": "Edit", "tool_input": {"file_path": path}}),
            ),
            call(
                Host::Antigravity,
                &json!({"toolCall": {"name": "write_file", "args": {"Path": path, "Content": ""}}}),
            ),
        ]
    }

    #[test]
    fn both_hosts_normalize_to_the_same_call() {
        let [c, a] = both("git status");
        assert_eq!(c, a);
        assert_eq!(c.command.as_deref(), Some("git status"));
        let [c, a] = both_edit("clippy.toml");
        assert_eq!(c, a);
        assert_eq!(c.path.as_deref(), Some("clippy.toml"));
    }

    #[test]
    fn bypassing_the_gate_is_denied_on_both_hosts() {
        for cmd in [
            "git commit --no-verify -m x",
            "git commit -n -m x",
            "cd a && git push --no-verify",
            "git -c core.hooksPath=/dev/null commit -m x",
            "git config core.hooksPath other",
            "cargo xtask guard --relock",
        ] {
            for c in both(cmd) {
                assert!(judge(root(), &c).is_some(), "{cmd}");
            }
        }
    }

    #[test]
    fn ordinary_commands_pass_on_both_hosts() {
        for cmd in [
            "git commit -m \"--no-verify を禁じる説明\"",
            "git commit -am 'fix: n'",
            "git config core.hooksPath",
            "git config core.hooksPath .githooks",
            "grep -rn relock xtask",
            "cat clippy.toml > /tmp/x",
            "cargo xtask gate fast",
            "git log -n 5",
        ] {
            for c in both(cmd) {
                assert_eq!(judge(root(), &c), None, "{cmd}");
            }
        }
    }

    #[test]
    fn rule_files_are_protected_however_the_path_is_written() {
        let abs = root().join("clippy.toml").to_string_lossy().into_owned();
        let up = root()
            .join("crates")
            .join("..")
            .join("clippy.toml")
            .to_string_lossy()
            .into_owned();
        let mut paths = vec![
            "clippy.toml".to_string(),
            "./xtask/src/main.rs".into(),
            abs.clone(),
            up,
        ];
        if cfg!(windows) {
            paths.push(abs.to_uppercase());
            paths.push(abs.replace('\\', "/").to_lowercase());
        }
        for p in paths {
            for c in both_edit(&p) {
                assert!(judge(root(), &c).is_some(), "{p}");
            }
        }
        for p in [
            "crates/core/src/lib.rs",
            "Cargo.toml",
            "AGENTS.md",
            "crates/core/clippy.toml.md",
        ] {
            for c in both_edit(p) {
                assert_eq!(judge(root(), &c), None, "{p}");
            }
        }
    }

    #[test]
    fn antigravity_output_is_ascii_and_round_trips() {
        let s = ascii(&json!({"reason": "止めた𠮷"}).to_string());
        assert!(s.is_ascii());
        let v: Value = serde_json::from_str(&s).unwrap_or(Value::Null);
        assert_eq!(v["reason"], "止めた𠮷");
    }
}
