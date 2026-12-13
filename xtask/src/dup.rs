//! 重複コードの検知。字句の並びが WINDOW 個以上そろう箇所を探す。
//! 文字列と数値は同じものとみなすので、文言だけ変えた写しも見つかる。

use std::collections::HashMap;

/// 重複とみなす最小の字句の数。
const WINDOW: usize = 80;

#[derive(Debug, PartialEq, Eq)]
pub struct Dup {
    pub a: (String, usize),
    pub b: (String, usize),
    pub lines: usize,
}

struct Token {
    text: String,
    line: usize,
}

/// `files` は (パス, 中身)。テストの部分は呼び出し側で除いておく。
pub fn find(files: &[(String, String)]) -> Vec<Dup> {
    let tokens: Vec<Vec<Token>> = files.iter().map(|(_, t)| tokenize(t)).collect();
    let mut seen: HashMap<Vec<&str>, (usize, usize)> = HashMap::new();
    let mut out = Vec::new();
    for (f, toks) in tokens.iter().enumerate() {
        let mut i = 0;
        while i + WINDOW <= toks.len() {
            let key: Vec<&str> = toks[i..i + WINDOW]
                .iter()
                .map(|t| t.text.as_str())
                .collect();
            let hit = seen
                .get(&key)
                .copied()
                .filter(|&(g, j)| g != f || j + WINDOW <= i);
            let Some((g, j)) = hit else {
                seen.entry(key).or_insert((f, i));
                i += 1;
                continue;
            };
            let mut len = WINDOW;
            while i + len < toks.len()
                && j + len < tokens[g].len()
                && (g != f || j + len < i)
                && toks[i + len].text == tokens[g][j + len].text
            {
                len += 1;
            }
            out.push(Dup {
                a: (files[g].0.clone(), tokens[g][j].line),
                b: (files[f].0.clone(), toks[i].line),
                lines: toks[i + len - 1].line - toks[i].line + 1,
            });
            i += len;
        }
    }
    out
}

fn tokenize(src: &str) -> Vec<Token> {
    let chars: Vec<char> = src.chars().collect();
    let mut out: Vec<Token> = Vec::new();
    let (mut i, mut line) = (0, 1);
    while i < chars.len() {
        let c = chars[i];
        let start = i;
        let start_line = line;
        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        let text = if c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\n' {
                    line += 1;
                }
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
            "\"\"".to_string()
        } else if c.is_alphanumeric() || c == '_' {
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            if c.is_ascii_digit() {
                "0".into()
            } else {
                chars[start..i].iter().collect()
            }
        } else {
            i += 1;
            c.to_string()
        };
        out.push(Token {
            text,
            line: start_line,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(name: &str, label: &str) -> String {
        use std::fmt::Write as _;
        let mut s = format!("fn {name}(x: &T) {{\n");
        for i in 0..12 {
            let _ = writeln!(s, "    x.field_{i}.set(\"{label}\", {i});");
        }
        s + "}\n"
    }

    #[test]
    fn finds_copy_with_changed_literals() {
        let files = vec![
            ("a.rs".to_string(), body("one", "甲")),
            (
                "b.rs".to_string(),
                format!("// 前置き\n{}", body("two", "乙")),
            ),
        ];
        let d = find(&files);
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0].a.0, "a.rs");
        assert_eq!(d[0].b.0, "b.rs");
        assert!(d[0].lines >= 12);
    }

    #[test]
    fn ignores_short_or_different_code() {
        let files = vec![
            ("a.rs".to_string(), "fn a() { f(1); g(2); }".to_string()),
            ("b.rs".to_string(), "fn b() { f(1); g(2); }".to_string()),
        ];
        assert!(find(&files).is_empty());
    }

    #[test]
    fn repetitive_run_does_not_match_itself_when_overlapping() {
        let files = vec![("a.rs".to_string(), "f(1);\n".repeat(25))];
        assert!(find(&files).is_empty());
    }
}
