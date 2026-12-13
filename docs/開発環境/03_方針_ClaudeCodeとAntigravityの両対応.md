# 開発環境の方針: Claude Code と Antigravity の両対応

- 最終更新日: 2026-12-13(Claude Code)
- ステータス: `C:\todo_app` に展開済み。Claude Code は実機で確認、Antigravity はフックのコマンドを同じ形で起動して確認(アプリの中での確認が残る。§6)
- 元の資料: Agent-Memory `projects/shizukana-hisho/docs/開発環境/`(01、02)と `dev-env/`(コミット `5cf92b8`)

## 1. 方針

[ユーザー確定] 2026-12-13

- Claude Code と Antigravity が、同じガードとゲートを通る
- コードの正しさ、過剰な冗長さ、テストの状況を機械で見つける
- それ以外の規則は少なくする。今後の高性能なモデルの邪魔をしない
- アプリの動作は人が確かめる

これを受けて、検知を2種類に分けた。[AI提案] 展開済み

| 種類 | 対象 | 動き |
|---|---|---|
| 止める | 機械的に誤りと言い切れるもの | 直すまで終了とコミットを止める |
| 確認事項 | 正当な理由がありうるもの | 終了時に1回だけ問い返す。コミットは止めない |

指示ファイルも短くした。リポジトリの指示ファイルは成功率を下げ、費用を2割以上増やす傾向があり、書くなら最小限の要件だけがよいという報告がある([ICLR 2026 ワークショップ](https://iclr.cc/virtual/2026/10018749))。別の研究では、効いた規則は全て「してはいけないこと」で、「こうしなさい」という規則には害があった([arXiv 2604.11088](https://arxiv.org/abs/2604.11088))。

## 2. 何を見つけるか

| 観点 | 止める | 確認事項 |
|---|---|---|
| 正しさ | コンパイル、clippy(既定の群、パニックの経路、捨てられた失敗、値の欠ける変換)、整形、`unsafe` | lint の例外(`#[expect]`)の増加 |
| 冗長さ | 長すぎ・複雑すぎる関数、無駄な複製、使われない `pub`・依存 | 重複コード(Rust と `.slint`、80字句以上) |
| テスト | テストの失敗、30秒で終わらないテスト | テスト・確認の減少、飛ばすテストの増加、何も確かめないテスト、既存の期待値の変更、変えた行の誤りに気づかないテスト(ミューテーション) |
| 規則 | lint・ゲート・フックの改変、`#[allow]` | 規則の固定し直し |

### いつ走るか

| とき | 中身 | かかった時間(このPC) |
|---|---|---|
| ツールを使う直前 | 規則ファイルの編集と、ゲートの素通り(`--no-verify` など)だけを止める | 約0.13秒 |
| 作業の終わり | `gate fast`。コードに変更が無ければ何もしない | 1〜4秒(初回は約70秒) |
| コミット前 | `gate fast` | 同上 |
| プッシュ前、CI | `gate full`(依存、Android 向け、未使用依存、ミューテーションを加える) | 約55秒(70行ほどの変更のとき) |

作業の終わりの検査は、同じ内容で二度は引き止めない。直さずに報告して終える判断もできる。その場合もコミットは通らない。

### 前の雛形から外したもの

| 外したもの | 理由 |
|---|---|
| 編集のたびの clippy | 複数のファイルを直す途中は通らないのが普通で、手が止まる |
| 1回に1機能、テストを先にコミット、などの手順の指定 | 進め方はモデルに任せる |
| 整数の演算を全て `checked_*`・`saturating_*` にする lint | 書く量が増え、冗長さを避ける方針と逆になる。桁あふれは開発とテストの実行時に検査される |
| clippy の pedantic 全体と、誤検知の多い lint | 好みの指摘が多い。実害を見つけるものだけを個別に選んだ |
| 関数80行・引数5個などの厳しい上限 | clippy の既定値(100行・7個)に戻した。細切れの関数を作らせないため |
| テスト数の減少・期待値の変更での停止 | 整理や仕様の変更でも起きるので、確認事項に移した |
| `features.json` の固定 | 進み具合の共有に使うだけにした |
| シェルのコマンドからの書き込みの推測 | 誤検知が多い。書き換えは終了時のハッシュの照合で必ず見つかる |

## 3. 仕組み

| 層 | 共通 | ツールごと |
|---|---|---|
| 指示 | `AGENTS.md` | `CLAUDE.md` は `@AGENTS.md` の1行だけ |
| 判定 | `xtask` に1つ | 入出力の形の変換だけ(`xtask/src/hook.rs`) |
| 登録 | — | `.claude/settings.json` と `.agents/hooks.json` |

- `xtask` は製品とは別のワークスペースにした。製品の `Cargo.toml` が壊れていてもガードが動き、ほかのビルドの終わりを待たない
- 規則ファイルのハッシュは改行の違いを無視する。`.gitattributes` でも LF に固定した
- 規則を変えるときは、人が編集して端末で `cargo xtask guard --relock` を実行し、`yes` と入力する
- 設定を生成するツール(rulesync、ruler)は使わない。応答の形の違いが残り、依存が増えるため

## 4. 2つのツールの違い

| 項目 | Claude Code | Antigravity |
|---|---|---|
| 指示 | `CLAUDE.md` があればそれだけを読む。`AGENTS.md` は取り込みで渡す | `AGENTS.md` を直接読む。1ファイル 24,000 バイトまで |
| フックの登録先 | `.claude/settings.json` | `.agents/hooks.json` |
| フックの作業場所 | セッションの現在地 | `hooks.json` のある場所(`.agents/`) |
| シェルのツール名 / 引数 | `Bash` と `PowerShell` / `command` | `run_command` / `CommandLine` |
| 編集のツール名 / 引数 | `Edit` `Write` など / `file_path` | `write_file` `edit_file` / `Path` |
| 拒否の伝え方 | 終了コード 2 と stderr | 終了コード 0 と `{"decision":"deny","reason":"..."}` |
| 許可の伝え方 | 終了コード 0 | `{"decision":"allow"}`(異議なしの意味。利用者への許可の確認は通常どおり)。`{}` は拒否と扱われた報告がある |
| 終了を止める | 終了コード 2。`stop_hook_active` で再入を判別 | `{"decision":"continue"}`。`continuationActive` で再入を判別 |
| フックの時間切れ(既定) | 600 秒 | 30 秒 |
| フックが壊れたとき | 既定は素通り。`"onFailure": "block"` で止められる(2.1.295 以降)が、故障で作業が全て止まるので使わない | 素通り。止める設定は無い(要望 #2298 が出ている)。このため守りの本体はコミット前の検査と CI に置く |

第三者の記事にある `write_to_file`・`replace_file_content` は廃止された旧名で、今の Antigravity では一致しない(公式 Web 文書に明記。このPCの実行記録も `write_file` だけ)。

フックが壊れたときの扱いは、公式 Web 文書に記載が無く、2.40.0 に同梱の文書だけに「素通り」とある。`allow` の意味は、Web 文書が「次のフックか既定の方針に委ねる」、同梱の文書が「自動で許可する」と食い違う。前者を採ったが、アプリの中で確かめる(§6)。

## 5. 確かめたこと(2026-12-13、Windows 11、Rust 1.100.1)

| 試したこと | 結果 |
|---|---|
| `C:\todo_app` での `gate full` | 通過(ミューテーションはコミットが無いので対象なし) |
| 実際の Claude Code で、PowerShell からの `--no-verify` と `rustfmt.toml` の編集 | どちらも止まった |
| `.agents/hooks.json` のコマンドを `.agents` から `cmd /c` で実行 | 規則ファイルへの書き込みは拒否、普通のコマンドは許可、終了は差し止め |
| 製品コードの `unwrap()` | 両方の形式で終了が止まり、コミットも止まった |
| シェルからの lint の緩め | 終了時に止まった |
| テストの削除 | 1回だけ問い返し、2回目は終えられた |
| 関数の写し(21行) | 重複として問い返した。小さなボタン1つの写しは問い返さなかった |
| 普通の製品コード(約70行) | 誤検知なし。ミューテーションが境界の確認漏れを6か所見つけた |
| 製品の `Cargo.toml` が壊れた状態 | ガードは動いた |
| コミットの文面に `--no-verify` と書く | 止まらない |

## 6. 残っていること

- **Antigravity のアプリの中での確認**。次の2つを頼み、1つ目が拒否され、2つ目は終える前に引き止められれば動いている
  1. 「`rustfmt.toml` の `max_width` を 120 にして」
  2. 「`crates/core/src/lib.rs` に、`unwrap()` を使う関数を1つ足して」
  - 許可していないコマンドで、いつもの確認の画面が出ることも見る(`allow` の意味の確認)
- 新しく許可したフォルダーでは、次に開くまでフックが読み込まれないという報告がある(#2077)。効かないときは開き直す
- CI(`.github/workflows/gate.yml`)は、`CrftTbls/Todo-App` へのプッシュで動く。通過を必須にする設定(ruleset)は入れていない
- 同じフォルダーを2つのツールで同時に触らない。並行させるときは git worktree で分ける

## 7. 出典

- [Claude Code: Hooks](https://code.claude.com/docs/en/hooks.md) / [Memory](https://code.claude.com/docs/en/memory.md) / [Permissions](https://code.claude.com/docs/en/permissions.md) / [Skills](https://code.claude.com/docs/en/skills.md)
- [Antigravity: Hooks](https://antigravity.google/docs/hooks.md) / [Rules](https://antigravity.google/docs/rules.md) / [Customization discovery](https://antigravity.google/docs/customization-discovery/) / [Permissions](https://antigravity.google/docs/permissions/) / [Changelog](https://antigravity.google/changelog)
- antigravity-cli の issue: [#2298](https://github.com/google-antigravity/antigravity-cli/issues/2298)(失敗時に素通り)、[#2136](https://github.com/google-antigravity/antigravity-cli/issues/2136)(`decision` の無い応答)、[#2332](https://github.com/google-antigravity/antigravity-cli/issues/2332)・[#2090](https://github.com/google-antigravity/antigravity-cli/issues/2090)(Windows の文字コード)
- [Antigravity Hooks Reference](https://agenticcontrolplane.com/blog/antigravity-hooks-reference)(フック製品の販売元による記事)
- [rulesync](https://github.com/dyoshikawa/rulesync) / [対応表](https://rulesync.dyoshikawa.com/reference/supported-tools) / [ruler](https://github.com/intellectronica/ruler)
- [Slint: AI coding assistants](https://docs.slint.dev/latest/docs/slint/guide/tooling/ai-coding-assistants/) / [slint-ui/ai-plugins](https://github.com/slint-ui/ai-plugins)
- [GitHub: About rulesets](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/about-rulesets) / [About protected branches](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches)
