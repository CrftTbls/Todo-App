# Todo App

エージェント向けの説明は [AGENTS.md](AGENTS.md)、開発環境の方針は [docs/開発環境](docs/開発環境/) にある。

## 新しい PC で始めるとき

```powershell
cargo install --locked cargo-nextest cargo-deny cargo-machete cargo-mutants
```

```powershell
git config core.hooksPath .githooks
```

```powershell
cargo xtask gate fast
```

## よく使うコマンド

| 目的 | コマンド |
|---|---|
| アプリを動かす | `cargo run -p todo-app` |
| 速いゲート | `cargo xtask gate fast` |
| 全部のゲート | `cargo xtask gate full` |
| 規則を変えたあとに固定し直す(人が端末で) | `cargo xtask guard --relock` |
