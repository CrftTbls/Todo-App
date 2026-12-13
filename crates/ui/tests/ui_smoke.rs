//! 画面のふるまいをテスト用バックエンドで確かめる(描画はしない)。
//! テスト用バックエンドは1プロセスで1回しか初期化できないため、このファイルの #[test] は1つにする。

use i_slint_backend_testing::{AccessibleRole, ElementHandle};

#[test]
fn pressing_add_increments_count() {
    i_slint_backend_testing::init_no_event_loop();
    let window = shizukana_ui::build().expect("UI を組み立てられること");

    let buttons: Vec<_> = ElementHandle::find_by_accessible_label(&window, "追加する")
        .filter(|e| e.accessible_role() == Some(AccessibleRole::Button))
        .collect();
    assert_eq!(buttons.len(), 1, "「追加する」ボタンが1つだけあること");

    let button = buttons.first().expect("ボタンがあること");
    button.invoke_accessible_default_action();
    button.invoke_accessible_default_action();

    assert_eq!(window.get_task_count(), 2);
    assert_eq!(
        ElementHandle::find_by_accessible_label(&window, "タスクの件数").count(),
        1,
        "件数の表示があること"
    );
}
