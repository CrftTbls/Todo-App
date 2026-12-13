# Todo App

Windows と Android で動く、常駐しても軽い Todo アプリ。Rust + Slint。

- 仕様の正本(仮名の「静かな秘書」で書かれている): GitHub の `CrftTbls/Agent-Memory`、`projects/shizukana-hisho/docs/静かな秘書_新案/`(00〜05)。未決の事項は同じ場所の `99_問題一覧.md`
- 機能の一覧と受入基準: `features.json`。基準を満たすテストが通ったら `passes` を `true` にする

## 構成

| 場所 | 役割 |
|---|---|
| `crates/core` | 規則、データ、日付の計算。UI と DB に依存しない |
| `crates/ui` | Slint の画面。`slint` に依存してよいのはここだけ |
| `crates/app-desktop` | Windows 版の入口 |
| `xtask` | ゲートとガード |

## ゲート

`cargo xtask gate fast` が、規則・整形・clippy・テストをまとめて確かめる。同じ検査が、作業の終わりとコミット前に自動で走る。プッシュ前は `gate full`。

- 落ちたら、規則やテストではなくコードを直す
- 規則のファイル(`clippy.toml`、`xtask/` など)は人だけが変える。規則のほうがおかしいと思ったら、理由を伝えて任せる
- lint の指摘が当てはまらない箇所は、`#[expect(lint, reason = "...")]` で理由を残す
- 「確認事項」は止めるものではない。意図どおりなら、理由を1行で報告する

## 仕様を決めない

仕様に書かれていないことは推測で決めず、人に聞く。
