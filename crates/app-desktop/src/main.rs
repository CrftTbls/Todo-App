//! Windows 版の入口。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use shizukana_ui::ComponentHandle as _;

fn main() -> Result<(), shizukana_ui::PlatformError> {
    let window = shizukana_ui::build()?;
    window.run()
}
