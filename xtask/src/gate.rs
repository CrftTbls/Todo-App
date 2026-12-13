//! ゲート。エージェント・git・CI のどこから呼んでも同じ手順を通る。

use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::Instant;

use crate::signals::{self, Base};
use crate::{git, lock};

pub struct Step {
    name: &'static str,
    state: State,
    seconds: f64,
    pub output: String,
}

#[derive(PartialEq, Eq)]
enum State {
    Pass,
    Fail,
    Skip,
}

impl Step {
    pub fn failed(&self) -> bool {
        self.state == State::Fail
    }
    pub fn report(&self) -> String {
        format!("── {} ──\n{}", self.name, self.output)
    }
}

pub fn cli(root: &Path, full: bool) -> ExitCode {
    let mut steps = fast(root);
    let mut notes = signals::collect(root, if full { Base::Branch } else { Base::Head });
    // 手前で落ちているなら、時間のかかる検査は回さない
    if full && !steps.iter().any(Step::failed) {
        steps.extend(heavy(root));
        let (step, missed) = mutants(root);
        steps.push(step);
        notes.extend(missed);
    }
    println!("{}", summary(&steps, &notes));
    for s in steps.iter().filter(|s| s.failed()) {
        eprintln!("{}", s.report());
    }
    if steps.iter().any(Step::failed) {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

pub fn fast(root: &Path) -> Vec<Step> {
    let start = Instant::now();
    let broken = lock::check(root);
    let rules = Step {
        name: "規則",
        state: if broken.is_empty() {
            State::Pass
        } else {
            State::Fail
        },
        seconds: start.elapsed().as_secs_f64(),
        output: broken.join("\n"),
    };
    let mut steps = vec![
        rules,
        cargo(root, "fmt", &["fmt", "--all", "--", "--check"]),
        cargo(
            root,
            "clippy",
            &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--quiet",
                "--",
                "-D",
                "warnings",
            ],
        ),
    ];
    // clippy が通らないときは、同じコンパイルエラーを二重に見せないようテストを後に回す
    if steps.iter().any(Step::failed) {
        return steps;
    }
    if has(root, "nextest") {
        steps.push(cargo(
            root,
            "test",
            &["nextest", "run", "--workspace", "--no-tests", "pass"],
        ));
        steps.push(cargo(
            root,
            "doctest",
            &["test", "--workspace", "--doc", "--quiet"],
        ));
    } else {
        steps.push(cargo(root, "test", &["test", "--workspace", "--quiet"]));
    }
    steps
}

fn heavy(root: &Path) -> Vec<Step> {
    vec![
        tool(root, "deny", &["deny", "--log-level", "error", "check"]),
        tool(root, "machete", &["machete"]),
        // NDK が要らないコアだけを Android 向けに検査する
        cargo(
            root,
            "clippy(Android)",
            &[
                "clippy",
                "-p",
                "shizukana-core",
                "--target",
                "aarch64-linux-android",
                "--quiet",
                "--",
                "-D",
                "warnings",
            ],
        ),
        cargo(
            root,
            "xtask",
            &[
                "test",
                "--quiet",
                "--locked",
                "--manifest-path",
                "xtask/Cargo.toml",
                "--target-dir",
                "target/xtask-test",
            ],
        ),
    ]
}

/// 変えた行に小さな誤りを入れ、テストが気づくかを確かめる。見逃しは確認事項として出す。
fn mutants(root: &Path) -> (Step, Vec<String>) {
    let skip = |why: &str| (done("mutants", State::Skip, 0.0, why.into()), Vec::new());
    if !has(root, "mutants") {
        return (missing("mutants"), Vec::new());
    }
    let Some(rev) = signals::base_rev(root, Base::Branch) else {
        return skip("コミットが無い");
    };
    let diff = git(root, &["diff", "--no-color", &rev, "--", "crates/*.rs"]).unwrap_or_default();
    if diff.is_empty() {
        return skip("変えた行が無い");
    }
    let dir = root.join("target/guard");
    let file = dir.join("mutants.diff");
    if fs::create_dir_all(&dir)
        .and_then(|()| fs::write(&file, diff))
        .is_err()
    {
        return skip("差分を書けない");
    }
    let out = dir.to_string_lossy().into_owned();
    let mut step = cargo(
        root,
        "mutants",
        &[
            "mutants",
            "--in-diff",
            &file.to_string_lossy(),
            "--output",
            &out,
            "--no-shuffle",
            "--colors",
            "never",
        ],
    );
    // 2 は見逃しあり、3 は時間切れあり。どちらもテストの弱さの手がかりで、失敗ではない
    let code = step
        .output
        .rsplit("exit=")
        .next()
        .and_then(|c| c.trim().parse::<i32>().ok());
    let mut missed = Vec::new();
    if matches!(code, Some(2 | 3)) {
        step.state = State::Pass;
        let text = fs::read_to_string(dir.join("mutants.out/missed.txt")).unwrap_or_default();
        missed = text
            .lines()
            .map(|l| format!("テストが気づかない変更: {l}"))
            .collect();
    }
    (step, missed)
}

fn done(name: &'static str, state: State, seconds: f64, output: String) -> Step {
    Step {
        name,
        state,
        seconds,
        output,
    }
}

fn missing(name: &'static str) -> Step {
    // CI では入っていないことを失敗にする
    let state = if std::env::var_os("CI").is_some() {
        State::Fail
    } else {
        State::Skip
    };
    done(name, state, 0.0, format!("cargo-{name} が入っていない"))
}

fn tool(root: &Path, name: &'static str, args: &[&str]) -> Step {
    if has(root, name) {
        cargo(root, name, args)
    } else {
        missing(name)
    }
}

fn has(root: &Path, sub: &str) -> bool {
    command(root, &[sub, "--version"])
        .output()
        .is_ok_and(|o| o.status.success())
}

fn command(root: &Path, args: &[&str]) -> Command {
    let mut c = Command::new("cargo");
    c.args(args).current_dir(root);
    // `cargo run` が渡す xtask 自身の情報を、製品のビルドに引き継がない
    for (key, _) in std::env::vars_os() {
        let k = key.to_string_lossy();
        if k.starts_with("CARGO_PKG_") || k.starts_with("CARGO_MANIFEST_") {
            c.env_remove(&key);
        }
    }
    c
}

fn cargo(root: &Path, name: &'static str, args: &[&str]) -> Step {
    let start = Instant::now();
    let result = command(root, args).output();
    let seconds = start.elapsed().as_secs_f64();
    match result {
        Ok(out) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            let state = if out.status.success() {
                State::Pass
            } else {
                State::Fail
            };
            let code = out.status.code().unwrap_or(-1);
            done(
                name,
                state,
                seconds,
                format!("{}\nexit={code}", shorten(&text)),
            )
        }
        Err(e) => done(
            name,
            State::Fail,
            seconds,
            format!("cargo を起動できない: {e}"),
        ),
    }
}

