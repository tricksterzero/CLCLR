//! ネイティブ Win32 の UI（ビューア・設定画面・ダイアログ）。依存関係の向きは `native/` → コアの一方向で、
//! コアのモジュールへ UI の都合を持ち込まない。
//!
//! - `viewer`: ビューアのウィンドウ（ツリー・仮想一覧・プレビュー・検索欄・メニューバー・確認ダイアログ）
//! - `drag_image`: ビューアの行のドラッグ中にカーソルに付いて動く、行の絵の小さいウィンドウ
//! - `app`: ビューアとコア・トレイ・ホットキーの結線（`ViewerHandler` の実装、設定の反映）
//! - `actions`: ビューアの操作（送る・テキスト変換・画像を開く・ピン留めと履歴の変更など）の専用スレッド
//! - `notice`: ビューアへの通知（型・通知先）と、操作スレッドを通らない通知の出どころ
//! - `settings`: 設定画面（モードレスのダイアログとタブ）
//! - `resource_ids`: ダイアログとコントロールの ID（`res/resource.h` から作る定数）
//! - `images`・`search`: 画像の読み込み・検索の専用スレッド
//! - `model`: 表示用のモデル（Win32 を使わない）
//! - `win32`: ビューア・設定画面・ダイアログで共用する Win32 の小さな変換（文字列・メッセージの引数）

pub mod actions;
pub mod app;
mod drag_image;
pub mod images;
pub mod model;
pub mod notice;
mod resource_ids;
pub mod search;
pub mod settings;
#[cfg(test)]
mod testdata;
pub mod viewer;
mod win32;
