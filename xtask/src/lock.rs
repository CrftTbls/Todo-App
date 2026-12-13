//! 規則のファイルを固定する。lint を緩めてゲートを通す抜け道をふさぐ。

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, IsTerminal as _, Write as _};
use std::path::Path;
use std::process::ExitCode;

use serde_json::Value;
use sha2::{Digest as _, Sha256};

pub const LOCK_FILE: &str = ".guard/lock.json";

/// エージェントが変えない場所(前方一致)。編集の直前にも止める。
/// `.claude/settings.json` は利用者がプラグインや許可を足すので、hooks の部分だけを固定する。
pub const PROTECTED: &[&str] = &[
    "clippy.toml",
    "deny.toml",
    "rustfmt.toml",
    "rust-toolchain.toml",
    ".cargo/",
    ".config/nextest.toml",
    ".githooks/",
    ".github/workflows/gate.yml",
    ".guard/",
    ".agents/hooks.json",
    "xtask/",
    "crates/ui/src/generated.rs",
];

const LOCKED: &[&str] = &[
    "clippy.toml",
    "deny.toml",
    "rustfmt.toml",
    "rust-toolchain.toml",
    ".cargo/config.toml",
    ".cargo/mutants.toml",
    ".config/nextest.toml",
    ".githooks/pre-commit",
    ".githooks/pre-push",
    ".github/workflows/gate.yml",
    ".agents/hooks.json",
    "xtask/Cargo.toml",
    "xtask/src/main.rs",
    "xtask/src/dup.rs",
    "xtask/src/gate.rs",
    "xtask/src/hook.rs",
    "xtask/src/lock.rs",
    "xtask/src/signals.rs",
    "crates/ui/src/generated.rs",
];

/// 固定した内容からのずれ。
pub fn check(root: &Path) -> Vec<String> {
    let saved: Option<BTreeMap<String, String>> = fs::read_to_string(root.join(LOCK_FILE))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());
    let Some(saved) = saved else {
        return vec![format!(
            "{LOCK_FILE} が無い。人が `cargo xtask guard --relock` を実行する"
        )];
    };
    let mut out: Vec<String> = current(root)
        .into_iter()
        .filter(|(k, v)| saved.get(k) != Some(v))
        .map(|(k, _)| {
            format!(
                "{k} が固定した内容と違う。変更を元に戻し、規則ではなくコードを直す。規則の側に問題があるなら、理由を人に伝えて任せる"
            )
        })
        .collect();
    out.extend(lint_escapes(root));
    out
}

fn current(root: &Path) -> BTreeMap<String, String> {
    let mut map: BTreeMap<String, String> = LOCKED
        .iter()
        .map(|f| {
            let hash = fs::read(root.join(f)).map_or_else(|_| "missing".into(), |b| sha_lf(&b));
            ((*f).to_string(), hash)
        })
        .collect();
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default();
    map.insert(
        "Cargo.toml [workspace.lints]".into(),
        sha_lf(lints_section(&manifest).as_bytes()),
    );
    let hooks = fs::read_to_string(root.join(".claude/settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .map(|v| v["hooks"].to_string())
        .unwrap_or_default();
    map.insert(
        ".claude/settings.json の hooks".into(),
        sha_lf(hooks.as_bytes()),
    );
    map
}

/// 固定ファイルに触れずに lint を外す書き方。
fn lint_escapes(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for (path, text) in crate::signals::sources(root, "rs") {
        if path == "crates/ui/src/generated.rs" {
            continue;
        }
        for (i, line) in text.lines().enumerate() {
            let code = line.trim_start();
            let allow = code.starts_with("#[allow(") || code.starts_with("#![allow(");
            let hidden = code.contains("cfg_attr(") && code.contains("allow(");
            if allow || hidden {
                out.push(format!(
                    "{path}:{} で allow を使っている。指摘どおりに直すか、#[expect(lint, reason = \"...\")] を使う",
                    i + 1
                ));
            }
        }
    }
    for (path, text) in crate::signals::sources(root, "toml") {
        if !path.ends_with("/Cargo.toml") {
            continue;
        }
        let compact: String = text.split_whitespace().collect();
        if !compact.contains("[lints]workspace=true") && !compact.contains("lints.workspace=true") {
            out.push(format!(
                "{path} に `[lints] workspace = true` が無い。新しいクレートにも同じ lint を当てる"
            ));
        }
    }
    out
}

fn lints_section(manifest: &str) -> String {
    let mut inside = false;
    let mut out = String::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.starts_with("[workspace.lints");
        }
        if inside && !line.is_empty() && !line.starts_with('#') {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// 固定し直す。最初の1回を除き、端末での確認の入力を求める。
pub fn relock(root: &Path) -> ExitCode {
    let committed = crate::git(root, &["cat-file", "-e", &format!("HEAD:{LOCK_FILE}")]).is_some();
    if committed || root.join(LOCK_FILE).exists() {
        if !io::stdin().is_terminal() {
            eprintln!("固定し直しは、人が端末で実行する");
            return ExitCode::from(1);
        }
        for line in check(root) {
            println!("- {line}");
        }
        print!("今の内容で規則を固定し直す。よければ yes と入力: ");
        let _ = io::stdout().flush();
        let mut answer = String::new();
        if io::stdin().read_line(&mut answer).is_err() || answer.trim() != "yes" {
            println!("やめた");
            return ExitCode::from(1);
        }
    }
    let path = root.join(LOCK_FILE);
    let text = serde_json::to_string_pretty(&current(root)).unwrap_or_default() + "\n";
    let _ = path.parent().map(fs::create_dir_all);
    match fs::write(&path, text) {
        Ok(()) => {
            println!("固定した: {}", path.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("書けない: {e}");
            ExitCode::from(1)
        }
    }
}

/// 改行の違い(CRLF)は無視してハッシュを取る。
pub fn sha_lf(bytes: &[u8]) -> String {
    let lf: Vec<u8> = bytes.iter().copied().filter(|b| *b != b'\r').collect();
    Sha256::digest(&lf)
        .iter()
        .fold(String::new(), |acc, b| acc + &format!("{b:02x}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_ignores_crlf() {
        assert_eq!(sha_lf(b"a\r\nb\r\n"), sha_lf(b"a\nb\n"));
        assert_ne!(sha_lf(b"a\n"), sha_lf(b"b\n"));
    }

    #[test]
    fn lints_section_takes_only_lints() {
        let toml = "[workspace]\na = 1\n[workspace.lints.clippy]\n# c\nall = \"warn\"\n[profile.dev]\nx = 1\n";
        assert_eq!(
            lints_section(toml),
            "[workspace.lints.clippy]\nall = \"warn\"\n"
        );
    }
}
