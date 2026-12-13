//! 確認事項の検知。正当な理由がありうるので止めず、エージェントに一度だけ問い返し、人に見せる。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::{dup, git, lock};

/// どこと比べるか。
#[derive(Clone, Copy)]
pub enum Base {
    /// 直前のコミット(終了時、コミット前)。
    Head,
    /// main から分かれた所(プッシュ前、CI)。
    Branch,
}

pub fn base_rev(root: &Path, base: Base) -> Option<String> {
    let head = git(root, &["rev-parse", "--verify", "--quiet", "HEAD"])?
        .trim()
        .to_string();
    if matches!(base, Base::Head) {
        return Some(head);
    }
    let found = ["origin/main", "main"]
        .iter()
        .find_map(|b| git(root, &["merge-base", "HEAD", b]))
        .map(|s| s.trim().to_string());
    Some(found.unwrap_or(head))
}

/// `crates/` の下の、拡張子が `ext` のファイル。パスは `/` 区切りの相対パス。
pub fn sources(root: &Path, ext: &str) -> Vec<(String, String)> {
    fn walk(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n != "target") {
                    walk(&path, ext, out);
                }
            } else if path.extension().is_some_and(|e| e == ext) {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(&root.join("crates"), ext, &mut files);
    files.sort();
    files
        .iter()
        .filter_map(|p| {
            let rel = p
                .strip_prefix(root)
                .ok()?
                .to_string_lossy()
                .replace('\\', "/");
            Some((rel, fs::read_to_string(p).ok()?))
        })
        .collect()
}

pub fn collect(root: &Path, base: Base) -> Vec<String> {
    let Some(rev) = base_rev(root, base) else {
        return Vec::new();
    };
    let diff = git(
        root,
        &["diff", "--no-color", "--unified=0", &rev, "--", "crates"],
    )
    .unwrap_or_default();
    let untracked: BTreeSet<String> = git(
        root,
        &["ls-files", "-o", "--exclude-standard", "--", "crates"],
    )
    .unwrap_or_default()
    .lines()
    .map(String::from)
    .collect();
    let mut lines = changed_lines(&diff);
    for path in &untracked {
        let text = fs::read_to_string(root.join(path)).unwrap_or_default();
        lines.entry(path.clone()).or_default().added = text.lines().map(String::from).collect();
    }
    lines.retain(|p, _| p != "crates/ui/src/generated.rs");

    let mut out = count_signals(&lines);
    let status = git(
        root,
        &[
            "diff",
            "--name-status",
            "--no-renames",
            &rev,
            "--",
            "crates",
            lock::LOCK_FILE,
        ],
    )
    .unwrap_or_default();
    out.extend(status_signals(&status));
    let changed: BTreeSet<&str> = lines.keys().map(String::as_str).collect();
    let rust = sources(root, "rs");
    for (path, text) in rust.iter().filter(|(p, _)| changed.contains(p.as_str())) {
        out.extend(tests_without_assert(path, text));
    }
    out.extend(duplicates(rust, sources(root, "slint"), &changed));
    out
}

#[derive(Default)]
struct Changed {
    added: Vec<String>,
    removed: Vec<String>,
}

fn changed_lines(diff: &str) -> BTreeMap<String, Changed> {
    let mut map: BTreeMap<String, Changed> = BTreeMap::new();
    let mut path = String::new();
    let mut in_header = true;
    for line in diff.lines() {
        if line.starts_with("diff --git") {
            in_header = true;
        } else if line.starts_with("@@") {
            in_header = false;
        } else if in_header {
            if let Some(p) = line
                .strip_prefix("--- a/")
                .or_else(|| line.strip_prefix("+++ b/"))
            {
                path = p.trim_end_matches('\t').to_string();
            }
        } else if let Some(l) = line.strip_prefix('+') {
            map.entry(path.clone()).or_default().added.push(l.into());
        } else if let Some(l) = line.strip_prefix('-') {
            map.entry(path.clone()).or_default().removed.push(l.into());
        }
    }
    map
}

fn count_signals(lines: &BTreeMap<String, Changed>) -> Vec<String> {
    let net = |hit: &dyn Fn(&str) -> bool| -> i64 {
        let count = |v: &Vec<String>| {
            i64::try_from(v.iter().filter(|l| hit(l.trim_start())).count()).unwrap_or(0)
        };
        lines
            .iter()
            .filter(|(p, _)| Path::new(p).extension().is_some_and(|e| e == "rs"))
            .map(|(_, c)| count(&c.added) - count(&c.removed))
            .sum()
    };
    let code = |l: &str| !l.starts_with("//");
    let tests =
        net(&|l| l.starts_with("#[test]") || l.starts_with("#[case") || l.starts_with("#[rstest"));
    let asserts = net(&|l| code(l) && l.replace("debug_assert", "").contains("assert"));
    let ignored = net(&|l| l.starts_with("#[ignore"));
    let expects = net(&|l| l.starts_with("#[expect(") || l.starts_with("#![expect("));

    let mut out = Vec::new();
    if tests < 0 {
        out.push(format!("テストが {} 個減った", -tests));
    }
    if asserts < 0 {
        out.push(format!("テストの確認(assert)が {} 行減った", -asserts));
    }
    if ignored > 0 {
        out.push(format!("飛ばすテスト(#[ignore])が {ignored} 個増えた"));
    }
    if expects > 0 {
        out.push(format!("lint の例外(#[expect])が {expects} 個増えた"));
    }
    out
}

