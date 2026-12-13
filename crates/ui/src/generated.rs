//! Slint のコンパイラが生成したコードを取り込む。lint を外すのはこのファイルだけ。
#![allow(
    clippy::all,
    clippy::pedantic,
    clippy::restriction,
    clippy::nursery,
    unreachable_pub,
    unused_must_use,
    unsafe_code,
    reason = "Slint の生成コード。手で書くコードには当てない"
)]

slint::include_modules!();
