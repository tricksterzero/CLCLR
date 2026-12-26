//! ビューア・設定画面・ダイアログで共用する、Win32 の小さな変換（文字列・メッセージの引数）。

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextLengthW, GetWindowTextW};

/// 文字列やパスを、NUL で終わる UTF-16 にする（Win32 の API に渡すため）。
pub(super) fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// ウィンドウの文字を読む。
pub(super) fn window_text(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) } as usize;
    let mut buf = vec![0u16; len + 1];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// WM_COMMAND の wParam の、コントロール・メニューの ID（下位 16 ビット）と通知コード（上位 16 ビット）。
pub(super) fn command_id_and_code(wparam: WPARAM) -> (i32, u32) {
    ((wparam.0 & 0xFFFF) as i32, ((wparam.0 >> 16) & 0xFFFF) as u32)
}

/// lParam の座標（符号付き）。マウスのメッセージではクライアント座標（捕まえている間はウィンドウの外で負になり
/// うる）、WM_CONTEXTMENU では画面座標（キーボードで開いたときは -1, -1）。
pub(super) fn mouse_point(lparam: LPARAM) -> (i32, i32) {
    ((lparam.0 & 0xFFFF) as u16 as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32)
}

/// 座標を lParam に詰める（`mouse_point` の逆。x が下位、y が上位の 16 ビット）。
pub(super) fn point_lparam(x: i32, y: i32) -> LPARAM {
    LPARAM(((y as u16 as u32) << 16 | x as u16 as u32) as isize)
}