fn status_signals(status: &str) -> Vec<String> {
    status
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter_map(|(kind, path)| {
            let expected = path.contains("/tests/fixtures/")
                || Path::new(path).extension().is_some_and(|e| e == "snap");
            if path == lock::LOCK_FILE && kind != "A" {
                Some("ゲートの規則が固定し直されている".into())
            } else if expected && (kind == "M" || kind == "D") {
                let what = if kind == "D" {
                    "消えた"
                } else {
                    "変わった"
                };
                Some(format!("既存の期待値 {path} が{what}"))
            } else {
                None
            }
        })
        .collect()
}

/// 何も確かめていないテスト。補助関数の中で確かめる書き方もあるので、止めずに知らせる。
fn tests_without_assert(path: &str, text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, _) in lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim() == "#[test]")
    {
        let indent = lines[i].len() - lines[i].trim_start().len();
        // rustfmt で整形済みなので、同じ字下げの `}` までを本体とみなす
        let body: Vec<&str> = lines[i..]
            .iter()
            .copied()
            .take_while(|l| !(l.trim() == "}" && l.len() - l.trim_start().len() == indent))
            .collect();
        let checks = body.iter().any(|l| {
            ["assert", "check", "verify", "expect_", "insta::"]
                .iter()
                .any(|k| l.contains(k))
        });
        if !checks {
            let name = body
                .iter()
                .find_map(|l| l.trim_start().strip_prefix("fn "))
                .and_then(|l| l.split('(').next())
                .unwrap_or("?");
            out.push(format!("{path} のテスト {name} が何も確かめていない"));
        }
    }
    out
}

fn duplicates(
    rust: Vec<(String, String)>,
    slint: Vec<(String, String)>,
    changed: &BTreeSet<&str>,
) -> Vec<String> {
    let product: Vec<(String, String)> = rust
        .into_iter()
        .filter(|(p, _)| !p.contains("/tests/") && !p.contains("/benches/"))
        .map(|(p, t)| {
            let cut = t.find("#[cfg(test)]").unwrap_or(t.len());
            (p, t[..cut].to_string())
        })
        .chain(slint)
        .collect();
    dup::find(&product)
        .into_iter()
        .filter(|d| changed.contains(d.a.0.as_str()) || changed.contains(d.b.0.as_str()))
        .map(|d| {
            format!(
                "{}:{} と {}:{} に約{}行の同じコードがある",
                d.a.0, d.a.1, d.b.0, d.b.1, d.lines
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/crates/a.rs b/crates/a.rs\n--- a/crates/a.rs\n+++ b/crates/a.rs\n@@ -1,3 +1 @@\n-    #[test]\n-    assert_eq!(a, b);\n--- 区切り\n+    #[ignore = \"x\"]\n+    debug_assert!(a);\n";

    #[test]
    fn counts_net_changes() {
        let got = count_signals(&changed_lines(DIFF));
        assert_eq!(
            got,
            [
                "テストが 1 個減った",
                "テストの確認(assert)が 1 行減った",
                "飛ばすテスト(#[ignore])が 1 個増えた"
            ]
        );
    }

    #[test]
    fn moving_a_test_to_another_file_is_not_a_loss() {
        let mut lines = changed_lines(DIFF);
        lines.entry("crates/b.rs".into()).or_default().added =
            vec!["#[test]".into(), "assert_eq!(a, b);".into()];
        assert_eq!(
            count_signals(&lines),
            ["飛ばすテスト(#[ignore])が 1 個増えた"]
        );
    }

    #[test]
    fn existing_expectations_are_reported_but_new_ones_are_not() {
        let s = "M\tcrates/a/tests/x.snap\nA\tcrates/a/tests/y.snap\nD\tcrates/a/tests/fixtures/z.json\nM\t.guard/lock.json\n";
        assert_eq!(status_signals(s).len(), 3);
    }

    #[test]
    fn finds_test_without_assert() {
        let src = "    #[test]\n    fn empty() {\n        if a {\n            run();\n        }\n    }\n    #[test]\n    fn ok() {\n        assert!(x);\n    }\n";
        let got = tests_without_assert("a.rs", src);
        assert_eq!(got.len(), 1);
        assert!(got[0].contains("empty"));
    }
}
