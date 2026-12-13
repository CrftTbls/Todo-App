//! Todo App のゲートとガード。
//!
//! 判定はここに1つだけ置き、Claude Code・Antigravity・git のフック・CI の全てが呼ぶ。
//!
//! - `cargo xtask gate fast` : 終了時と pre-commit(規則の固定、fmt、clippy、テスト)
//! - `cargo xtask gate full` : pre-push と CI(fast + 依存、Android 向け、未使用依存、ミューテーション)
//! - `cargo xtask guard --relock` : 規則を固定し直す(人が端末で実行する)
//! - `cargo xtask hook <pre-tool-use|stop> --host <claude|antigravity>` : エージェントのフック
//!
//! 検知は2種類に分ける。
//! - 止める: 正しくないと機械的に言い切れるもの(テストの失敗、lint、規則の改変)
//! - 確認事項: 正当な理由がありうるもの(テストの減少、重複など)。一度だけ問い返し、止めない

mod dup;
mod gate;
mod hook;
mod lock;
mod signals;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = project_root();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["gate", "fast"] => gate::cli(&root, false),
        ["gate", "full"] => gate::cli(&root, true),
        ["guard", "--relock"] => lock::relock(&root),
        ["hook", event, "--host", host] => hook::run(&root, event, host),
        _ => {
            eprintln!(
                "使い方: cargo xtask gate <fast|full> | guard --relock | hook <pre-tool-use|stop> --host <claude|antigravity>"
            );
            ExitCode::from(1)
        }
    }
}

fn project_root() -> PathBuf {
    // cargo run は実行時にも設定する。フォルダーを移動しても正しい場所を指す
    let manifest = std::env::var("CARGO_MANIFEST_DIR")
        .map_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from);
    manifest
        .parent()
        .map_or_else(|| manifest.clone(), Path::to_path_buf)
}

/// git の標準出力。失敗したら None。
fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(["-c", "core.quotepath=false"])
        .args(args)
        .current_dir(root)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}