/// エージェントの文脈を埋めないよう、長い出力は最初と最後だけにする。
fn shorten(text: &str) -> String {
    const HEAD: usize = 90;
    const TAIL: usize = 40;
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= HEAD + TAIL {
        return lines.join("\n");
    }
    let cut = lines.len() - HEAD - TAIL;
    format!(
        "{}\n…({cut} 行を省いた)…\n{}",
        lines[..HEAD].join("\n"),
        lines[lines.len() - TAIL..].join("\n")
    )
}

fn summary(steps: &[Step], notes: &[String]) -> String {
    use std::fmt::Write as _;
    let mut s = String::from("\n| 手順 | 結果 | 秒 |\n|---|---|---|\n");
    for step in steps {
        let mark = match step.state {
            State::Pass => "通過".to_string(),
            State::Fail => "失敗".to_string(),
            State::Skip => format!("飛ばした({})", step.output),
        };
        let _ = writeln!(s, "| {} | {mark} | {:.1} |", step.name, step.seconds);
    }
    if !notes.is_empty() {
        s.push_str("\n確認事項(止めない):\n");
        for n in notes {
            let _ = writeln!(s, "- {n}");
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_output_keeps_both_ends() {
        let text: String = (0..500).map(|i| format!("l{i}\n")).collect();
        let s = shorten(&text);
        assert!(s.starts_with("l0\n") && s.ends_with("l499"));
        assert!(s.lines().count() < 140);
        assert_eq!(shorten("a\nb"), "a\nb");
    }
}
