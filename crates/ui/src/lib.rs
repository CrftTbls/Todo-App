//! Slint の UI 層。画面の状態はコアから受け取り、規則はここに書かない。

mod generated;
pub use generated::*;

// 実行ファイル側が slint に直接依存しなくて済むよう、要る型だけ出す(deny.toml の wrappers)
pub use slint::{ComponentHandle, PlatformError};

/// 画面を組み立て、コールバックをつなぐ。
///
/// # Errors
/// 描画の仕組みを初期化できないときに返す。
pub fn build() -> Result<AppWindow, PlatformError> {
    let window = AppWindow::new()?;
    let weak = window.as_weak();
    window.on_add_task(move || {
        if let Some(w) = weak.upgrade() {
            w.set_task_count(w.get_task_count().saturating_add(1));
        }
    });
    Ok(window)
}
