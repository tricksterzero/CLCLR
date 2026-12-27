//! ダイアログとコントロールの ID（`res/resource.h` から build.rs が作る定数）。設定画面とビューアの入力ダイアログが使う。

include!(concat!(env!("OUT_DIR"), "/resource_ids.rs"));
