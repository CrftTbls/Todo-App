//! Windows 版の入口。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use todo_ui::ComponentHandle as _;

fn main() -> Result<(), todo_ui::PlatformError> {
    let window = todo_ui::build()?;
    window.run()
}
