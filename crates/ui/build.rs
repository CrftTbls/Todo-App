//! .slint を Rust に変換する。.slint の文法エラーは cargo check の時点で出る。

fn main() -> Result<(), slint_build::CompileError> {
    // テスト用バックエンドの ElementHandle(accessible-label で要素を探す)は
    // 生成コードのデバッグ情報が要る。リリースでは付けない
    let debug = std::env::var("PROFILE").map_or(true, |p| p != "release");
    let config = slint_build::CompilerConfiguration::new().with_debug_info(debug);
    slint_build::compile_with_config("ui/app.slint", config)
}
