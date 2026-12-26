//! ビューアのトップレベルウィンドウ。
//!
//! メインスレッドで作り、メインスレッドのメッセージループで動かす。トレイ・ホットキー・クリップボード監視の各スレッドは
//! `Waker` で `WM_APP_WAKE` を投げてこのウィンドウを起こすだけで、実際の処理は `ViewerHandler`
//! （`native::app::App`）がメインスレッド上で行う。
//!
//! 子コントロールは、ツリー（`SysTreeView32`、表示対象の選択）・検索欄（EDIT）・一覧（`SysListView32`、
//! OwnerData + OwnerDrawFixed の仮想一覧）・プレビュー（テキストは EDIT、画像は自前の子ウィンドウで、どちらかを出す）。
//! 一覧はウィンドウが持つ行のコピー（`ViewState::rows`）だけを読んで描く（描画中にサービスの
//! ロックや blob の読み込みをしない）。
//!
//! 再入の規則: 一覧やツリーを変えるメッセージ（`LVM_SETITEMCOUNT`・`TVM_INSERTITEMW` など）は、
//! 送った側へ `WM_DRAWITEM`・`WM_NOTIFY` を返してくる。`ViewState` の借用はそれらを送る前に
//! 必ず手放す。

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender};

use windows::Win32::Foundation::{
    COLORREF, ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, S_OK, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, AlphaBlend, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BeginPaint,
    COLOR_BTNFACE, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT,
    ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontIndirectW,
    DEFAULT_GUI_FONT, DIB_RGB_COLORS, DRAW_TEXT_FORMAT, DT_CALCRECT, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, EndPaint, FW_BOLD, FillRect, GetDC, GetMonitorInfoW, GetStockObject,
    GetSysColor, GetSysColorBrush, GetTextMetricsW, HBITMAP, HBRUSH, HDC, HFONT, InvalidateRect,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MapWindowPoints, MonitorFromRect, MonitorFromWindow,
    PAINTSTRUCT, ReleaseDC, ScreenToClient, SelectObject, SetBkMode, SetTextColor, TEXTMETRICW, TRANSPARENT,
    UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_LIMITTEXT, EM_SETCUEBANNER, EM_SETSEL, HIMAGELIST, HTREEITEM, ICC_LISTVIEW_CLASSES,
    ICC_TREEVIEW_CLASSES, ILC_COLOR32, INITCOMMONCONTROLSEX, ImageList_Create, ImageList_Destroy,
    ImageList_ReplaceIcon, InitCommonControlsEx, LIST_VIEW_ITEM_STATE_FLAGS, LVCF_WIDTH, LVCOLUMNW, LVHITTESTINFO,
    LVIF_STATE, LVIR_BOUNDS, LVIS_FOCUSED, LVIS_SELECTED, LVITEMW, LVM_ENSUREVISIBLE, LVM_GETITEMRECT, LVM_GETNEXTITEM,
    LVM_HITTEST, LVM_INSERTCOLUMNW, LVM_REDRAWITEMS, LVM_SETCOLUMNWIDTH, LVM_SETIMAGELIST, LVM_SETITEMCOUNT,
    LVM_SETITEMSTATE, LVN_BEGINDRAG, LVN_ITEMCHANGED, LVN_KEYDOWN, LVN_ODSTATECHANGED, LVNI_SELECTED,
    LVS_NOCOLUMNHEADER, LVS_OWNERDATA, LVS_OWNERDRAWFIXED, LVS_REPORT, LVS_SHOWSELALWAYS, LVSICF_NOSCROLL, LVSIL_SMALL,
    LoadIconWithScaleDown, MEASUREITEMSTRUCT, NM_DBLCLK, NM_RETURN, NMHDR, NMITEMACTIVATE, NMLISTVIEW, NMLVKEYDOWN,
    NMLVODSTATECHANGE, NMTREEVIEWW, NMTVDISPINFOW, NMTVKEYDOWN, ODS_SELECTED, ODT_LISTVIEW, TASKDIALOG_BUTTON,
    TASKDIALOG_NOTIFICATIONS, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TD_INFORMATION_ICON, TD_WARNING_ICON,
    TDCBF_CANCEL_BUTTON, TDCBF_CLOSE_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION, TDF_POSITION_RELATIVE_TO_WINDOW,
    TDM_CLICK_BUTTON, TDN_CREATED, TDN_DESTROYED, TVC_BYKEYBOARD, TVC_BYMOUSE, TVE_EXPAND, TVGN_CARET, TVGN_CHILD,
    TVGN_DROPHILITE, TVGN_NEXT, TVGN_PARENT, TVGN_ROOT, TVHITTESTINFO, TVHT_ONITEM, TVI_LAST, TVI_ROOT, TVIF_HANDLE,
    TVIF_IMAGE, TVIF_PARAM, TVIF_SELECTEDIMAGE, TVIF_TEXT, TVINSERTSTRUCTW, TVINSERTSTRUCTW_0, TVITEMW, TVM_DELETEITEM,
    TVM_EDITLABELW, TVM_ENDEDITLABELNOW, TVM_ENSUREVISIBLE, TVM_EXPAND, TVM_GETITEMRECT, TVM_GETITEMW, TVM_GETNEXTITEM,
    TVM_HITTEST, TVM_INSERTITEMW, TVM_SELECTITEM, TVM_SETIMAGELIST, TVM_SETITEMW, TVN_BEGINDRAGW, TVN_BEGINLABELEDITW,
    TVN_ENDLABELEDITW, TVN_KEYDOWN, TVN_SELCHANGEDW, TVS_EDITLABELS, TVS_HASBUTTONS, TVS_HASLINES, TVS_LINESATROOT,
    TVS_SHOWSELALWAYS, TVSIL_NORMAL, TaskDialogIndirect, WC_LISTVIEWW, WC_TREEVIEWW,
};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetFocus, ReleaseCapture, SetCapture, SetFocus, VK_DELETE, VK_DOWN, VK_F2, VK_UP,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    ACCEL, AllowSetForegroundWindow, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CheckMenuItem, CreateAcceleratorTableW,
    CreateWindowExW, DI_NORMAL, DLGC_WANTALLKEYS, DLGC_WANTTAB, DefWindowProcW, DestroyAcceleratorTable, DestroyIcon,
    DestroyWindow, DialogBoxParamW, DrawIconEx, DrawMenuBar, EN_CHANGE, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE,
    ES_READONLY, EndDialog, EndMenu, FALT, FCONTROL, FVIRTKEY, FindWindowW, GWLP_USERDATA, GetClientRect, GetCursorPos,
    GetDlgItem, GetMenu, GetParent, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, HACCEL, HICON, HMENU, HTCLIENT, HWND_NOTOPMOST, HWND_TOPMOST, ICON_BIG, ICON_SMALL,
    IDC_ARROW, IDC_NO, IDC_SIZENS, IDC_SIZEWE, IDCANCEL, IDCLOSE, IDOK, IsChild, IsIconic, IsWindow, IsWindowVisible,
    IsZoomed, KillTimer, LoadCursorW, MF_BYCOMMAND, MF_CHECKED, MF_GRAYED, MF_STRING, MF_UNCHECKED, MINMAXINFO, MSG,
    MoveWindow, PostMessageW, RegisterClassW, SIZE_RESTORED, SM_CXICON, SM_CXSMICON, SW_HIDE, SW_RESTORE, SW_SHOW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetCursor, SetDlgItemTextW,
    SetForegroundWindow, SetMenu, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, TranslateAcceleratorW, WA_INACTIVE, WINDOW_EX_STYLE, WINDOW_LONG_PTR_INDEX,
    WINDOW_STYLE, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM, WM_ENDSESSION, WM_ENTERMENULOOP, WM_ERASEBKGND, WM_EXITMENULOOP,
    WM_GETDLGCODE, WM_GETMINMAXINFO, WM_INITDIALOG, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MEASUREITEM, WM_MENUCHAR,
    WM_MOUSEMOVE, WM_MOVE, WM_NCDESTROY, WM_NOTIFY, WM_PAINT, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SETFONT, WM_SETICON, WM_SHOWWINDOW, WM_SIZE, WM_TIMER, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN,
    WS_EX_CLIENTEDGE, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, PWSTR, Result as WinResult, w};

use uuid::Uuid;

use crate::busy::BusyGuard;
use crate::datacheck::{CleanResult, DataReport, TempPlace};
use crate::dpi;
use crate::folder_security::{Concern, FolderReport, Unverified};
use crate::icons;
use crate::menu_draw::{self, MenuBar, PopupMenu};
use crate::native::drag_image;
use crate::native::images::{
    ImageContent, ImageRequest, ImageSource, LoadedImage, Purpose, WantedPreview, WantedThumbs,
};
use crate::native::model::{
    EntryKind, HISTORY_LABEL, Row, RowCommand, RowMenu, RowTarget, Source, ToolCommand, TreeCommand, TreeMenu,
    TreeNode, delete_folder_message, index_of, readable_bytes,
};
use crate::native::win32::{command_id_and_code, mouse_point, point_lparam, wide, window_text};
use crate::store::Direction;
use crate::tools::text::TextTransform;

// 役割ごとに分けた子のモジュール（どれも `use super::*` で、このモジュールの項目と `use` をそのまま使う）
mod dialogs;
mod menus;
mod panes;
mod row_drag;
mod tree_edit;

pub(crate) use self::dialogs::folder_report_text;
use self::dialogs::*;
pub use self::dialogs::{FolderChoice, show_clean_result, show_data_report, show_folder_report};
use self::menus::*;
use self::panes::*;
use self::row_drag::*;
use self::tree_edit::*;

/// 起床の要求（`post_wake`）。受けたら `ViewerHandler::on_wake` を呼ぶ。
const WM_APP_WAKE: u32 = WM_APP + 1;
/// 二重起動した側のプロセスからの表示要求（`request_show_existing`）。
pub const WM_APP_SHOW_REQUEST: u32 = WM_APP + 2;
/// 画像の読み込みスレッドから結果が届いた（`ViewerWindow::image_notifier`）。
const WM_APP_IMAGE: u32 = WM_APP + 3;
/// 一覧の選択の変化をまとめて1回だけハンドラへ伝える（`report_selection`）。
const WM_APP_SELECTION: u32 = WM_APP + 4;
/// ツリーの名前の編集の後始末（`TVN_ENDLABELEDIT` から戻った後に行う）
const WM_APP_EDIT_DONE: u32 = WM_APP + 5;
/// 一覧のフォルダの行を開く（一覧の通知の処理から戻った後に、ツリーでそのフォルダを選ぶ。`activate_row`）
const WM_APP_OPEN_FOLDER: u32 = WM_APP + 6;

/// プレビューの画像を描く子ウィンドウのクラス名。
const IMAGE_CLASS_NAME: PCWSTR = w!("CLCLR_ImagePreview");

/// ビューアのウィンドウのクラス名。二重起動時に既存のウィンドウを探すのにも使う（タイトルで探すと、
/// 同じ名前のフォルダを開いているエクスプローラーのウィンドウに当たるため、クラス名で探す）。
pub const CLASS_NAME: PCWSTR = w!("CLCLR_Viewer");

/// アプリのアイコンのリソース（`res/app.rc` の ID 1。MAKEINTRESOURCE(1) と同じで、指す先の無い整数のアドレス）。
const APP_ICON_RESOURCE: PCWSTR = PCWSTR(std::ptr::without_provenance(1));

const ID_TREE: i32 = 100;
const ID_LIST: i32 = 101;
const ID_PREVIEW: i32 = 102;
const ID_SEARCH: i32 = 103;
/// プレビューの画像の子ウィンドウ（画像のときだけ EDIT の代わりに出す）
const ID_IMAGE: i32 = 104;

/// メニューバーとアクセラレータのコマンド ID（子コントロールの ID・IDOK・IDCANCEL と重ならない値）。
const CMD_SETTINGS: u16 = 200;
const CMD_CLEAR_HISTORY: u16 = 201;
const CMD_CLEAR_CLIPBOARD: u16 = 202;
const CMD_TOPMOST: u16 = 203;
const CMD_ABOUT: u16 = 204;
/// Ctrl+F で検索欄へ（アクセラレータだけで、メニューには出さない）
const CMD_FIND: u16 = 205;
/// データのチェック
const CMD_CHECK_DATA: u16 = 206;
/// Alt+↑・Alt+↓ で、一覧で選んでいるピン留めの行を上・下へ（アクセラレータだけで、メニューバーには出さない）
const CMD_MOVE_UP: u16 = 207;
const CMD_MOVE_DOWN: u16 = 208;

/// 確認（履歴のクリア・ピン留めのフォルダの削除）とデータのチェックの結果の「削除」ボタンの ID（`IDCANCEL` などの
/// 共通ボタンと重ならない値）。
const CONFIRM_DELETE: i32 = 1000;
/// 保存先のフォルダの権限の警告の「このまま使う」「今後は確かめない」ボタンの ID。
const FOLDER_CONTINUE: i32 = 1001;
const FOLDER_STOP_CHECKING: i32 = 1002;

/// ビューアのウィンドウのスタイル（大きさの換算 `AdjustWindowRectExForDpi` でも使う）。
const VIEWER_STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPEDWINDOW.0 | WS_CLIPCHILDREN.0);

/// 検索欄の入力が止まってから絞り込むまでの待ち（打鍵ごとに全件を調べないため）。
/// IME の変換中は EDIT の中身が変わらないので、確定してから絞り込まれる。
const SEARCH_TIMER_ID: usize = 1;
const SEARCH_DELAY_MS: u32 = 150;

/// 表示している間、一覧の2行目の経過時間（「N分前」、分の刻み）を古くしないための描き直しの間隔。
const AGE_TIMER_ID: usize = 2;
const AGE_REFRESH_MS: u32 = 30_000;

/// 終了の要求の後もメニュー・確認ダイアログが開いているときに、閉じる要求をやり直すタイマー
/// （`retry_modal_close`）
const CLOSE_RETRY_TIMER_ID: usize = 3;
const CLOSE_RETRY_MS: u32 = 500;

/// プレビュー欄が広がって、今の画像より大きく出せるようになったときの読み直しの待ち（ウィンドウの大きさや
/// 境目をドラッグしている間に何度も頼まないため）。
const PREVIEW_REFIT_TIMER_ID: usize = 4;
const PREVIEW_REFIT_DELAY_MS: u32 = 200;

/// 種別アイコン・サムネイルの大きさと、行の上下左右の余白（96 DPI 基準。実際の大きさは
/// ウィンドウの DPI に合わせる。`Metrics`）。
const ICON_SIZE: i32 = 32;
const ROW_PAD: i32 = 4;
/// ツリーのアイコンの大きさ（96 DPI 基準。32px の素材を縮めて使う）。
const TREE_ICON_SIZE: i32 = 16;

/// ウィンドウの DPI に合わせたフォントと寸法。作成時と `WM_DPICHANGED` で作り直す（`apply_dpi`）。
struct Metrics {
    font: HFONT,
    bold_font: HFONT,
    /// 既定の GUI フォントを借りている（取得に失敗したとき。解放しない）
    stock_font: bool,
    icon_size: i32,
    pad: i32,
    row_height: i32,
    search_height: i32,
    /// ツリーのアイコン（履歴・フォルダ・ピン留めの順。`tree_image`）。ツリーはこれを破棄しない
    /// （Microsoft Learn の TVM_SETIMAGELIST の説明）ので、差し替えた後に Drop で破棄する
    tree_images: HIMAGELIST,
    /// ウィンドウのアイコン（exe のアイコンのリソース。小＝タイトルバー、大＝Alt+Tab）。ウィンドウは WM_SETICON で
    /// 渡したアイコンを破棄しないので、差し替えた後に Drop で破棄する（`set_window_icons`）
    window_icons: [HICON; 2],
}

impl Metrics {
    fn new(hwnd: HWND, dpi: u32) -> Self {
        let (font, bold_font, stock_font) = create_fonts(dpi);
        let icon_size = dpi::scale_for_dpi(ICON_SIZE, dpi);
        let pad = dpi::scale_for_dpi(ROW_PAD, dpi);
        Self {
            font,
            bold_font,
            stock_font,
            icon_size,
            pad,
            row_height: row_height(hwnd, font, bold_font, icon_size, pad),
            search_height: search_height(hwnd, font, pad),
            tree_images: create_tree_images(dpi::scale_for_dpi(TREE_ICON_SIZE, dpi)),
            window_icons: [SM_CXSMICON, SM_CXICON]
                .map(|metric| load_app_icon(unsafe { GetSystemMetricsForDpi(metric, dpi) })),
        }
    }
}

impl Drop for Metrics {
    fn drop(&mut self) {
        unsafe {
            if !self.tree_images.is_invalid() {
                let _ = ImageList_Destroy(Some(self.tree_images));
            }
            for icon in self.window_icons {
                if !icon.is_invalid() {
                    let _ = DestroyIcon(icon);
                }
            }
        }
        if !self.stock_font {
            unsafe {
                let _ = DeleteObject(self.font.into());
                let _ = DeleteObject(self.bold_font.into());
            }
        }
    }
}

/// ツリーのアイコンのイメージリストを作る（`size` px 角。32px のアイコンはイメージリストが
/// 縮めて入れる）。作れなければ無効なハンドル（アイコンなしで表示する）。
fn create_tree_images(size: i32) -> HIMAGELIST {
    unsafe {
        let images = ImageList_Create(size, size, ILC_COLOR32, 3, 0);
        if images.is_invalid() {
            return images;
        }
        for rgba in [icons::HISTORY, icons::FOLDER, icons::PINNED] {
            let icon = crate::tray::icon_from_rgba(rgba, ICON_SIZE).unwrap_or_default();
            // 失敗した分は -1 が返るだけ（後の添字がずれないよう、失敗しても続けない）
            if icon.is_invalid() || ImageList_ReplaceIcon(images, -1, icon) < 0 {
                if !icon.is_invalid() {
                    let _ = DestroyIcon(icon);
                }
                let _ = ImageList_Destroy(Some(images));
                return HIMAGELIST::default();
            }
            // イメージリストはコピーを持つので、元のアイコンは破棄してよい
            let _ = DestroyIcon(icon);
        }
        images
    }
}

/// exe のアイコンのリソース（`res/app.rc` の ID 1）を `size` px 角で読む。リソースにその大きさが
/// 無ければ、大きい方を縮めて作る（Microsoft Learn の LoadIconWithScaleDown）。読めなければ無効な
/// ハンドル（既定のアイコンのまま）。
fn load_app_icon(size: i32) -> HICON {
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return HICON::default();
        };
        LoadIconWithScaleDown(Some(module.into()), APP_ICON_RESOURCE, size, size).unwrap_or_default()
    }
}

/// `Metrics` のウィンドウのアイコンをウィンドウに付ける（作成時と DPI の変更の後。古いアイコンは呼び出し側が
/// `Metrics` ごと破棄する）。
fn set_window_icons(hwnd: HWND) {
    let Some(ctx) = (unsafe { ctx_ref(hwnd) }) else {
        return;
    };
    let [small, big] = ctx.metrics.borrow().window_icons;
    unsafe {
        SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(small.0 as isize)));
        SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(big.0 as isize)));
    }
}

/// ツリーの項目のアイコンの添字（`create_tree_images` の順）。
fn tree_image(source: Source) -> i32 {
    match source {
        Source::History => 0,
        Source::Pinned(None) => 2,
        Source::HistoryGroup(_) | Source::Pinned(Some(_)) => 1,
    }
}

/// ツリーの項目の表示名。「履歴」には件数を添える（「履歴 (件数)」）。
fn tree_label(node: &TreeNode, history_count: usize) -> String {
    match node.source {
        Source::History => format!("{} ({history_count})", node.label),
        _ => node.label.clone(),
    }
}

/// ビューアのウィンドウの出来事を受け取る側（メインスレッドで呼ばれる）。
pub trait ViewerHandler {
    /// 他スレッドから `WM_APP_WAKE` が届いた。
    fn on_wake(&self, hwnd: HWND);
    /// 閉じる操作（×・Alt+F4・`WM_CLOSE`）。ウィンドウを隠すか終了するかは受け取った側が決める。
    /// ウィンドウはここでは破棄しない（`DefWindowProcW` の既定処理は `DestroyWindow` を呼ぶため流さない）。
    fn on_close(&self, hwnd: HWND);
    /// ウィンドウが表示された（非表示の間に溜まった変更を反映する契機）。
    fn on_shown(&self, hwnd: HWND);
    /// ツリーで表示対象が選ばれた（ユーザーの操作。`set_tree` による再構築中は呼ばない）。
    fn on_source_selected(&self, hwnd: HWND, source: Source);
    /// ウィンドウが隠れた（プレビューや検索用のキャッシュを捨てる契機）。
    fn on_hidden(&self, hwnd: HWND);
    /// 一覧の選択が変わった（ユーザーの操作。`set_rows` による変化は戻り値で返し、ここでは呼ばない）。
    fn on_selection_changed(&self, hwnd: HWND, id: Option<Uuid>);
    /// 検索欄の入力が変わった（入力が止まってから `SEARCH_DELAY_MS` 後）。
    fn on_search_changed(&self, hwnd: HWND, text: String);
    /// ウィンドウの DPI が変わり、フォント・寸法を作り直した（プレビューの画像は捨ててあるので出し直す）。
    fn on_metrics_changed(&self, hwnd: HWND);
    /// Windows のセッションが終わる（サインアウト・再起動・シャットダウン。`WM_ENDSESSION` の
    /// wParam が TRUE）。この通知から戻るとプロセスはいつ終了させられてもおかしくなく、
    /// メッセージループを抜けた後の終了処理は行われない。保存などはここで済ませる。
    fn on_end_session(&self, hwnd: HWND);
    /// 一覧の行を送る（一覧にフォーカスがあるときの Enter・ダブルクリック）。対象は、その行を
    /// 作ったときの表示元の項目（`RowTarget`）。フォルダの行では呼ばない（ビューアがツリーでそのフォルダを選ぶ）。
    fn on_activate(&self, hwnd: HWND, target: RowTarget);
    /// 一覧の行を消す（一覧にフォーカスがあるときの Delete）。フォルダの行では呼ばない（ビューアが確認してから
    /// `on_tree_command` で伝える）。
    fn on_delete(&self, hwnd: HWND, target: RowTarget);
    /// 行の右クリックメニューに出す項目。None ならメニューを出さない（項目が見つからないなど）。
    /// サービスのロックはコピーを取る間だけ持つ。
    fn row_menu(&self, target: RowTarget) -> Option<RowMenu>;
    /// 右クリックメニューで選ばれた操作（メニューが閉じた後に呼ぶ。対象はメニューを出す前に決めたもの）。
    /// ドラッグで行を落としたとき（`RowCommand::Place`。マウスを放した後）もここへ来る。
    fn on_row_command(&self, hwnd: HWND, target: RowTarget, command: RowCommand);
    /// 一覧の行をドラッグできるか（ドラッグを始める前に聞く）。ピン留めの行は移動、履歴の行はツリーのピン留めへの
    /// ピン留めになる。
    fn can_drag_row(&self, target: RowTarget) -> bool;
    /// メニューバーの「ツール」の操作（メニューが閉じた後に呼ぶ。履歴のクリアは確認で「削除」を
    /// 選んだときだけ）。ツリーの「履歴」の右クリックメニューの「履歴のクリア...」もここへ来る。
    fn on_tool_command(&self, hwnd: HWND, command: ToolCommand);
    /// ツリーの項目の右クリックメニューに出すもの。None ならメニューを出さない。サービスのロックは
    /// メタデータを数える間だけ持つ。
    fn tree_menu(&self, source: Source) -> Option<TreeMenu>;
    /// ツリーの右クリックメニューで選ばれた操作（メニューと確認が閉じた後に、確認で「削除」を
    /// 選んだときだけ呼ぶ）。
    fn on_tree_command(&self, hwnd: HWND, command: TreeCommand);
    /// メニューバーの「ツール」→「設定...」（メニューが閉じた後に呼ぶ）。
    fn on_open_settings(&self, _hwnd: HWND) {}
    /// ピン留めのアイテムの今の名前（名前の変更のダイアログに入れる。外の None はアイテムが無い＝
    /// ダイアログを出さない、内の None は名前が無い）。サービスのロックはコピーを取る間だけ持つ。
    fn pinned_title(&self, id: Uuid) -> Option<Option<String>>;
    /// 名前の変更のダイアログで「OK」を押した（空なら自動の名前に戻す。ダイアログが閉じた後に呼ぶ）。
    fn on_rename_pinned(&self, hwnd: HWND, id: Uuid, title: String);
    /// 隠すときに、読み終えた一覧のサムネイルを残すか（表示し直したときに読み直さないため）。隠すたびに聞く。
    fn keeps_list_thumbnails(&self) -> bool {
        false
    }
}

/// 他スレッドからビューアのウィンドウを起こすための値。HWND は `Send` でないため整数で持つ。
#[derive(Clone, Copy)]
pub struct Waker(isize);

impl Waker {
    pub fn wake(&self) {
        post_wake(HWND(self.0 as *mut _));
    }
}

/// ビューアのウィンドウを起こす（`WM_APP_WAKE` を投げる。`ViewerHandler::on_wake` は、今の処理から戻った後に呼ばれる）。
pub fn post_wake(hwnd: HWND) {
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_APP_WAKE, WPARAM(0), LPARAM(0));
    }
}

/// アルファを掛けた 32bpp の DIB セクション（トップダウン）。Drop で解放する。
struct Bitmap {
    hbmp: HBITMAP,
    width: i32,
    height: i32,
}

impl Bitmap {
    /// `images::LoadedImage` の BGRA（アルファを掛けたもの）から作る。
    fn from_bgra(width: u32, height: u32, bgra: &[u8]) -> Option<Self> {
        if width == 0 || height == 0 || bgra.len() != (width * height * 4) as usize {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // 負の高さでトップダウン
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbmp = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
        if bits.is_null() {
            unsafe {
                let _ = DeleteObject(hbmp.into());
            }
            return None;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), bgra.len());
        }
        Some(Self { hbmp, width: width as i32, height: height as i32 })
    }

    /// `hdc` の (x, y) に w × h で描く（アルファで下地と重ねる）。
    unsafe fn draw(&self, hdc: HDC, x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            let mem = CreateCompatibleDC(Some(hdc));
            let old = SelectObject(mem, self.hbmp.into());
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = AlphaBlend(hdc, x, y, w, h, mem, 0, 0, self.width, self.height, blend);
            SelectObject(mem, old);
            let _ = DeleteDC(mem);
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.hbmp.into());
        }
    }
}

/// 画像の読み込みスレッドとのつなぎ（`attach_image_loader` で渡される）。
struct ImageLink {
    requests: Sender<ImageRequest>,
    results: Receiver<LoadedImage>,
    /// 今欲しいサムネイル（読み込みスレッドと共有。`ViewState::thumbs` で読み込みを待っている
    /// 項目と同じにそろえる）
    wanted: WantedThumbs,
    /// 今欲しいプレビューの依頼の番号（読み込みスレッドと共有。0 は無し）
    wanted_preview: WantedPreview,
    /// 最後に付けたプレビューの依頼の番号
    last_preview_ticket: Cell<u64>,
}

impl ImageLink {
    /// プレビューの新しい依頼の番号を付け、それを今欲しいものにする（前の依頼は読まずに捨てられる）。
    fn next_preview_ticket(&self) -> u64 {
        let ticket = self.last_preview_ticket.get() + 1;
        self.last_preview_ticket.set(ticket);
        self.wanted_preview.store(ticket, Ordering::SeqCst);
        ticket
    }

    /// 欲しいプレビューを無しにする（待っている依頼は読まずに捨てられる）。
    fn clear_wanted_preview(&self) {
        self.wanted_preview.store(0, Ordering::SeqCst);
    }

    fn with_wanted(&self, f: impl FnOnce(&mut std::collections::HashSet<Uuid>)) {
        if let Ok(mut wanted) = self.wanted.lock() {
            f(&mut wanted);
        }
    }
}

/// ウィンドウが持つ描画用の状態。
struct ViewState {
    /// 一覧のコピー。描画はここだけを読む
    rows: Vec<Row>,
    /// ツリー項目の lParam（添字）→ 表示対象
    tree_tokens: Vec<Source>,
    /// 一覧のサムネイル（None は読み込みを頼んだところ）。一覧にある項目の分だけ持ち、
    /// 隠したら捨てる（ハンドラが残すと答えたときは、読み終えたものだけ残す。`release_images`）
    thumbs: HashMap<Uuid, Option<Bitmap>>,
    /// 画像の依頼の世代。隠したときに進め、古い世代の結果を捨てる
    generation: u64,
    /// プレビューで画像を待っている項目
    preview_wanted: Option<Uuid>,
    /// プレビューの画像（プレビュー欄の大きさに収めたもの）
    preview_image: Option<Bitmap>,
    /// プレビューの画像の読み込み元（欄が広がったときに読み直す）
    preview_source: Option<ImageSource>,
    /// プレビューの画像の元の大きさ（届いた結果で分かる。読み直すと大きく出せるかの判定に使う）
    preview_source_size: Option<(u32, u32)>,
}

impl ViewState {
    /// プレビューで項目 `id` の画像（読み込み元 `source`）を待つ状態にする。画像と元の大きさは、届くまで無し。
    fn start_preview(&mut self, id: Uuid, source: ImageSource) {
        self.preview_wanted = Some(id);
        self.preview_image = None;
        self.preview_source = Some(source);
        self.preview_source_size = None;
    }

    /// プレビューの画像の状態（待っている項目・画像・読み込み元・元の大きさ）をすべて消す。
    fn clear_preview(&mut self) {
        self.preview_wanted = None;
        self.preview_image = None;
        self.preview_source = None;
        self.preview_source_size = None;
    }
}

/// `GWLP_USERDATA` に置くウィンドウのコンテキスト。フォント・アイコンは作成時に作り、破棄時に解放する。
struct WindowCtx {
    handler: Rc<dyn ViewerHandler>,
    view: RefCell<ViewState>,
    /// `set_tree` でツリーを作り直している間（選択の変化をハンドラへ伝えない）
    tree_rebuilding: Cell<bool>,
    /// `set_rows` で一覧を差し替えている間（選択の変化をハンドラへ伝えない）
    rows_updating: Cell<bool>,
    /// 選択の変化を伝える `WM_APP_SELECTION` を送ってあり、まだ処理していない
    selection_posted: Cell<bool>,
    /// ウィンドウが非アクティブになったときにフォーカスがあった子コントロール（Alt+Tab などで戻った
    /// ときに戻す。HWND は `Send` でないので整数で持つ。0 は無し）
    last_focus: Cell<isize>,
    images: RefCell<Option<ImageLink>>,
    /// メニューを表示している（行の右クリックメニューの `TrackPopupMenu`、メニューバー・ウィンドウメニューの
    /// モーダルループの中）。この間に隠す・終了の要求が来たら `EndMenu` で閉じる（`cancel_modal`）。
    /// ウィンドウの破棄はこの間に起こさない
    menu_open: Cell<bool>,
    /// 表示中のダイアログ（確認・バージョン情報の TaskDialog、名前の変更の入力ダイアログのウィンドウ。0 は無し）。
    /// モーダルループの中なので、隠す・終了の要求が来たら「キャンセル」で閉じる（`cancel_modal`。閉じ方は
    /// `dialog_kind` で変える）。ウィンドウの破棄はこの間に起こさない
    dialog: Cell<isize>,
    /// 表示中（または開きかけ）のダイアログの種類。開く前に立てる
    dialog_kind: Cell<DialogKind>,
    /// ダイアログを呼んでから、ウィンドウができて `dialog` が立つ（TaskDialog は `TDN_CREATED`、入力ダイアログは
    /// `WM_INITDIALOG`）までの間。この間もモーダルの表示中として扱う
    /// （`modal_is_open`。終了の要求の後の閉じるやり直しのタイマーを張らせる）
    dialog_opening: Cell<bool>,
    /// 開きかけのダイアログに閉じる要求が来たフラグ。ウィンドウができたときに立っていれば、すぐにキャンセルで閉じる
    dialog_cancel: Cell<bool>,
    /// DPI に合わせたフォントと寸法（`WM_DPICHANGED` で差し替える。借用は描画・配置の間だけ）
    metrics: RefCell<Metrics>,
    /// 一覧の種別アイコン（`EntryKind` の順）と、ピン留めのフォルダの行のアイコン（最後）
    icons: [HICON; 5],
    /// 開くフォルダの行（`WM_APP_OPEN_FOLDER` を処理するときにツリーで選ぶ。`activate_row`）
    open_folder: Cell<Option<Uuid>>,
    /// Ctrl+F などのキー操作（メインのメッセージループが `translate_accelerator` で使う）
    accel: HACCEL,
    /// 最小化・最大化していないときのクライアント領域の大きさ（96 DPI 基準の px）。隠すとき・終了時に
    /// 設定へ保存する（`normal_size`）
    normal_size: Cell<(u32, u32)>,
    /// 最小化・最大化していないときのウィンドウの左上（物理 px の画面座標。`GetWindowRect`）。隠すとき・終了時に
    /// 設定へ保存する（`normal_position`）
    normal_position: Cell<(i32, i32)>,
    /// ツリーの「履歴」の項目（件数の表示を書き換える。0 は無し）と、表示している件数
    history_item: Cell<isize>,
    history_count: Cell<usize>,
    /// 境目をドラッグして決めたツリーの幅・プレビューの高さ（96 DPI 基準）。None の間は既定の比率の
    /// 配置（`compute_layout`）。保存はしない
    tree_width: Cell<Option<u32>>,
    preview_height: Cell<Option<u32>>,
    /// ドラッグ中の境目（マウスを捕まえている間）
    drag: Cell<Option<Drag>>,
    /// ドラッグ中の一覧の行（マウスを捕まえている間。`begin_row_drag`）。描画は落とす先のマークをここから読む
    row_drag: Cell<Option<RowDrag>>,
    /// 行のドラッグを右ボタンで取り消し、右ボタンを離すのを待っている（その間もマウスを捕まえておく。
    /// `cancel_row_drag_by_right_button`）
    row_drag_right_up: Cell<bool>,
    /// ドラッグ中の行の絵の小さいウィンドウ（`drag_image`。HWND は `Send` でないので整数で持つ。0 は無し）
    drag_image: Cell<isize>,
    /// ウィンドウに付けているメニューバー（ドロップダウンは自前描画。`menu_draw::MenuBar` の説明）。ウィンドウの破棄の前に
    /// 外す（`ViewerWindow` の `Drop`）。借用はメニューバーを差し替える間だけ
    menu_bar: RefCell<Option<MenuBar>>,
    /// ウィンドウの DPI が変わったが、メニュー・確認ダイアログの表示中なので、メニューバーの作り直しを保留している
    /// （閉じた後の起床で行う）
    menu_bar_pending: Cell<bool>,
    /// 最前面に表示しているか（メニューバーを作り直すときにチェックを引き継ぐ）
    topmost: Cell<bool>,
    /// ツリーの右クリックメニューの間だけ強調している項目（`show_tree_menu`）。メニューの間にツリーが
    /// 作り直されたら、`set_tree` が新しい項目へ強調を付け直す
    tree_hilite: Cell<Option<Source>>,
    /// ツリーで右ボタンを押している間の、押した項目の表示元（項目の上でなければ内の None）。
    /// 離したとき・マウスを失ったときに下ろす（`tree_subclass_proc`）
    tree_rpress: Cell<Option<Option<Source>>>,
    /// ツリーの名前の編集（`tree_edit`）
    edit: TreeEdit,
    /// 終了の後片付け中（`begin_teardown`）。送られたメッセージが来ても、アプリの処理（ハンドラ）を呼ばない
    teardown: Cell<bool>,
    /// プレビューの EDIT に「（プレビューなし）」を出している（薄い文字で描く。`WM_CTLCOLORSTATIC`）
    preview_none: Cell<bool>,
}

impl WindowCtx {
    fn icon(&self, kind: EntryKind) -> HICON {
        self.icons[match kind {
            EntryKind::Text => 0,
            EntryKind::Image => 1,
            EntryKind::File => 2,
            EntryKind::Other => 3,
        }]
    }

    /// ピン留めのフォルダの行・項目のアイコン（`icons` の最後）。
    fn folder_icon(&self) -> HICON {
        self.icons[4]
    }

    /// 一覧の行のアイコン（フォルダの行はフォルダ、ほかは種別）。
    fn row_icon(&self, row: &Row) -> HICON {
        if row.folder.is_some() { self.folder_icon() } else { self.icon(row.kind) }
    }

    /// 画像の読み込みを頼む（読み込みスレッドがまだ無ければ何もしない）。プレビューの依頼は新しい番号を
    /// 付け、それより前のプレビューの依頼を読み込みスレッドに捨てさせる。
    fn request_image(&self, id: Uuid, purpose: Purpose, source: ImageSource, max_width: u32, max_height: u32) {
        let generation = self.view.borrow().generation;
        if let Some(link) = self.images.borrow().as_ref() {
            let preview_ticket = if purpose == Purpose::Preview { link.next_preview_ticket() } else { 0 };
            let _ = link.requests.send(ImageRequest {
                generation,
                id,
                purpose,
                source,
                max_width,
                max_height,
                preview_ticket,
            });
        }
    }
}

/// ビューアのウィンドウ。Drop でウィンドウを破棄する（メッセージループを抜けた後に破棄すること）。
pub struct ViewerWindow {
    hwnd: HWND,
}

impl ViewerWindow {
    /// 非表示のビューアのウィンドウと子コントロールを作る。`logical_size` はクライアント領域の大きさ
    /// （96 DPI 基準の px。設定の `viewer_width`・`viewer_height` と同じく、枠とメニューバーを除いた大きさ）。
    /// `position` はウィンドウの左上（物理 px の画面座標。設定の `viewer_position`）。その位置のウィンドウがどのモニターにも
    /// 重ならなければ使わず、`None` と同じく Windows に任せる。重なれば、そのモニターの作業領域に収める
    /// （`fit_to_work_area`）。
    pub fn create(
        title: &str,
        logical_size: (u32, u32),
        position: Option<(i32, i32)>,
        handler: Rc<dyn ViewerHandler>,
    ) -> WinResult<Self> {
        init_common_controls();
        register_class()?;
        let mut menu = create_menu_bar(unsafe { GetDpiForSystem() })?;
        let (width, height) = window_size_for_client(logical_size, unsafe { GetDpiForSystem() });
        // 大きさは置く先のモニターの DPI で後から合わせ直すので、ここではシステムの DPI での大きさで判定する
        let position = position.filter(|&(x, y)| {
            let rc = RECT { left: x, top: y, right: x.saturating_add(width), bottom: y.saturating_add(height) };
            !unsafe { MonitorFromRect(&rc, MONITOR_DEFAULTTONULL) }.is_invalid()
        });
        let (x, y) = position.unwrap_or((CW_USEDEFAULT, CW_USEDEFAULT));
        let title = wide(title);
        let created = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                CLASS_NAME,
                PCWSTR(title.as_ptr()),
                VIEWER_STYLE,
                x,
                y,
                width,
                height,
                None,
                Some(menu.handle()),
                Some(GetModuleHandleW(None)?.into()),
                None,
            )
        };
        // ウィンドウに付かなかったメニューは、`menu` の破棄が破棄する（ウィンドウに付いた後は、ウィンドウの破棄の前に外す。`Drop`）
        let hwnd = created?;
        menu.mark_attached();
        // コンテキストは作成中のメッセージ（WM_SIZE など）では使わないため、作成に成功してから渡す。
        // 以降は Drop（DestroyWindow → WM_NCDESTROY）で解放される
        let window = Self { hwnd };
        // ウィンドウが出るモニターの DPI（PerMonitorV2 ではウィンドウごとに異なりうる）に合わせる
        let metrics = Metrics::new(hwnd, unsafe { GetDpiForWindow(hwnd) });
        let font = metrics.font;
        let ctx = Box::new(WindowCtx {
            handler,
            view: RefCell::new(ViewState {
                rows: Vec::new(),
                tree_tokens: Vec::new(),
                thumbs: HashMap::new(),
                generation: 0,
                preview_wanted: None,
                preview_image: None,
                preview_source: None,
                preview_source_size: None,
            }),
            tree_rebuilding: Cell::new(false),
            rows_updating: Cell::new(false),
            selection_posted: Cell::new(false),
            last_focus: Cell::new(0),
            images: RefCell::new(None),
            menu_open: Cell::new(false),
            dialog: Cell::new(0),
            dialog_kind: Cell::new(DialogKind::Task),
            dialog_opening: Cell::new(false),
            dialog_cancel: Cell::new(false),
            metrics: RefCell::new(metrics),
            icons: create_icons(),
            open_folder: Cell::new(None),
            accel: create_accelerators(),
            normal_size: Cell::new(logical_size),
            normal_position: Cell::new((0, 0)),
            history_item: Cell::new(0),
            history_count: Cell::new(0),
            tree_width: Cell::new(None),
            preview_height: Cell::new(None),
            drag: Cell::new(None),
            row_drag: Cell::new(None),
            row_drag_right_up: Cell::new(false),
            drag_image: Cell::new(0),
            menu_bar: RefCell::new(Some(menu)),
            menu_bar_pending: Cell::new(false),
            topmost: Cell::new(false),
            tree_hilite: Cell::new(None),
            tree_rpress: Cell::new(None),
            edit: TreeEdit::new(),
            teardown: Cell::new(false),
            preview_none: Cell::new(false),
        });
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(ctx) as isize);
        }
        // 一覧は作成時に WM_MEASUREITEM で行の高さを問い合わせるため、コンテキストの後に作る
        create_children(hwnd, font)?;
        // 行の高さは、後から変えられるよう空のイメージリストの高さでも指定する（apply_dpi）
        set_row_height(hwnd);
        set_tree_images(hwnd);
        set_window_icons(hwnd);
        // ウィンドウが出るモニターの DPI がシステムの DPI と違えば、メニューバーをその DPI で作り直し、大きさを合わせ直す
        if let Some(ctx) = unsafe { ctx_ref(hwnd) } {
            let bar_dpi = ctx.menu_bar.borrow().as_ref().map(MenuBar::dpi);
            if bar_dpi != Some(unsafe { GetDpiForWindow(hwnd) }) {
                rebuild_menu_bar(hwnd, ctx, unsafe { GetDpiForWindow(hwnd) });
            }
        }
        let (width, height) = window_size_for_client(logical_size, unsafe { GetDpiForWindow(hwnd) });
        unsafe {
            let _ = SetWindowPos(hwnd, None, 0, 0, width, height, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        if position.is_some() {
            fit_to_work_area(hwnd);
        }
        // Windows に任せた位置は作成中（コンテキストを置く前）に決まるので、ここで覚える
        if let (Some(ctx), Some(origin)) = (unsafe { ctx_ref(hwnd) }, window_origin(hwnd)) {
            ctx.normal_position.set(origin);
        }
        layout(hwnd);
        Ok(window)
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn waker(&self) -> Waker {
        Waker(self.hwnd.0 as isize)
    }

    /// 画像の読み込みスレッドが結果を送った後に呼ぶ通知（`images::spawn` に渡す）。
    pub fn image_notifier(&self) -> impl Fn() + Send + 'static {
        let hwnd = self.hwnd.0 as isize;
        move || unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_IMAGE, WPARAM(0), LPARAM(0));
        }
    }
}

/// 画像の読み込みスレッドとつなぐ。依頼の送り手はウィンドウが持ち、ウィンドウの破棄で手放す
/// （読み込みスレッドはそれで終わる）。`wanted` は読み込みスレッドに渡したものと同じもの。
pub fn attach_image_loader(
    hwnd: HWND,
    requests: Sender<ImageRequest>,
    results: Receiver<LoadedImage>,
    wanted: WantedThumbs,
    wanted_preview: WantedPreview,
) {
    if let Some(ctx) = unsafe { ctx_ref(hwnd) } {
        *ctx.images.borrow_mut() =
            Some(ImageLink { requests, results, wanted, wanted_preview, last_preview_ticket: Cell::new(0) });
    }
}

/// プレビューに画像を出す。EDIT を隠して画像の子ウィンドウを出し、プレビュー欄の大きさに収めた画像の
/// 読み込みを頼む（届くまでは空）。
pub fn show_preview_image(hwnd: HWND, id: Uuid, source: ImageSource) {
    let Some(ctx) = (unsafe { ctx_ref(hwnd) }) else {
        return;
    };
    let (Ok(edit), Ok(image)) =
        (unsafe { GetDlgItem(Some(hwnd), ID_PREVIEW) }, unsafe { GetDlgItem(Some(hwnd), ID_IMAGE) })
    else {
        return;
    };
    ctx.preview_none.set(false);
    ctx.view.borrow_mut().start_preview(id, source.clone());
    let mut rc = RECT::default();
    unsafe {
        let _ = SetWindowTextW(edit, w!(""));
        let _ = ShowWindow(edit, SW_HIDE);
        let _ = ShowWindow(image, SW_SHOW);
        let _ = InvalidateRect(Some(image), None, true);
        let _ = GetClientRect(image, &mut rc);
    }
    ctx.request_image(id, Purpose::Preview, source, rc.right.max(1) as u32, rc.bottom.max(1) as u32);
}

impl Drop for ViewerWindow {
    fn drop(&mut self) {
        unsafe {
            // メニューバーを外してから破棄し、項目のデータを解放する（ウィンドウの破棄とデータの解放の順番に頼らない）。
            // 外せなかったときはウィンドウがメニューを破棄するので、項目のデータは解放せずに残す
            if let Some(ctx) = ctx_ref(self.hwnd) {
                // 借用は取り出すだけで終える（`SetMenu` がメッセージを送る間に借用を持たない）
                let bar = ctx.menu_bar.borrow_mut().take();
                if let Some(bar) = bar {
                    if SetMenu(self.hwnd, None).is_ok() {
                        drop(bar.detached());
                    } else {
                        std::mem::forget(bar);
                    }
                }
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// ウィンドウを表示して前面へ出す（最小化中なら元に戻す）。キーボードのフォーカスは一覧に置く。
/// 作業領域からはみ出していれば、起動時と同じく収める（`fit_to_work_area`。動作中にタイトルバーを
/// タスクバーの下や画面の外へ動かしてつかめなくなっても、出す操作で戻るように）。表示中に呼ばれたとき
/// （トレイのダブルクリックなど）も同じ。最大化中は動かさない。
pub fn show(hwnd: HWND) {
    unsafe {
        let iconic = IsIconic(hwnd).as_bool();
        // 最小化中は、元に戻した後の位置で収める（最小化中のウィンドウの矩形は、元に戻したときの位置ではない）
        if !iconic && !IsZoomed(hwnd).as_bool() {
            fit_to_work_area(hwnd);
        }
        let _ = ShowWindow(hwnd, if iconic { SW_RESTORE } else { SW_SHOW });
        if iconic && !IsZoomed(hwnd).as_bool() {
            fit_to_work_area(hwnd);
        }
        let _ = SetForegroundWindow(hwnd);
    }
    focus_list(hwnd);
}

/// ウィンドウを隠す（閉じる = トレイへ隠す）。メニュー・確認ダイアログを表示していれば先に閉じる。
pub fn hide(hwnd: HWND) {
    cancel_modal(hwnd);
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

/// メニュー・確認ダイアログを表示しているか（その間は失敗の通知を出さずに保留する。閉じるとウィンドウは
/// 自分を起こすので、そのときに出る）。
pub fn modal_is_open(hwnd: HWND) -> bool {
    unsafe { ctx_ref(hwnd) }.is_some_and(|ctx| ctx.menu_open.get() || dialog_active(ctx))
}

/// テスト用: メニューの表示中の状態にする・戻す（`modal_is_open` を見る側のテストのため。メニューは出さない）。
#[cfg(test)]
pub(crate) fn set_menu_open(hwnd: HWND, open: bool) {
    if let Some(ctx) = unsafe { ctx_ref(hwnd) } {
        ctx.menu_open.set(open);
    }
}

/// TaskDialog か名前の入力ダイアログを表示している、または開きかけ（呼んだが `TDN_CREATED`・`WM_INITDIALOG` がまだ）か。
fn dialog_active(ctx: &WindowCtx) -> bool {
    ctx.dialog.get() != 0 || ctx.dialog_opening.get()
}

/// メニュー・確認ダイアログを表示していれば閉じる（隠す・終了の要求のとき）。閉じたメニューで
/// 選ばれた操作は無く（`TrackPopupMenu` は 0 を返す）、確認は「キャンセル」になる。ツリーの名前の
/// 編集中・行のドラッグ中なら取り消す（`cancel_edit`・`cancel_row_drag`）。表示していなければ何もしない。
pub fn cancel_modal(hwnd: HWND) {
    let Some(ctx) = (unsafe { ctx_ref(hwnd) }) else {
        return;
    };
    // ツリーの名前の編集・行のドラッグはモーダルではないが、隠す・終了のときは取り消す
    cancel_edit(hwnd, ctx);
    cancel_row_drag(hwnd, ctx);
    unsafe {
        if ctx.menu_open.get() {
            let _ = EndMenu();
        }
        let dialog = ctx.dialog.get();
        if dialog != 0 {
            cancel_dialog(HWND(dialog as *mut _), ctx.dialog_kind.get());
        } else if ctx.dialog_opening.get() {
            // まだウィンドウが無い（`TDN_CREATED`・`WM_INITDIALOG` の前）。ウィンドウができたらすぐ閉じるようフラグを立てる
            // （`confirm_callback`・`name_dialog_proc`）
            ctx.dialog_cancel.set(true);
        }
    }
}

/// 追跡しているダイアログの種類（`cancel_modal` が閉じる要求の送り方を変える）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DialogKind {
    /// TaskDialog（確認・バージョン情報）。`TDM_CLICK_BUTTON`（IDCANCEL）で閉じる
    Task,
    /// 入力ダイアログ（名前の変更。`DialogBoxParamW`）。`WM_COMMAND`（IDCANCEL）で閉じる
    Input,
}

/// ダイアログを「キャンセル」で閉じる（確認はキャンセル、入力は捨てる）。
unsafe fn cancel_dialog(dialog: HWND, kind: DialogKind) {
    unsafe {
        match kind {
            DialogKind::Task => {
                SendMessageW(dialog, TDM_CLICK_BUTTON.0 as u32, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(0)));
            }
            DialogKind::Input => {
                SendMessageW(dialog, WM_COMMAND, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(0)));
            }
        }
    }
}

/// 終了の要求の後（`App::begin_exit` の `cancel_modal` の後）に呼ぶ。まだメニュー・確認ダイアログが
/// 開いていれば、`CLOSE_RETRY_MS` ごとのタイマーで閉じる要求（`cancel_modal`）をやり直す（`EndMenu` が
/// 一度で閉じなかった場合に備える）。閉じたら・後片付けに入ったら止まる。上限は無く、
/// やり直しでも閉じなければ終了は進まない（残る危険）。
pub fn retry_modal_close(hwnd: HWND) {
    if modal_is_open(hwnd) {
        unsafe {
            SetTimer(Some(hwnd), CLOSE_RETRY_TIMER_ID, CLOSE_RETRY_MS, None);
        }
    }
}

/// 終了の後片付けに入る（メインのループを抜け、最後の保存をした後。ホットキー・トレイのスレッドを
/// 止める前に呼ぶ）。以後、送られたメッセージが来ても、アプリの処理（ハンドラ）を呼ばない。`WM_CLOSE` は
/// 何もしない。ウィンドウの破棄（`WM_DESTROY`・`WM_NCDESTROY`）はそのまま。既定の処理（活性化など）と子コントロール
/// の処理は走る。やり直しのタイマーと、プレビューの読み直しのタイマーも止める。
pub fn begin_teardown(hwnd: HWND) {
    if let Some(ctx) = unsafe { ctx_ref(hwnd) } {
        ctx.teardown.set(true);
        unsafe {
            let _ = KillTimer(Some(hwnd), CLOSE_RETRY_TIMER_ID);
            let _ = KillTimer(Some(hwnd), PREVIEW_REFIT_TIMER_ID);
        }
    }
}

/// 最前面に表示するかを変え、「ツール」の「最前面に表示」のチェックを合わせる。
pub fn set_topmost(hwnd: HWND, on: bool) {
    if let Some(ctx) = unsafe { ctx_ref(hwnd) } {
        ctx.topmost.set(on);
    }
    unsafe {
        let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        let check = if on { MF_CHECKED } else { MF_UNCHECKED };
        CheckMenuItem(GetMenu(hwnd), CMD_TOPMOST as u32, (MF_BYCOMMAND | check).0);
    }
}

/// 最小化・最大化していないときのクライアント領域の大きさ（96 DPI 基準の px）。
pub fn normal_size(hwnd: HWND) -> Option<(u32, u32)> {
    unsafe { ctx_ref(hwnd) }.map(|ctx| ctx.normal_size.get())
}

/// 最小化・最大化していないときのウィンドウの左上（物理 px の画面座標）。
pub fn normal_position(hwnd: HWND) -> Option<(i32, i32)> {
    unsafe { ctx_ref(hwnd) }.map(|ctx| ctx.normal_position.get())
}

/// ビューアのウィンドウ（とその子コントロール）宛てのキー操作をアクセラレータ（Ctrl+F・Alt+↑・Alt+↓）で変換する。
/// 変換したら true（メインのメッセージループは、そのメッセージをほかへ渡さない）。
pub fn translate_accelerator(hwnd: HWND, msg: &MSG) -> bool {
    let Some(ctx) = (unsafe { ctx_ref(hwnd) }) else {
        return false;
    };
    if ctx.accel.is_invalid() || (msg.hwnd != hwnd && !unsafe { IsChild(hwnd, msg.hwnd) }.as_bool()) {
        return false;
    }
    unsafe { TranslateAcceleratorW(hwnd, ctx.accel, msg) != 0 }
}

/// ツリーの「履歴」の件数を変える（変わったときだけ項目の表示名を書き換える）。
pub fn set_history_count(hwnd: HWND, count: usize) {
    let Some(ctx) = (unsafe { ctx_ref(hwnd) }) else {
        return;
    };
    if ctx.history_count.replace(count) == count {
        return;
    }
    let (item, Ok(tree)) = (ctx.history_item.get(), unsafe { GetDlgItem(Some(hwnd), ID_TREE) }) else {
        return;
    };
    if item == 0 {
        return;
    }
    let history = TreeNode { label: HISTORY_LABEL.to_string(), source: Source::History, children: Vec::new() };
    let mut text = wide(tree_label(&history, count));
    let tv = TVITEMW {
        mask: TVIF_HANDLE | TVIF_TEXT,
        hItem: HTREEITEM(item),
        pszText: PWSTR(text.as_mut_ptr()),
        ..Default::default()
    };
    unsafe {
        SendMessageW(tree, TVM_SETITEMW, None, Some(LPARAM(&tv as *const _ as isize)));
    }
}

pub fn is_visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

/// 二重起動したときに、先に起動したインスタンスのウィンドウを探し続ける上限と間隔。
const SHOW_REQUEST_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);
const SHOW_REQUEST_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

/// 二重起動したとき、既存のインスタンスのビューアのウィンドウへ表示要求を送る。
/// 前面化は既存のプロセス側で行うため、このプロセス（ユーザーが起動した前面のプロセス）が
/// 前面化の権利を相手に渡しておく。先に起動した側がまだウィンドウを作っていない（起動の途中）ことが
/// あるので、見つかって投稿できるまで `SHOW_REQUEST_LIMIT` の間やり直す。届けられなければ false。
/// 先に起動した側が終了の途中なら、投稿しても処理されずに消えることがある（残る制限）。
pub fn request_show_existing() -> bool {
    deliver_show_request(
        || unsafe { FindWindowW(CLASS_NAME, None).ok() },
        |hwnd| unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != 0 {
                let _ = AllowSetForegroundWindow(pid);
            }
            PostMessageW(Some(hwnd), WM_APP_SHOW_REQUEST, WPARAM(0), LPARAM(0)).is_ok()
        },
        SHOW_REQUEST_LIMIT,
        SHOW_REQUEST_INTERVAL,
    )
}

/// `find` でウィンドウが見つかり `post` で投稿できるまで、`limit` の間 `interval` ごとにやり直す。投稿できたら true。
fn deliver_show_request(
    mut find: impl FnMut() -> Option<HWND>,
    mut post: impl FnMut(HWND) -> bool,
    limit: std::time::Duration,
    interval: std::time::Duration,
) -> bool {
    let deadline = std::time::Instant::now() + limit;
    loop {
        if let Some(hwnd) = find()
            && post(hwnd)
        {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(interval);
    }
}

/// 一覧の行を差し替える。前に選んでいた項目は UUID で探して選び直す。見つからないときは、
/// `select_first_if_missing` なら先頭を選ぶ。そうでなければ、前に選んでいた項目が消えた
/// （削除・押し出し）なら同じ位置の行（はみ出すなら最後の行）を選び、何も選んでいなかった
/// なら何も選ばない（Delete を続けて押せる）。
/// 差し替え後に選ばれている項目を返す（この間の選択の変化はハンドラへ伝えない）。
pub fn set_rows(hwnd: HWND, rows: Vec<Row>, select_first_if_missing: bool) -> Option<Uuid> {
    let ctx = unsafe { ctx_ref(hwnd) }?;
    let list = unsafe { GetDlgItem(Some(hwnd), ID_LIST) }.ok()?;
    let previous_index = selected_index(list);
    let previous = previous_index.and_then(|i| ctx.view.borrow().rows.get(i).map(|r| r.id));
    let new_index = match previous.and_then(|id| index_of(&rows, id)) {
        Some(i) => Some(i),
        None if rows.is_empty() => None,
        None if select_first_if_missing => Some(0),
        None => previous_index.map(|i| i.min(rows.len() - 1)),
    };
    let selected = new_index.map(|i| rows[i].id);
    let count = rows.len();
    {
        // 一覧から消えた項目のサムネイルは捨てる（GDI オブジェクトを増やし続けないため）。
        // 読み込みを待っているサムネイルも同じく絞る（読み込みスレッドは一覧から消えた行の
        // 依頼を読まずに捨てる）
        let ids: std::collections::HashSet<Uuid> = rows.iter().map(|r| r.id).collect();
        let mut view = ctx.view.borrow_mut();
        view.thumbs.retain(|id, _| ids.contains(id));
        view.rows = rows;
        if let Some(link) = ctx.images.borrow().as_ref() {
            link.with_wanted(|wanted| wanted.retain(|id| ids.contains(id)));
        }
    }
    // 借用はここで手放す。以降のメッセージは WM_DRAWITEM・WM_NOTIFY を返してくる
    ctx.rows_updating.set(true);
    unsafe {
        SendMessageW(list, LVM_SETITEMCOUNT, Some(WPARAM(count)), Some(LPARAM(LVSICF_NOSCROLL as isize)));
        set_item_state(list, -1, 0);
        if let Some(i) = new_index {
            set_item_state(list, i as i32, LVIS_SELECTED.0 | LVIS_FOCUSED.0);
            SendMessageW(list, LVM_ENSUREVISIBLE, Some(WPARAM(i)), Some(LPARAM(0)));
        }
        let _ = InvalidateRect(Some(list), None, true);
    }
    ctx.rows_updating.set(false);
    selected
}

/// プレビューの EDIT の中身を差し替える（`model::preview_text` で整えた文字列を渡す）。
/// 画像を出していたら、画像の子ウィンドウを隠して画像を解放する。
pub fn set_preview_text(hwnd: HWND, text: &str) {
    set_preview(hwnd, text, false);
}

/// プレビューに出すものが無いことを、薄い文字の「（プレビューなし）」で出す。
pub fn set_preview_none(hwnd: HWND) {
    set_preview(hwnd, crate::native::model::NO_PREVIEW, true);
}

fn set_preview(hwnd: HWND, text: &str, none: bool) {
    let Ok(edit) = (unsafe { GetDlgItem(Some(hwnd), ID_PREVIEW) }) else {
        return;
    };
    if let Some(ctx) = unsafe { ctx_ref(hwnd) } {
        // 文字を差し替えると描き直すので、その前に色を決める
        ctx.preview_none.set(none);
        ctx.view.borrow_mut().clear_preview();
        if let Some(link) = ctx.images.borrow().as_ref() {
            link.clear_wanted_preview();
        }
    }
    let wide = wide(text);
    unsafe {
        if let Ok(image) = GetDlgItem(Some(hwnd), ID_IMAGE) {
            let _ = ShowWindow(image, SW_HIDE);
        }
        let _ = ShowWindow(edit, SW_SHOW);
        let _ = SetWindowTextW(edit, PCWSTR(wide.as_ptr()));
    }
}

/// 一覧で選ばれている項目。
pub fn selected_id(hwnd: HWND) -> Option<Uuid> {
    let ctx = unsafe { ctx_ref(hwnd) }?;
    let list = unsafe { GetDlgItem(Some(hwnd), ID_LIST) }.ok()?;
    let index = selected_index(list)?;
    ctx.view.borrow().rows.get(index).map(|r| r.id)
}

/// 一覧に入っている行の ID（テスト用）。
#[cfg(test)]
pub fn row_ids(hwnd: HWND) -> Vec<Uuid> {
    unsafe { ctx_ref(hwnd) }.map(|ctx| ctx.view.borrow().rows.iter().map(|r| r.id).collect()).unwrap_or_default()
}

/// 一覧の行の高さを `Metrics::row_height` にする。一覧（オーナードロー固定）は作成時にしか
/// `WM_MEASUREITEM` を送らないため、その高さの空のイメージリストを小アイコン用に設定して
/// 高さを変える。前のイメージリストはこちらで破棄する（今のものは一覧の破棄時に一覧が破棄する。
/// Microsoft Learn の LVM_SETIMAGELIST の説明による）。
fn set_row_height(hwnd: HWND) {
    let (Some(ctx), Ok(list)) = (unsafe { ctx_ref(hwnd) }, unsafe { GetDlgItem(Some(hwnd), ID_LIST) }) else {
        return;
    };
    let height = ctx.metrics.borrow().row_height;
    unsafe {
        let images = ImageList_Create(1, height, ILC_COLOR32, 0, 0);
        let previous =
            SendMessageW(list, LVM_SETIMAGELIST, Some(WPARAM(LVSIL_SMALL as usize)), Some(LPARAM(images.0 as isize)));
        if previous.0 != 0 {
            let _ = ImageList_Destroy(Some(HIMAGELIST(previous.0)));
        }
    }
}

/// ツリーに今の `Metrics` のアイコンを設定する（前のイメージリストは `Metrics` の Drop が破棄する）。
fn set_tree_images(hwnd: HWND) {
    let (Some(ctx), Ok(tree)) = (unsafe { ctx_ref(hwnd) }, unsafe { GetDlgItem(Some(hwnd), ID_TREE) }) else {
        return;
    };
    let images = ctx.metrics.borrow().tree_images;
    unsafe {
        SendMessageW(tree, TVM_SETIMAGELIST, Some(WPARAM(TVSIL_NORMAL as usize)), Some(LPARAM(images.0)));
    }
}

/// クライアント領域を `logical`（96 DPI 基準の px）にするためのウィンドウの大きさ（`dpi` で換算し、
/// 枠・タイトルバー・1行のメニューバーを足す）。
fn window_size_for_client(logical: (u32, u32), dpi: u32) -> (i32, i32) {
    let scale = |v: u32| dpi::scale_for_dpi(v as i32, dpi);
    let mut rc = RECT { left: 0, top: 0, right: scale(logical.0), bottom: scale(logical.1) };
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut rc, VIEWER_STYLE, true, WINDOW_EX_STYLE::default(), dpi);
    }
    (rc.right - rc.left, rc.bottom - rc.top)
}

/// ウィンドウの左上（物理 px の画面座標）。取れなければ `None`。
fn window_origin(hwnd: HWND) -> Option<(i32, i32)> {
    let mut rc = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rc) }.ok()?;
    Some((rc.left, rc.top))
}

/// ウィンドウを、いちばん重なるモニターの作業領域（タスクバーなどを除いた範囲。タスクバーがどの辺にあっても
/// `rcWork` の4辺で決まる）に収める。起動時に保存した位置へ置いたときと、表示するとき（`show`）に使う。
/// 中に収まっていれば動かさない。
fn fit_to_work_area(hwnd: HWND) {
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() {
        return;
    }
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) }.as_bool() {
        return;
    }
    let (frame_x, frame_bottom) = frame_thickness(unsafe { GetDpiForWindow(hwnd) });
    let (x, y) = fit_into(rc, info.rcWork, frame_x, frame_bottom);
    if (x, y) != (rc.left, rc.top) {
        unsafe {
            let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

/// ウィンドウの枠の太さ（左右の1辺と下。`dpi` の px）。
fn frame_thickness(dpi: u32) -> (i32, i32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut rc, VIEWER_STYLE, false, WINDOW_EX_STYLE::default(), dpi);
    }
    (rc.right.max(0), rc.bottom.max(0))
}

/// `rc` を `work` に収めたときの左上。左右と下は枠の太さ（`frame_x`・`frame_bottom`）まではみ出してよい
/// （画面の端に寄せたウィンドウを、枠の分のはみ出しだけで起動のたびにずらさないため）。上ははみ出させない
/// （タイトルバーをつかめるように）。作業領域より大きい向きは、左・上をそろえる。
fn fit_into(rc: RECT, work: RECT, frame_x: i32, frame_bottom: i32) -> (i32, i32) {
    let (width, height) = (rc.right - rc.left, rc.bottom - rc.top);
    let (left, right) = (work.left - frame_x, work.right + frame_x);
    let (top, bottom) = (work.top, work.bottom + frame_bottom);
    let x = if width >= right - left { left } else { rc.left.clamp(left, right - width) };
    let y = if height >= bottom - top { top } else { rc.top.clamp(top, bottom - height) };
    (x, y)
}

/// px を 96 DPI 基準へ戻す（四捨五入）。
fn unscale(px: i32, dpi: u32) -> u32 {
    let dpi = dpi.max(1) as i64;
    ((px.max(0) as i64 * 96 + dpi / 2) / dpi) as u32
}

/// メニューバー（ツール・ヘルプ）を作る。バーの並びは標準の描画、ドロップダウンの項目は自前で描く
/// （`dpi` で描く）。1つでも足せなければ Err（作りかけのバーは破棄する。欠けたバーをウィンドウに付けない）。
fn create_menu_bar(dpi: u32) -> WinResult<MenuBar> {
    let mut bar = MenuBar::new(dpi)?;
    let tools = bar.add_dropdown(w!("ツール(&T)"))?;
    bar.append_command(tools, CMD_SETTINGS as usize, "設定(&S)...", MF_STRING)?;
    bar.append_separator(tools)?;
    bar.append_command(tools, CMD_CLEAR_HISTORY as usize, "履歴のクリア(&H)...", MF_STRING)?;
    bar.append_command(tools, CMD_CLEAR_CLIPBOARD as usize, "クリップボードのクリア(&C)", MF_STRING)?;
    bar.append_command(tools, CMD_CHECK_DATA as usize, "データのチェック(&D)...", MF_STRING)?;
    bar.append_separator(tools)?;
    bar.append_command(tools, CMD_TOPMOST as usize, "最前面に表示(&T)", MF_STRING)?;
    let help = bar.add_dropdown(w!("ヘルプ(&H)"))?;
    bar.append_command(help, CMD_ABOUT as usize, "バージョン情報(&A)", MF_STRING)?;
    Ok(bar)
}

/// ウィンドウの DPI（`dpi`）でメニューバーを作り直して付け替える（ドロップダウンの項目の大きさはシステムが初めに
/// 測った値を覚えるため、DPI が変わったら作り直す）。メニュー・確認ダイアログの表示中は保留し、閉じた後の
/// 起床（`WM_APP_WAKE`）で行う（表示中のメニューを差し替え・解放しない）。作るか付け替えるのに失敗したら
/// 今のメニューバーを使い続ける。「最前面に表示」のチェックは引き継ぐ。
fn rebuild_menu_bar(hwnd: HWND, ctx: &WindowCtx, dpi: u32) {
    if ctx.menu_open.get() || dialog_active(ctx) {
        ctx.menu_bar_pending.set(true);
        return;
    }
    ctx.menu_bar_pending.set(false);
    let Ok(mut bar) = create_menu_bar(dpi) else {
        return;
    };
    unsafe {
        if ctx.topmost.get() {
            CheckMenuItem(bar.handle(), CMD_TOPMOST as u32, (MF_BYCOMMAND | MF_CHECKED).0);
        }
        // 失敗したら新しいメニューバーは付いていないので、`bar` の破棄で破棄される
        if SetMenu(hwnd, Some(bar.handle())).is_err() {
            return;
        }
    }
    bar.mark_attached();
    let old = ctx.menu_bar.borrow_mut().replace(bar);
    // 外れた古いメニューバーは、ここで破棄する（`SetMenu` は外したメニューを破棄しない）
    drop(old.map(MenuBar::detached));
    unsafe {
        let _ = DrawMenuBar(hwnd);
    }
}

/// キー操作の表（Ctrl+F、Alt+↑、Alt+↓）。作れなければ無効なハンドル（これらのキーが効かないだけ）。
fn create_accelerators() -> HACCEL {
    let table = [
        ACCEL { fVirt: FVIRTKEY | FCONTROL, key: u16::from(b'F'), cmd: CMD_FIND },
        ACCEL { fVirt: FVIRTKEY | FALT, key: VK_UP.0, cmd: CMD_MOVE_UP },
        ACCEL { fVirt: FVIRTKEY | FALT, key: VK_DOWN.0, cmd: CMD_MOVE_DOWN },
    ];
    unsafe { CreateAcceleratorTableW(&table) }.unwrap_or_default()
}

/// 検索欄へフォーカスを移し、入力済みの文字を全部選ぶ（続けて打てば置き換わる）。
fn focus_search(hwnd: HWND) {
    unsafe {
        if let Ok(search) = GetDlgItem(Some(hwnd), ID_SEARCH) {
            let _ = SetFocus(Some(search));
            SendMessageW(search, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
    }
}

/// ウィンドウの DPI が変わったとき（別のモニターへの移動、表示倍率の変更）に、フォント・寸法を
/// 作り直して子コントロールへ反映する。サムネイルとプレビューの画像は大きさが変わるので捨てる
/// （ハンドラの `on_metrics_changed` でプレビューを出し直す）。
fn apply_dpi(hwnd: HWND, ctx: &WindowCtx, dpi: u32) {
    let metrics = Metrics::new(hwnd, dpi);
    let font = metrics.font;
    // 差し替えた古いフォント・ツリーのアイコンは、子コントロールが新しいものへ移ってから解放する
    let old = ctx.metrics.replace(metrics);
    unsafe {
        for id in [ID_TREE, ID_SEARCH, ID_LIST, ID_PREVIEW] {
            if let Ok(child) = GetDlgItem(Some(hwnd), id) {
                SendMessageW(child, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            }
        }
    }
    set_tree_images(hwnd);
    set_window_icons(hwnd);
    drop(old);
    set_row_height(hwnd);
    // サムネイルは前の DPI の大きさなので、設定によらず捨てる
    release_images(ctx, false);
    layout(hwnd);
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
}

/// 一覧へキーボードのフォーカスを移す（表示したときの初期位置）。
pub fn focus_list(hwnd: HWND) {
    unsafe {
        if let Ok(list) = GetDlgItem(Some(hwnd), ID_LIST) {
            let _ = SetFocus(Some(list));
        }
    }
}

/// ツリーを作り直し、`selected` の項目を選ぶ。作り直しの間の選択の変化はハンドラへ伝えない。
/// 名前の編集中（`TreeEdit::is_active`）は作り直さず、構成と `selected` を保留する（最後のものだけ。
/// 編集の後始末 `complete_edit` が作り直す）。
pub fn set_tree(hwnd: HWND, nodes: &[TreeNode], selected: Source) {
    let Some(ctx) = (unsafe { ctx_ref(hwnd) }) else {
        return;
    };
    let Ok(tree) = (unsafe { GetDlgItem(Some(hwnd), ID_TREE) }) else {
        return;
    };
    if ctx.edit.is_active() {
        *ctx.edit.pending_tree.borrow_mut() = Some((nodes.to_vec(), selected));
        return;
    }
    ctx.tree_rebuilding.set(true);
    rebuild_tree_now(ctx, tree, nodes, selected);
    ctx.tree_rebuilding.set(false);
}

/// ツリーを作り直して `selected` の項目を選ぶ（保留を見ない）。選択の通知を止めるフラグ（`tree_rebuilding`）は
/// 呼び出し側が立てて下ろす（編集の後始末は、後始末の初めから終わりまで立てておくため）。
fn rebuild_tree_now(ctx: &WindowCtx, tree: HWND, nodes: &[TreeNode], selected: Source) {
    // 表示対象の表は先に作って差し替える（挿入中に通知が来ても借用と衝突しない）
    let mut tokens = Vec::new();
    collect_tokens(nodes, &mut tokens);
    ctx.view.borrow_mut().tree_tokens = tokens;

    ctx.history_item.set(0);
    let mut insert = TreeInsert {
        tree,
        next_token: 0,
        selected,
        to_select: None,
        hilite: ctx.tree_hilite.get(),
        to_hilite: None,
        history_count: ctx.history_count.get(),
        history_item: None,
    };
    unsafe {
        SendMessageW(tree, TVM_DELETEITEM, Some(WPARAM(0)), Some(LPARAM(TVI_ROOT.0)));
        insert_tree_nodes(&mut insert, TVI_ROOT, nodes);
        if let Some(item) = insert.to_select {
            select_tree_item(tree, TVGN_CARET, item);
        }
        if let Some(item) = insert.to_hilite {
            select_tree_item(tree, TVGN_DROPHILITE, item);
        }
    }
    ctx.history_item.set(insert.history_item.map_or(0, |item| item.0));
}

/// ツリーの `from` から `flag`（`TVGN_*`）で辿った項目（無ければ 0）。`TVGN_ROOT`・`TVGN_CARET` では `from` を使わない。
unsafe fn tree_next_item(tree: HWND, flag: u32, from: HTREEITEM) -> HTREEITEM {
    HTREEITEM(unsafe { SendMessageW(tree, TVM_GETNEXTITEM, Some(WPARAM(flag as usize)), Some(LPARAM(from.0))).0 })
}

/// ツリーの `item` を選ぶ（`flag` が `TVGN_CARET`）・強調する（`TVGN_DROPHILITE`。0 なら強調を外す）。
unsafe fn select_tree_item(tree: HWND, flag: u32, item: HTREEITEM) {
    unsafe {
        SendMessageW(tree, TVM_SELECTITEM, Some(WPARAM(flag as usize)), Some(LPARAM(item.0)));
    }
}

/// ツリーの `parent` の子の末尾に項目を挿入し、その項目を返す（失敗したら 0）。
unsafe fn insert_tree_item(tree: HWND, parent: HTREEITEM, text: &str, image: i32, lparam: usize) -> HTREEITEM {
    let mut text = wide(text);
    let insert = TVINSERTSTRUCTW {
        hParent: parent,
        hInsertAfter: TVI_LAST,
        Anonymous: TVINSERTSTRUCTW_0 {
            item: TVITEMW {
                mask: TVIF_TEXT | TVIF_PARAM | TVIF_IMAGE | TVIF_SELECTEDIMAGE,
                pszText: PWSTR(text.as_mut_ptr()),
                iImage: image,
                iSelectedImage: image,
                lParam: LPARAM(lparam as isize),
                ..Default::default()
            },
        },
    };
    HTREEITEM(unsafe { SendMessageW(tree, TVM_INSERTITEMW, None, Some(LPARAM(&insert as *const _ as isize))).0 })
}

/// ツリーの `source` の項目（今のツリーを深さ優先で探す）。
unsafe fn find_tree_item(ctx: &WindowCtx, tree: HWND, source: Source) -> Option<HTREEITEM> {
    unsafe fn walk(ctx: &WindowCtx, tree: HWND, first: HTREEITEM, source: Source) -> Option<HTREEITEM> {
        let mut item = first;
        while item.0 != 0 {
            if unsafe { tree_item_source(ctx, tree, item) } == Some(source) {
                return Some(item);
            }
            if let Some(found) = unsafe { walk(ctx, tree, tree_next_item(tree, TVGN_CHILD, item), source) } {
                return Some(found);
            }
            item = unsafe { tree_next_item(tree, TVGN_NEXT, item) };
        }
        None
    }
    let root = unsafe { tree_next_item(tree, TVGN_ROOT, HTREEITEM(0)) };
    unsafe { walk(ctx, tree, root, source) }
}

/// 選んでいる項目の表示元。
unsafe fn selected_tree_source(ctx: &WindowCtx, tree: HWND) -> Option<Source> {
    let item = unsafe { tree_next_item(tree, TVGN_CARET, HTREEITEM(0)) };
    if item.0 == 0 { None } else { unsafe { tree_item_source(ctx, tree, item) } }
}

/// 失敗の通知を出してはいけない間か（メニュー・確認ダイアログの表示中、ツリーの名前の編集中。編集中に
/// 出すとフォーカスが外れて編集が確定するため。編集はモーダルではないので `modal_is_open` とは分ける）。
pub fn notice_blocked(hwnd: HWND) -> bool {
    modal_is_open(hwnd) || unsafe { ctx_ref(hwnd) }.is_some_and(|ctx| ctx.edit.is_active())
}

fn collect_tokens(nodes: &[TreeNode], out: &mut Vec<Source>) {
    for node in nodes {
        out.push(node.source);
        collect_tokens(&node.children, out);
    }
}

/// ツリーへ挿入している間の状態（`insert_tree_nodes`）。
struct TreeInsert {
    tree: HWND,
    /// 次の項目の lParam（`collect_tokens` の順の添字）
    next_token: usize,
    selected: Source,
    /// `selected` の項目（挿入後に選ぶ）
    to_select: Option<HTREEITEM>,
    /// 右クリックメニューの間だけ強調している表示対象と、その新しい項目（挿入後に強調し直す）
    hilite: Option<Source>,
    to_hilite: Option<HTREEITEM>,
    /// 「履歴」に添える件数と、「履歴」の項目（件数の表示を後から書き換える）
    history_count: usize,
    history_item: Option<HTREEITEM>,
}

/// `collect_tokens` と同じ順（深さ優先）で挿入し、lParam にその順の添字を置く。
unsafe fn insert_tree_nodes(state: &mut TreeInsert, parent: HTREEITEM, nodes: &[TreeNode]) {
    for node in nodes {
        let text = tree_label(node, state.history_count);
        let item = unsafe { insert_tree_item(state.tree, parent, &text, tree_image(node.source), state.next_token) };
        state.next_token += 1;
        if node.source == state.selected {
            state.to_select = Some(item);
        }
        if Some(node.source) == state.hilite {
            state.to_hilite = Some(item);
        }
        if node.source == Source::History {
            state.history_item = Some(item);
        }
        unsafe {
            insert_tree_nodes(state, item, &node.children);
            SendMessageW(state.tree, TVM_EXPAND, Some(WPARAM(TVE_EXPAND.0 as usize)), Some(LPARAM(item.0)));
        }
    }
}

fn selected_index(list: HWND) -> Option<usize> {
    let i = unsafe {
        SendMessageW(list, LVM_GETNEXTITEM, Some(WPARAM(usize::MAX)), Some(LPARAM(LVNI_SELECTED as isize))).0
    };
    (i >= 0).then_some(i as usize)
}

/// 一覧の `index` の行全体の矩形（一覧のクライアント座標）。
fn list_item_rect(list: HWND, index: usize) -> RECT {
    let mut rc = RECT { left: LVIR_BOUNDS as i32, ..Default::default() };
    unsafe {
        SendMessageW(list, LVM_GETITEMRECT, Some(WPARAM(index)), Some(LPARAM(&mut rc as *mut _ as isize)));
    }
    rc
}

/// `index` = -1 は全項目。
unsafe fn set_item_state(list: HWND, index: i32, state: u32) {
    let item = LVITEMW {
        stateMask: LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0),
        state: LIST_VIEW_ITEM_STATE_FLAGS(state),
        ..Default::default()
    };
    unsafe {
        SendMessageW(
            list,
            LVM_SETITEMSTATE,
            Some(WPARAM(index as isize as usize)),
            Some(LPARAM(&item as *const _ as isize)),
        );
    }
}

fn init_common_controls() {
    let icc = INITCOMMONCONTROLSEX {
        dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_LISTVIEW_CLASSES | ICC_TREEVIEW_CLASSES,
    };
    unsafe {
        let _ = InitCommonControlsEx(&icc);
    }
}

fn register_class() -> WinResult<()> {
    unsafe {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: GetModuleHandleW(None)?.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            // 見えるのは子コントロールの間の境目のすき間だけ（境目が分かるよう、ウィンドウの地の色にする）
            hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as usize as *mut _),
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        // テストなどで2回目以降に呼ばれたときは登録済みでよい
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(windows::core::Error::from_thread());
        }
        let image = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(image_wndproc),
            hInstance: GetModuleHandleW(None)?.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: IMAGE_CLASS_NAME,
            ..Default::default()
        };
        if RegisterClassW(&image) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(windows::core::Error::from_thread());
        }
    }
    Ok(())
}

/// `dpi` に合わせたシステムの UI フォント（メッセージ用）と、その太字。取れなければ既定の
/// GUI フォント（3つ目が true。解放しない）。
fn create_fonts(dpi: u32) -> (HFONT, HFONT, bool) {
    unsafe {
        let Some(ncm) = dpi::nonclient_metrics(dpi) else {
            let f = HFONT(GetStockObject(DEFAULT_GUI_FONT).0);
            return (f, f, true);
        };
        let normal = CreateFontIndirectW(&ncm.lfMessageFont);
        let mut bold = ncm.lfMessageFont;
        bold.lfWeight = FW_BOLD.0 as i32;
        (normal, CreateFontIndirectW(&bold), false)
    }
}

fn create_icons() -> [HICON; 5] {
    [icons::TEXT, icons::IMAGE, icons::FILE, icons::OTHER, icons::FOLDER]
        .map(|rgba| crate::tray::icon_from_rgba(rgba, ICON_SIZE).unwrap_or_default())
}

/// 1行の EDIT（検索欄）の高さ: 文字の高さに枠と内側の余白を足す。
fn search_height(hwnd: HWND, font: HFONT, pad: i32) -> i32 {
    unsafe {
        let hdc = GetDC(Some(hwnd));
        let mut tm = TEXTMETRICW::default();
        let old = SelectObject(hdc, font.into());
        let _ = GetTextMetricsW(hdc, &mut tm);
        SelectObject(hdc, old);
        ReleaseDC(Some(hwnd), hdc);
        tm.tmHeight + 2 * pad + 2
    }
}

/// 行の高さ: 2行分の文字（太字1行 + 通常1行）とアイコンの大きい方に、上下の余白を足す。
fn row_height(hwnd: HWND, font: HFONT, bold_font: HFONT, icon_size: i32, pad: i32) -> i32 {
    unsafe {
        let hdc = GetDC(Some(hwnd));
        let mut tm = TEXTMETRICW::default();
        let old = SelectObject(hdc, bold_font.into());
        let _ = GetTextMetricsW(hdc, &mut tm);
        let bold_h = tm.tmHeight;
        SelectObject(hdc, font.into());
        let _ = GetTextMetricsW(hdc, &mut tm);
        let normal_h = tm.tmHeight;
        SelectObject(hdc, old);
        ReleaseDC(Some(hwnd), hdc);
        (bold_h + normal_h + pad).max(icon_size) + 2 * pad
    }
}

fn create_children(parent: HWND, font: HFONT) -> WinResult<()> {
    let child = |ex: WINDOW_EX_STYLE, class: PCWSTR, style: WINDOW_STYLE, id: i32| -> WinResult<HWND> {
        let hwnd = unsafe {
            CreateWindowExW(
                ex,
                class,
                None,
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
                0,
                0,
                0,
                0,
                Some(parent),
                Some(HMENU(id as usize as *mut _)),
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?
        };
        unsafe {
            SendMessageW(hwnd, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(0)));
        }
        Ok(hwnd)
    };
    // Tab での移動順は作った順（ツリー → 検索欄 → 一覧 → プレビュー）
    let tree = child(
        WS_EX_CLIENTEDGE,
        WC_TREEVIEWW,
        // TVS_EDITLABELS はフォルダの名前の編集。編集を始めてよいのは begin_edit からだけで、
        // 文字のクリックで始まる編集は TVN_BEGINLABELEDIT で断る
        WINDOW_STYLE(TVS_HASLINES | TVS_HASBUTTONS | TVS_LINESATROOT | TVS_SHOWSELALWAYS | TVS_EDITLABELS),
        ID_TREE,
    )?;
    unsafe {
        let _ = SetWindowSubclass(tree, Some(tree_subclass_proc), TREE_SUBCLASS_ID, 0);
    }
    let search = child(WS_EX_CLIENTEDGE, w!("EDIT"), WINDOW_STYLE(ES_AUTOHSCROLL as u32), ID_SEARCH)?;
    unsafe {
        // 空のときに薄く出す案内（Common Controls v6 の機能）
        SendMessageW(
            search,
            EM_SETCUEBANNER,
            Some(WPARAM(0)),
            Some(LPARAM(w!("検索（名前とテキスト）").as_ptr() as isize)),
        );
    }
    // 複数選択は実装していないが、将来の複数選択と衝突させないため LVS_SINGLESEL は
    // 付けない。選択は先頭の1件として扱う
    let list = child(
        WS_EX_CLIENTEDGE,
        WC_LISTVIEWW,
        WINDOW_STYLE(LVS_REPORT | LVS_OWNERDATA | LVS_OWNERDRAWFIXED | LVS_SHOWSELALWAYS | LVS_NOCOLUMNHEADER),
        ID_LIST,
    )?;
    // レポート表示は列が無いと何も描かないため、全幅の1列を置く（幅は layout で合わせる）
    let column = LVCOLUMNW { mask: LVCF_WIDTH, cx: 100, ..Default::default() };
    unsafe {
        SendMessageW(list, LVM_INSERTCOLUMNW, Some(WPARAM(0)), Some(LPARAM(&column as *const _ as isize)));
    }
    let preview = child(
        WS_EX_CLIENTEDGE,
        w!("EDIT"),
        WS_VSCROLL | WINDOW_STYLE((ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32),
        ID_PREVIEW,
    )?;
    unsafe {
        let _ = SetWindowSubclass(preview, Some(preview_subclass_proc), PREVIEW_SUBCLASS_ID, 0);
        // 画像のプレビューは、画像の行を選んだときだけ EDIT の代わりに出す（初めは隠しておく）。
        // Tab での移動の対象にはしない
        CreateWindowExW(
            WS_EX_CLIENTEDGE,
            IMAGE_CLASS_NAME,
            None,
            WS_CHILD,
            0,
            0,
            0,
            0,
            Some(parent),
            Some(HMENU(ID_IMAGE as usize as *mut _)),
            Some(GetModuleHandleW(None)?.into()),
            None,
        )?;
    }
    Ok(())
}

const PREVIEW_SUBCLASS_ID: usize = 1;

/// プレビュー（複数行の EDIT）のサブクラス。複数行の EDIT は `WM_GETDLGCODE` で
/// `DLGC_WANTALLKEYS` を返し、Tab も自分で受け取るため、`IsDialogMessageW` による Tab での
/// 移動がプレビューで止まる。読み取り専用で Tab・Enter・Esc を
/// 使わないので、それらを求めないと答えさせる。
unsafe extern "system" fn preview_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _ref: usize,
) -> LRESULT {
    unsafe {
        match msg {
            WM_GETDLGCODE => {
                let code = DefSubclassProc(hwnd, msg, wparam, lparam).0 as u32;
                LRESULT((code & !(DLGC_WANTALLKEYS | DLGC_WANTTAB)) as isize)
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(preview_subclass_proc), PREVIEW_SUBCLASS_ID);
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }
}

const TREE_SUBCLASS_ID: usize = 2;

/// ツリーのサブクラス。マウスの右ボタンはツリーの既定の処理へ渡さず、ここで扱う:
/// 押したらマウスを捕まえて押した項目（`TVHT_ONITEM` の項目）の表示元を覚え、離したら、押したのと
/// 同じ表示元の項目の上のときだけ、その位置の `WM_CONTEXTMENU` を親へ送る（`show_tree_menu`。メニューが
/// 無い項目なら出ない）。ほかの場所で離したら何もしない。
///
/// 既定の処理に任せない理由: 既定の処理は押した項目を一時的に強調し、メニューが出ないとすぐ戻す（一瞬フォーカスが
/// 移ったように見える）。また、押したまま動かすと右ドラッグとみなして追跡をやめるため、一覧の上で離すと一覧の
/// 右クリックメニューが出る。キーボード（Shift+F10・アプリケーションキー）の
/// `WM_CONTEXTMENU` は今までどおり既定の処理から来る。
unsafe extern "system" fn tree_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _ref: usize,
) -> LRESULT {
    unsafe {
        let ctx = || GetParent(hwnd).ok().and_then(|parent| ctx_ref(parent));
        match msg {
            // クラスが CS_DBLCLKS を持つと、素早い2回目の押下は WM_RBUTTONDBLCLK で届くので同じく扱う
            WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => {
                // 名前の編集中は何もしない（フォーカスが移らず編集が続く。押下を覚えないので、離す操作も
                // 下で捨てられる）
                if let Some(ctx) = ctx().filter(|ctx| !ctx.edit.is_active()) {
                    let (x, y) = mouse_point(lparam);
                    // 項目はハンドルではなく表示元で覚える（押している間にツリーが作り直されても、同じ項目で
                    // 離せばメニューが出て、使い回されたハンドルの別の項目と取り違えない）
                    ctx.tree_rpress.set(Some(tree_source_at_point(ctx, hwnd, POINT { x, y })));
                    // 押したままツリーの外で離しても、離す操作がここへ届くようにする（離したら外す）
                    SetCapture(hwnd);
                }
                LRESULT(0)
            }
            // 押下を覚えていない離す操作（ほかのコントロールで押して、ここで離した）も既定の処理へ渡さない
            // （渡すと既定の処理が離した位置で WM_CONTEXTMENU を出す）
            WM_RBUTTONUP => {
                if let Some(ctx) = ctx() {
                    // フラグを先に下ろす（外すと WM_CAPTURECHANGED が来る）
                    let pressed = ctx.tree_rpress.take();
                    if GetCapture() == hwnd {
                        let _ = ReleaseCapture();
                    }
                    let (x, y) = mouse_point(lparam);
                    let released = tree_source_at_point(ctx, hwnd, POINT { x, y });
                    if pressed.is_some_and(|source| source.is_some() && source == released) {
                        let mut screen = POINT { x, y };
                        let _ = ClientToScreen(hwnd, &mut screen);
                        let at = point_lparam(screen.x, screen.y);
                        if let Ok(parent) = GetParent(hwnd) {
                            SendMessageW(parent, WM_CONTEXTMENU, Some(WPARAM(hwnd.0 as usize)), Some(at));
                        }
                    }
                }
                LRESULT(0)
            }
            // 離す前に捕まえたマウスを失った（Alt+Tab・別のウィンドウがキャプチャした など）: 押下は終わったものとする
            WM_CAPTURECHANGED => {
                if let Some(ctx) = ctx() {
                    ctx.tree_rpress.set(None);
                }
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(tree_subclass_proc), TREE_SUBCLASS_ID);
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }
}

/// ツリーの `point`（クライアント座標）にある項目（文字・アイコンの上）の表示元。無ければ None。
unsafe fn tree_source_at_point(ctx: &WindowCtx, tree: HWND, point: POINT) -> Option<Source> {
    let item = unsafe { tree_item_at_point(tree, point) };
    if item.0 == 0 { None } else { unsafe { tree_item_source(ctx, tree, item) } }
}

/// ツリーの `point`（クライアント座標）にある項目（文字・アイコンの上。`TVHT_ONITEM`）。無ければ 0。
unsafe fn tree_item_at_point(tree: HWND, point: POINT) -> HTREEITEM {
    let mut hit = TVHITTESTINFO { pt: point, ..Default::default() };
    let item = HTREEITEM(unsafe { SendMessageW(tree, TVM_HITTEST, None, Some(LPARAM(&mut hit as *mut _ as isize))).0 });
    if item.0 == 0 || (hit.flags.0 & TVHT_ONITEM.0) == 0 { HTREEITEM(0) } else { item }
}

/// 文字列を描く。空なら何もしない（空の `Vec` の指す先は中身のないポインタで、長さ 0 のまま
/// `DrawTextW` に渡すと、`DT_END_ELLIPSIS` などの処理で読みに行って落ちる。先頭が改行のテキストは
/// タイトルが空になる）。
unsafe fn draw_text(hdc: HDC, text: &str, rc: &mut RECT, flags: DRAW_TEXT_FORMAT) {
    if text.is_empty() {
        return;
    }
    let mut buf: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        DrawTextW(hdc, &mut buf, rc, flags);
    }
}

/// 一覧の1行を描く: 左に種別アイコン、右に太字のタイトルと、経過時間・形式の行。
/// サムネイルがあればそれを、なければ種別アイコンを描く。サムネイルがまだ無い画像の行は、
/// 描き終えて借用を手放してから読み込みを頼む。
unsafe fn draw_row(ctx: &WindowCtx, dis: &DRAWITEMSTRUCT) {
    let request = unsafe { draw_row_contents(ctx, dis) };
    if let Some((id, thumb)) = request {
        ctx.view.borrow_mut().thumbs.insert(id, None);
        if let Some(link) = ctx.images.borrow().as_ref() {
            link.with_wanted(|wanted| {
                wanted.insert(id);
            });
        }
        let size = ctx.metrics.borrow().icon_size as u32;
        ctx.request_image(id, Purpose::ListThumb, ImageSource::Thumb(thumb), size, size);
    }
}

/// 行を描き、読み込みを頼むべきサムネイル（項目とファイル名）があれば返す。
unsafe fn draw_row_contents(ctx: &WindowCtx, dis: &DRAWITEMSTRUCT) -> Option<(Uuid, String)> {
    let view = ctx.view.borrow();
    let m = ctx.metrics.borrow();
    let (icon, pad) = (m.icon_size, m.pad);
    let row = view.rows.get(dis.itemID as usize)?;
    // 行のドラッグの落とす先: フォルダの中なら選んだ行と同じ色で強調し、行の間なら境に線を引く（最後の行の下は
    // その行の下端）
    let mark = ctx.row_drag.get().and_then(|drag| drag.mark);
    let selected = dis.itemState.0 & ODS_SELECTED.0 != 0 || mark == Some(DropMark::Into(row.id));
    let insert_line = match mark {
        Some(DropMark::Before(Some(id))) => id == row.id,
        Some(DropMark::Before(None)) => dis.itemID as usize + 1 == view.rows.len(),
        _ => false,
    };
    let rc = dis.rcItem;
    let hdc = dis.hDC;
    let icon_left = rc.left + pad;
    let icon_top = rc.top + (rc.bottom - rc.top - icon) / 2;
    let mut request = None;
    unsafe {
        let bg = if selected { COLOR_HIGHLIGHT } else { COLOR_WINDOW };
        FillRect(hdc, &rc, GetSysColorBrush(bg));
        match (row.thumb.as_ref(), view.thumbs.get(&row.id)) {
            (Some(_), Some(Some(bmp))) => {
                // サムネイルは長辺 icon に収めてあるので、アイコンの枠の中央に原寸で描く
                let x = icon_left + (icon - bmp.width) / 2;
                let y = icon_top + (icon - bmp.height) / 2;
                bmp.draw(hdc, x, y, bmp.width, bmp.height);
            }
            (thumb, state) => {
                // 種別アイコンは 32px の素材を DPI に合わせた大きさへ伸縮して描く
                let _ = DrawIconEx(hdc, icon_left, icon_top, ctx.row_icon(row), icon, icon, 0, None, DI_NORMAL);
                if let (Some(name), None) = (thumb, state) {
                    request = Some((row.id, name.clone()));
                }
            }
        }
        SetBkMode(hdc, TRANSPARENT);
        let text_left = rc.left + pad * 2 + icon;
        let mid = (rc.top + rc.bottom) / 2;
        let flags = DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | DT_VCENTER;

        let old = SelectObject(hdc, m.bold_font.into());
        SetTextColor(hdc, COLORREF(GetSysColor(if selected { COLOR_HIGHLIGHTTEXT } else { COLOR_WINDOWTEXT })));
        let mut title_rc = RECT { left: text_left, top: rc.top + pad, right: rc.right - pad, bottom: mid };
        draw_text(hdc, &row.label, &mut title_rc, flags);

        SelectObject(hdc, m.font.into());
        SetTextColor(hdc, COLORREF(GetSysColor(if selected { COLOR_HIGHLIGHTTEXT } else { COLOR_GRAYTEXT })));
        let mut detail_rc = RECT { left: text_left, top: mid, right: rc.right - pad, bottom: rc.bottom - pad };
        draw_text(hdc, &row.detail(crate::native::model::unix_now()), &mut detail_rc, flags);
        SelectObject(hdc, old);
        if insert_line {
            let thick = dpi::scale_for_dpi(2, GetDpiForWindow(dis.hwndItem)).max(1);
            let top = if matches!(mark, Some(DropMark::Before(None))) { rc.bottom - thick } else { rc.top };
            let line = RECT { left: rc.left, top, right: rc.right, bottom: top + thick };
            FillRect(hdc, &line, GetSysColorBrush(COLOR_WINDOWTEXT));
        }
    }
    request
}

/// 読み込みスレッドから届いた画像を受け取る。世代が違うもの、一覧にもう無い項目の
/// サムネイル、待っていないプレビューは捨てる。
unsafe fn receive_images(hwnd: HWND, ctx: &WindowCtx) {
    let results: Vec<LoadedImage> =
        ctx.images.borrow().as_ref().map(|link| link.results.try_iter().collect()).unwrap_or_default();
    // 届いたサムネイルは、もう待っていない。ただし今の世代の結果だけ（隠す前の古い世代の結果で、表示し直した後の
    // 同じ項目の新しい依頼まで外すと、読み込みスレッドがその依頼を捨て、行が種別アイコンのままになる）
    let generation = ctx.view.borrow().generation;
    if let Some(link) = ctx.images.borrow().as_ref() {
        link.with_wanted(|wanted| {
            for image in results.iter().filter(|i| i.purpose == Purpose::ListThumb && i.generation == generation) {
                wanted.remove(&image.id);
            }
        });
    }
    let mut redraw = Vec::new();
    let mut preview_changed = false;
    // 大きすぎて展開しなかったプレビューの画像（借用を手放してから、省略の注記に切り替える）
    let mut preview_too_large = None;
    // 読めなかったプレビューの画像（借用を手放してから、「（プレビューなし）」に切り替える）
    let mut preview_unreadable = false;
    // 今欲しいプレビューの依頼の番号（0 は無し）。同じ項目を選び直したとき・DPI が変わったとき・読み直す
    // ときは同じ項目への依頼が重なるので、項目の ID だけでなく番号でも照合し、古い依頼の結果を捨てる
    let wanted_ticket = ctx.images.borrow().as_ref().map_or(0, |link| link.wanted_preview.load(Ordering::SeqCst));
    {
        let mut view = ctx.view.borrow_mut();
        for image in results {
            if image.generation != view.generation {
                continue;
            }
            match (image.purpose, image.content) {
                (Purpose::ListThumb, ImageContent::Pixels { width, height, bgra, .. }) => {
                    let index = index_of(&view.rows, image.id);
                    if let (Some(slot @ None), Some(i)) = (view.thumbs.get_mut(&image.id), index) {
                        *slot = Bitmap::from_bgra(width, height, &bgra);
                        redraw.push(i);
                    }
                }
                // サムネイル（長辺128px）が上限を超えることはなく、読めないときは結果が来ない。
                // 来ても種別アイコンのままにする
                (Purpose::ListThumb, ImageContent::TooLarge { .. } | ImageContent::Unreadable) => {}
                (Purpose::Preview, content)
                    if view.preview_wanted == Some(image.id)
                        && wanted_ticket != 0
                        && image.preview_ticket == wanted_ticket =>
                {
                    match content {
                        ImageContent::Pixels { width, height, bgra, source_width, source_height } => {
                            view.preview_image = Bitmap::from_bgra(width, height, &bgra);
                            view.preview_source_size = Some((source_width, source_height));
                            preview_changed = true;
                        }
                        ImageContent::TooLarge { width, height } => preview_too_large = Some((width, height)),
                        ImageContent::Unreadable => preview_unreadable = true,
                    }
                }
                (Purpose::Preview, _) => {}
            }
        }
    }
    if let Some((width, height)) = preview_too_large {
        set_preview_text(hwnd, &crate::native::model::image_too_large_note(width, height));
    } else if preview_unreadable {
        set_preview_none(hwnd);
    }
    // 借用を手放してから描き直しを頼む
    unsafe {
        if let Ok(list) = GetDlgItem(Some(hwnd), ID_LIST) {
            for i in redraw {
                SendMessageW(list, LVM_REDRAWITEMS, Some(WPARAM(i)), Some(LPARAM(i as isize)));
            }
        }
        if preview_changed {
            if let Ok(image) = GetDlgItem(Some(hwnd), ID_IMAGE) {
                let _ = InvalidateRect(Some(image), None, true);
            }
            // 頼んだ後に欄が広がっていたら、届いたものは小さい。読み直すかを確かめる
            schedule_preview_refit(hwnd);
        }
    }
}

/// プレビューの画像を読み直すかの確かめを、少し待ってから行う（待つ間にもう一度呼ばれたら、そこから
/// 待ち直す）。画像を出していなければ何もしない。
fn schedule_preview_refit(hwnd: HWND) {
    let Some(ctx) = (unsafe { ctx_ref(hwnd) }) else {
        return;
    };
    if ctx.view.borrow().preview_source.is_some() {
        unsafe { SetTimer(Some(hwnd), PREVIEW_REFIT_TIMER_ID, PREVIEW_REFIT_DELAY_MS, None) };
    }
}

/// 今のプレビュー欄に収まる大きさが、出している画像より大きければ、同じ読み込み元を今の欄の大きさで
/// 読み直す（届くまでは今の画像を出したまま）。元の大きさより大きくはしない（`fit_size`）。
fn refit_preview(hwnd: HWND, ctx: &WindowCtx) {
    let (id, source, (source_w, source_h), (shown_w, shown_h)) = {
        let view = ctx.view.borrow();
        match (view.preview_wanted, &view.preview_source, view.preview_source_size, &view.preview_image) {
            (Some(id), Some(source), Some(size), Some(bmp)) => {
                (id, source.clone(), size, (bmp.width as u32, bmp.height as u32))
            }
            _ => return,
        }
    };
    let Ok(image) = (unsafe { GetDlgItem(Some(hwnd), ID_IMAGE) }) else {
        return;
    };
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(image, &mut rc);
    }
    let (area_w, area_h) = (rc.right.max(1) as u32, rc.bottom.max(1) as u32);
    let (fit_w, fit_h) = crate::native::images::fit_size(source_w, source_h, area_w, area_h);
    if fit_w > shown_w || fit_h > shown_h {
        ctx.request_image(id, Purpose::Preview, source, area_w, area_h);
    }
}

/// 隠したとき・DPI が変わったときの後片付け: 世代を進め（読み込み中の結果を捨てる）、サムネイルとプレビューの
/// 画像を解放する。`keep_thumbs` なら、読み終えたサムネイルは残し、読み込みを待っているものだけを捨てる
/// （待っている項目の None を残すと、表示し直したときに読み込みを頼み直さず、種別アイコンのままになる）。
fn release_images(ctx: &WindowCtx, keep_thumbs: bool) {
    let mut view = ctx.view.borrow_mut();
    view.generation += 1;
    if keep_thumbs {
        view.thumbs.retain(|_, bitmap| bitmap.is_some());
    } else {
        view.thumbs.clear();
    }
    view.clear_preview();
    if let Some(link) = ctx.images.borrow().as_ref() {
        link.with_wanted(|wanted| wanted.clear());
        link.clear_wanted_preview();
    }
}

/// プレビューの画像の子ウィンドウ。画像は親ウィンドウのコンテキスト（`ViewState::preview_image`）にあり、
/// 子ウィンドウより大きければ縦横比を保って縮めて、中央に描く。
unsafe extern "system" fn image_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                FillRect(hdc, &rc, GetSysColorBrush(COLOR_WINDOW));
                if let Some(ctx) = GetParent(hwnd).ok().and_then(|p| ctx_ref(p)) {
                    let view = ctx.view.borrow();
                    if let Some(bmp) = &view.preview_image {
                        let (w, h) = crate::native::images::fit_size(
                            bmp.width as u32,
                            bmp.height as u32,
                            rc.right.max(1) as u32,
                            rc.bottom.max(1) as u32,
                        );
                        let (w, h) = (w as i32, h as i32);
                        bmp.draw(hdc, (rc.right - w) / 2, (rc.bottom - h) / 2, w, h);
                    }
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// 一覧の選択が変わったことを、ハンドラへ伝える予約をする。1回のクリックや範囲選択でも
/// 通知は「全部の選択を外す」「選ぶ」など複数届くため、その場では伝えず、自分宛てに
/// `WM_APP_SELECTION` を1回だけ送っておき、それを処理するときに選択を数え直して1回だけ伝える
/// （`deliver_selection`）。
fn report_selection(hwnd: HWND, ctx: &WindowCtx) {
    if ctx.rows_updating.get() || ctx.selection_posted.replace(true) {
        return;
    }
    unsafe {
        if PostMessageW(Some(hwnd), WM_APP_SELECTION, WPARAM(0), LPARAM(0)).is_err() {
            ctx.selection_posted.set(false);
        }
    }
}

/// 予約した選択の変化を、今の選択（先頭の選択項目）で1回だけハンドラへ伝える。
fn deliver_selection(hwnd: HWND, ctx: &WindowCtx) {
    ctx.selection_posted.set(false);
    let id = unsafe { GetDlgItem(Some(hwnd), ID_LIST) }
        .ok()
        .and_then(selected_index)
        .and_then(|i| ctx.view.borrow().rows.get(i).map(|r| r.id));
    let handler = Rc::clone(&ctx.handler);
    handler.on_selection_changed(hwnd, id);
}

/// 一覧で選ばれている先頭の行（複数選んでいるときも先頭だけ）。
fn selected_row(hwnd: HWND, ctx: &WindowCtx) -> Option<RowTarget> {
    let list = unsafe { GetDlgItem(Some(hwnd), ID_LIST) }.ok()?;
    let index = selected_index(list)?;
    ctx.view.borrow().rows.get(index).map(Row::target)
}

/// 一覧にキーボードのフォーカスがあるか。
fn list_has_focus(hwnd: HWND) -> bool {
    unsafe { GetDlgItem(Some(hwnd), ID_LIST) }.is_ok_and(|list| unsafe { GetFocus() } == list)
}

/// 行のドラッグ中か（右ボタンでの取り消しの後、右ボタンを離すのを待つ間を含む）。ドラッグ中もキー入力は一覧・
/// ツリーに届くが、この間はキー操作で行を送る・開く・消す・名前を変える・並べ替えることをしない（ドラッグと
/// 並行して変えると、取り消しても変更が残り、落とす先の表示ともずれるため）。
fn row_drag_active(ctx: &WindowCtx) -> bool {
    ctx.row_drag.get().is_some() || ctx.row_drag_right_up.get()
}

/// 一覧の行を送る・開く（Enter・ダブルクリック・右クリックメニュー）。フォルダの行は、一覧の通知の処理から
/// 戻った後（`WM_APP_OPEN_FOLDER`）に、ツリーでそのフォルダを選んで開く（一覧の通知の中で一覧を作り直さない）。
/// 行のドラッグ中は何もしない（`row_drag_active`）。
fn activate_row(hwnd: HWND, ctx: &WindowCtx, target: RowTarget) {
    if row_drag_active(ctx) {
        return;
    }
    if target.folder {
        ctx.open_folder.set(Some(target.id));
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_APP_OPEN_FOLDER, WPARAM(0), LPARAM(0));
        }
    } else {
        let handler = Rc::clone(&ctx.handler);
        handler.on_activate(hwnd, target);
    }
}

/// ピン留めのフォルダをツリーで選ぶ（閉じている親は開き、見える位置へスクロールする）。表示元の切り替えは、
/// ツリーの選択の変化としてハンドラへ伝わる。ツリーの名前の編集中・メニューやダイアログの表示中・行のドラッグ中・
/// ツリーにそのフォルダが無いときは何もしない。
fn open_folder(hwnd: HWND, ctx: &WindowCtx, id: Uuid) {
    if !can_open_dialog(ctx) || row_drag_active(ctx) {
        return;
    }
    let Ok(tree) = (unsafe { GetDlgItem(Some(hwnd), ID_TREE) }) else {
        return;
    };
    unsafe {
        if let Some(item) = find_tree_item(ctx, tree, Source::Pinned(Some(id))) {
            select_tree_item(tree, TVGN_CARET, item);
            SendMessageW(tree, TVM_ENSUREVISIBLE, None, Some(LPARAM(item.0)));
        }
    }
}

/// 一覧の行を消す（Delete・右クリックメニュー）。フォルダの行は確認してから（`delete_folder_after_confirm`）。
/// 行のドラッグ中は何もしない（`row_drag_active`）。
fn delete_row(hwnd: HWND, ctx: &WindowCtx, target: RowTarget) {
    if row_drag_active(ctx) {
        return;
    }
    if target.folder {
        delete_folder_after_confirm(hwnd, ctx, target.id);
    } else {
        let handler = Rc::clone(&ctx.handler);
        handler.on_delete(hwnd, target);
    }
}

/// ピン留めのフォルダを、確認で「削除」を選んだときだけ消す（ツリー・一覧の右クリックメニュー、一覧の
/// Delete）。確認に出す名前・件数は確認の直前に取り直し、取れなければ（その間に消えた）確認を出さない。
fn delete_folder_after_confirm(hwnd: HWND, ctx: &WindowCtx, id: Uuid) {
    let handler = Rc::clone(&ctx.handler);
    if let Some(TreeMenu::PinnedFolder { title, items, folders, .. }) = handler.tree_menu(Source::Pinned(Some(id)))
        && confirm_delete(hwnd, ctx, "フォルダの削除", &delete_folder_message(&title, items, folders))
    {
        handler.on_tree_command(hwnd, TreeCommand::DeleteFolder(id));
    }
}

/// Alt+↑・Alt+↓: 一覧にフォーカスがあるとき、選んでいる先頭のピン留めの行を上・下へ動かすよう伝える（動かせるか
/// はハンドラが決める）。ツリーの名前の編集中・行のドラッグ中は何もしない。
fn reorder_selected_row(hwnd: HWND, ctx: &WindowCtx, direction: Direction) {
    if !list_has_focus(hwnd) || ctx.edit.is_active() || row_drag_active(ctx) {
        return;
    }
    if let Some(target) = selected_row(hwnd, ctx).filter(|t| t.pinned) {
        let handler = Rc::clone(&ctx.handler);
        handler.on_row_command(hwnd, target, RowCommand::Reorder(direction));
    }
}

unsafe fn ctx_ref<'a>(hwnd: HWND) -> Option<&'a WindowCtx> {
    unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowCtx).as_ref() }
}

/// 子コントロール（一覧・ツリー）からの `WM_NOTIFY`。`lparam` は `WM_NOTIFY` の lParam（`NMHDR` と、通知の種類に
/// 応じたその先の構造体を指す）。処理した通知は返す値を、既定の処理（`DefWindowProcW`）へ渡すもの（コンテキストが
/// 無い・扱わない通知）は `None` を返す。
unsafe fn on_notify(hwnd: HWND, lparam: LPARAM) -> Option<LRESULT> {
    unsafe {
        let hdr = &*(lparam.0 as *const NMHDR);
        let ctx = ctx_ref(hwnd)?;
        match (hdr.idFrom as i32, hdr.code) {
            (ID_LIST, LVN_ITEMCHANGED) => {
                let nm = &*(lparam.0 as *const NMLISTVIEW);
                let selection_changed =
                    (nm.uChanged.0 & LVIF_STATE.0) != 0 && ((nm.uNewState ^ nm.uOldState) & LVIS_SELECTED.0) != 0;
                if selection_changed {
                    report_selection(hwnd, ctx);
                }
                Some(LRESULT(0))
            }
            // 仮想一覧で Shift を押したまま範囲を選ぶと、LVN_ITEMCHANGED は項目ごとには
            // 届かず、この通知が1回だけ届く（Microsoft Learn の LVN_ITEMCHANGED の説明）
            (ID_LIST, LVN_ODSTATECHANGED) => {
                let nm = &*(lparam.0 as *const NMLVODSTATECHANGE);
                if ((nm.uNewState.0 ^ nm.uOldState.0) & LVIS_SELECTED.0) != 0 {
                    report_selection(hwnd, ctx);
                }
                Some(LRESULT(0))
            }
            // ダブルクリックで送る（フォルダの行は開く）。行の上のときだけで、対象は Enter と同じく
            // 選んでいる先頭の行（複数選択は先頭だけ）
            (ID_LIST, NM_DBLCLK) => {
                let nm = &*(lparam.0 as *const NMITEMACTIVATE);
                let on_row = usize::try_from(nm.iItem).is_ok_and(|i| i < ctx.view.borrow().rows.len());
                if let Some(target) = selected_row(hwnd, ctx).filter(|_| on_row) {
                    activate_row(hwnd, ctx, target);
                }
                Some(LRESULT(0))
            }
            // 一覧が Enter を自分で受け取った場合（通常は IsDialogMessageW が IDOK にする）
            (ID_LIST, NM_RETURN) => {
                if let Some(target) = selected_row(hwnd, ctx) {
                    activate_row(hwnd, ctx, target);
                }
                Some(LRESULT(0))
            }
            // 左ボタンでの行のドラッグ（ピン留めの行の移動、履歴の行のピン留め）。マウスはウィンドウが捕まえる
            (ID_LIST, LVN_BEGINDRAG) => {
                let nm = &*(lparam.0 as *const NMLISTVIEW);
                begin_row_drag(hwnd, ctx, nm.iItem);
                Some(LRESULT(0))
            }
            // 左ボタンでのツリーの項目のドラッグ（ピン留めのフォルダの移動）。マウスはウィンドウが捕まえる
            (ID_TREE, TVN_BEGINDRAGW) => {
                let nm = &*(lparam.0 as *const NMTREEVIEWW);
                begin_tree_drag(hwnd, ctx, nm.itemNew.hItem);
                Some(LRESULT(0))
            }
            (ID_LIST, LVN_KEYDOWN) => {
                let nm = &*(lparam.0 as *const NMLVKEYDOWN);
                if nm.wVKey == VK_DELETE.0 {
                    if let Some(target) = selected_row(hwnd, ctx) {
                        delete_row(hwnd, ctx, target);
                    }
                } else if nm.wVKey == VK_F2.0 {
                    // ピン留めの行の名前の変更（履歴の行では何もしない）
                    if let Some(target) = selected_row(hwnd, ctx) {
                        rename_pinned_row(hwnd, ctx, target);
                    }
                }
                Some(LRESULT(0))
            }
            (ID_TREE, TVN_SELCHANGEDW) => {
                if !ctx.tree_rebuilding.get() {
                    let nm = &*(lparam.0 as *const NMTREEVIEWW);
                    // 借用は表示対象を読むだけの間にとどめ、ハンドラ呼び出しの前に手放す
                    // （仮の項目の TEMP_TOKEN は表に無いので None）
                    let source = ctx.view.borrow().tree_tokens.get(nm.itemNew.lParam.0 as usize).copied();
                    if ctx.edit.is_active() {
                        // 名前の編集の間は伝えない（TVM_EDITLABEL が対象を暗黙に選ぶことがある）。ユーザーが
                        // マウス・キーボードで選んだものだけ覚え、後始末で採る
                        let by_user = nm.action == TVC_BYMOUSE || nm.action == TVC_BYKEYBOARD;
                        if let Some(source) = source.filter(|_| by_user) {
                            ctx.edit.user_choice.set(Some(source));
                        }
                    } else if let Some(source) = source {
                        let handler = Rc::clone(&ctx.handler);
                        handler.on_source_selected(hwnd, source);
                    }
                }
                Some(LRESULT(0))
            }
            // 断るときは TRUE を返す
            (ID_TREE, TVN_BEGINLABELEDITW) => Some(LRESULT(if accept_edit(hwnd, ctx) { 0 } else { 1 })),
            // 文字（確定なら）をコピーし、後始末を投げて、FALSE を返す（ツリーの文字は変えない。保存が
            // 済んだ後の起床で作り直されて新しい名前が出る）。ここでは項目の削除・作り直し・ハンドラの
            // 呼び出しをしない
            (ID_TREE, TVN_ENDLABELEDITW) => {
                let nm = &*(lparam.0 as *const NMTVDISPINFOW);
                let text = (!nm.item.pszText.is_null()).then(|| nm.item.pszText.to_string().unwrap_or_default());
                finish_edit(hwnd, ctx, text);
                Some(LRESULT(0))
            }
            // F2 で、選んでいるピン留めのフォルダの名前の変更を始める
            (ID_TREE, TVN_KEYDOWN) => {
                let nm = &*(lparam.0 as *const NMTVKEYDOWN);
                // F2 で名前の編集を始める（行のドラッグ中は始めない。`row_drag_active`）
                if nm.wVKey == VK_F2.0
                    && !row_drag_active(ctx)
                    && let Ok(tree) = GetDlgItem(Some(hwnd), ID_TREE)
                    && let Some(Source::Pinned(Some(id))) = selected_tree_source(ctx, tree)
                {
                    begin_edit(hwnd, ctx, EditTarget::Rename { id });
                }
                Some(LRESULT(0))
            }
            _ => None,
        }
    }
}

/// `WM_COMMAND`（メニューバー・アクセラレータのコマンド、検索欄の入力、IsDialogMessageW が Enter・Esc から作る
/// IDOK・IDCANCEL）。処理したものは返す値を、既定の処理（`DefWindowProcW`）へ渡すものは `None` を返す。
unsafe fn on_command(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    unsafe {
        let (id, code) = command_id_and_code(wparam);
        // メニューバー（code 0）とアクセラレータ（code 1）。lParam は 0（コントロールからの
        // 通知ではない）。メニューのモーダルループは抜けた後に届く
        if lparam.0 == 0
            && code <= 1
            && let Some(ctx) = ctx_ref(hwnd)
        {
            let report = |tool: ToolCommand| {
                let handler = Rc::clone(&ctx.handler);
                handler.on_tool_command(hwnd, tool);
            };
            let mut handled = true;
            match id as u16 {
                CMD_FIND => focus_search(hwnd),
                CMD_MOVE_UP => reorder_selected_row(hwnd, ctx, Direction::Up),
                CMD_MOVE_DOWN => reorder_selected_row(hwnd, ctx, Direction::Down),
                CMD_ABOUT => show_about(hwnd, ctx),
                CMD_SETTINGS => {
                    // メニュー・ダイアログの表示中は開かない（設定画面はモードレスで、ほかのモーダルの
                    // 中から開くと、そのモーダルの間も操作できてしまうため）
                    if !modal_is_open(hwnd) {
                        let handler = Rc::clone(&ctx.handler);
                        handler.on_open_settings(hwnd);
                    }
                }
                CMD_CLEAR_HISTORY => {
                    if confirm_clear_history(hwnd, ctx) {
                        report(ToolCommand::ClearHistory);
                    }
                }
                CMD_CLEAR_CLIPBOARD => report(ToolCommand::ClearClipboard),
                CMD_CHECK_DATA => report(ToolCommand::CheckData),
                CMD_TOPMOST => report(ToolCommand::ToggleTopmost),
                _ => handled = false,
            }
            if handled {
                return Some(LRESULT(0));
            }
        }
        if id == ID_SEARCH && code == EN_CHANGE {
            // 入力が止まるまで待つ（打鍵のたびにタイマーを張り直す）
            SetTimer(Some(hwnd), SEARCH_TIMER_ID, SEARCH_DELAY_MS, None);
            return Some(LRESULT(0));
        }
        // IsDialogMessageW が Enter・Esc から作るのは code 0・lParam 0 の IDOK・IDCANCEL。ツリーは
        // 名前の編集欄の通知（id 1 の EN_CHANGE など、lParam が 0 でない）も親へ回してくるので、
        // それと取り違えない（実機で確かめた）
        let from_dialog_manager = code == 0 && lparam.0 == 0;
        // 行のドラッグ中の Esc は、ドラッグの取り消し（検索欄は消さない）
        if from_dialog_manager
            && id == IDCANCEL.0
            && let Some(ctx) = ctx_ref(hwnd).filter(|ctx| ctx.row_drag.get().is_some())
        {
            cancel_row_drag(hwnd, ctx);
            return Some(LRESULT(0));
        }
        // 名前の編集中の Enter・Esc は、編集の確定・取り消し（編集欄には届かない）
        if from_dialog_manager
            && (id == IDOK.0 || id == IDCANCEL.0)
            && let Some(ctx) = ctx_ref(hwnd)
            && end_edit_by_key(hwnd, ctx, id == IDCANCEL.0)
        {
            return Some(LRESULT(0));
        }
        // Enter（IsDialogMessageW が IDOK にする。Microsoft Learn の Dialog Box Keyboard
        // Interface）。一覧にフォーカスがあるときだけ、選んでいる行を送る（検索欄では
        // 何もしない）
        if id == IDOK.0 && from_dialog_manager {
            if list_has_focus(hwnd)
                && let Some(ctx) = ctx_ref(hwnd)
                && let Some(row) = selected_row(hwnd, ctx)
            {
                activate_row(hwnd, ctx, row);
            }
            return Some(LRESULT(0));
        }
        // Esc（IsDialogMessageW が IDCANCEL にする）で検索を取り消す
        if id == IDCANCEL.0 && from_dialog_manager {
            if let Ok(search) = GetDlgItem(Some(hwnd), ID_SEARCH)
                && GetWindowTextLengthW(search) > 0
            {
                let _ = SetWindowTextW(search, w!(""));
            }
            return Some(LRESULT(0));
        }
        None
    }
}

/// `WM_ACTIVATE`: 非アクティブになるときにフォーカスのあった子コントロールを覚え、アクティブに戻ったときに戻す
/// （Alt+Tab などで戻ったとき、キー操作がそのまま続けられるように）。フォーカスを戻したら true を返し、
/// 既定の処理へは渡さない。最小化からの復元中（HIWORD が 0 でない）は既定の処理に任せる。
fn keep_focus_across_activation(hwnd: HWND, ctx: &WindowCtx, wparam: WPARAM) -> bool {
    unsafe {
        if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
            let focus = GetFocus();
            if !focus.is_invalid() && IsChild(hwnd, focus).as_bool() {
                ctx.last_focus.set(focus.0 as isize);
            }
        } else if (wparam.0 >> 16) & 0xFFFF == 0 && ctx.last_focus.get() != 0 {
            let saved = HWND(ctx.last_focus.get() as *mut _);
            if IsWindow(Some(saved)).as_bool() && IsChild(hwnd, saved).as_bool() {
                let _ = SetFocus(Some(saved));
                return true;
            }
        }
        false
    }
}

/// `WM_DPICHANGED`（別のモニターへの移動・表示倍率の変更）: フォントと寸法を `dpi` で作り直し、Windows が勧める
/// 位置と大きさ（`suggested`）へ動かす（Microsoft Learn の WM_DPICHANGED の説明どおり）。
fn on_dpi_changed(hwnd: HWND, ctx: &WindowCtx, dpi: u32, suggested: &RECT) {
    unsafe {
        // ドラッグ中なら終える（押した位置のずれは古い DPI の px のため）
        if ctx.drag.take().is_some() {
            let _ = ReleaseCapture();
        }
        apply_dpi(hwnd, ctx, dpi);
        // メニューバーのドロップダウンも新しい DPI で作り直す（表示中なら閉じた後に）
        rebuild_menu_bar(hwnd, ctx, dpi);
        let _ = SetWindowPos(
            hwnd,
            None,
            suggested.left,
            suggested.top,
            suggested.right - suggested.left,
            suggested.bottom - suggested.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    let handler = Rc::clone(&ctx.handler);
    handler.on_metrics_changed(hwnd);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        // 終了の後片付け中（`begin_teardown`）は、アプリの処理を呼ばない。`WM_CLOSE` は既定の処理が
        // `DestroyWindow` を呼ぶので流さない。ウィンドウの破棄は下の今の処理へ通す
        if ctx_ref(hwnd).is_some_and(|ctx| ctx.teardown.get()) {
            match msg {
                WM_CLOSE => return LRESULT(0),
                WM_DESTROY | WM_NCDESTROY => {}
                _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        match msg {
            WM_SIZE => {
                // 最小化・最大化していないときの大きさだけを覚える（保存は隠すとき・終了時）
                if wparam.0 as u32 == SIZE_RESTORED
                    && let Some(ctx) = ctx_ref(hwnd)
                {
                    let dpi = GetDpiForWindow(hwnd);
                    let (w, h) = ((lparam.0 & 0xFFFF) as i32, ((lparam.0 >> 16) & 0xFFFF) as i32);
                    ctx.normal_size.set((unscale(w, dpi), unscale(h, dpi)));
                }
                layout(hwnd);
                LRESULT(0)
            }
            // 最小化・最大化していないときの位置だけを覚える（保存は隠すとき・終了時。最小化中は -32000 などが来る）
            WM_MOVE => {
                if let Some(ctx) = ctx_ref(hwnd)
                    && !IsIconic(hwnd).as_bool()
                    && !IsZoomed(hwnd).as_bool()
                    && let Some(origin) = window_origin(hwnd)
                {
                    ctx.normal_position.set(origin);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            // 境目（子コントロールの間のすき間。ウィンドウ自身のクライアント領域）の上なら矢印のカーソルにする
            WM_SETCURSOR if HWND(wparam.0 as *mut _) == hwnd && (lparam.0 & 0xFFFF) as u32 == HTCLIENT => {
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok()
                    && ScreenToClient(hwnd, &mut pt).as_bool()
                    && let Some(splitter) = current_layout(hwnd).and_then(|l| splitter_at(&l, pt.x, pt.y))
                {
                    set_splitter_cursor(splitter);
                    return LRESULT(1);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            // 境目を押したらマウスを捕まえてドラッグを始める（子コントロールの上の押下はここへ来ない）
            WM_LBUTTONDOWN => {
                let (x, y) = mouse_point(lparam);
                if ctx_ref(hwnd).is_some_and(|ctx| begin_splitter_drag(hwnd, ctx, x, y)) {
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_MOUSEMOVE => {
                if let Some(ctx) = ctx_ref(hwnd) {
                    let (x, y) = mouse_point(lparam);
                    if let Some(drag) = ctx.drag.get() {
                        set_splitter_cursor(drag.splitter);
                        drag_to(hwnd, ctx, drag, x, y);
                        return LRESULT(0);
                    }
                    if ctx.row_drag.get().is_some() {
                        drag_row_to(hwnd, ctx, x, y);
                        return LRESULT(0);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            // 離したらマウスを放す（行のドラッグなら、その位置へ落とす）。捕まえが外れたら（放した・ほかのウィンドウが
            // 捕まえた・隠れた）ドラッグを終える（行のドラッグは落とさずに取り消す）
            WM_LBUTTONUP => {
                if let Some(ctx) = ctx_ref(hwnd) {
                    if ctx.drag.take().is_some() {
                        let _ = ReleaseCapture();
                        return LRESULT(0);
                    }
                    if ctx.row_drag.get().is_some() {
                        let (x, y) = mouse_point(lparam);
                        finish_row_drag(hwnd, ctx, x, y);
                        return LRESULT(0);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            // 行のドラッグ中の右ボタンは取り消し（マウスを捕まえているので、どこで押してもここへ来る）
            WM_RBUTTONDOWN => {
                if ctx_ref(hwnd).is_some_and(|ctx| cancel_row_drag_by_right_button(hwnd, ctx)) {
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            // 右ボタンでの取り消しの後の離す操作は、既定の処理へ渡さずに捨て（渡すと WM_CONTEXTMENU になる）、
            // マウスを放す
            WM_RBUTTONUP => {
                if let Some(ctx) = ctx_ref(hwnd).filter(|ctx| ctx.row_drag_right_up.get()) {
                    cancel_row_drag(hwnd, ctx);
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CAPTURECHANGED => {
                if let Some(ctx) = ctx_ref(hwnd) {
                    ctx.drag.set(None);
                    cancel_row_drag(hwnd, ctx);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            // 最小の大きさ（クライアント領域で 400×300、ウィンドウの DPI で換算）
            WM_GETMINMAXINFO => {
                let info = &mut *(lparam.0 as *mut MINMAXINFO);
                let (w, h) = window_size_for_client(
                    (crate::config::VIEWER_MIN_WIDTH, crate::config::VIEWER_MIN_HEIGHT),
                    GetDpiForWindow(hwnd),
                );
                info.ptMinTrackSize = POINT { x: w, y: h };
                LRESULT(0)
            }
            // メニューバー・ウィンドウメニュー（Alt+Space）のモーダルループ（wParam が FALSE。TrackPopupMenu の
            // ときは TRUE で、その間は `track_menu` が `menu_open` を立てている。Microsoft Learn の
            // WM_ENTERMENULOOP の説明）。この間も隠す・終了の要求で閉じられるようにする
            WM_ENTERMENULOOP if wparam.0 == 0 => {
                if let Some(ctx) = ctx_ref(hwnd) {
                    ctx.menu_open.set(true);
                }
                LRESULT(0)
            }
            WM_EXITMENULOOP if wparam.0 == 0 => {
                if let Some(ctx) = ctx_ref(hwnd) {
                    ctx.menu_open.set(false);
                    // メニューの表示中に保留した処理（失敗の通知など）を、閉じた後の起床で行わせる
                    post_wake(hwnd);
                }
                LRESULT(0)
            }
            // 右クリックメニュー・メニューバーのドロップダウンの項目（自前描画。`ODT_MENU` のときだけ処理する。
            // メニューのモーダル中に再入して届く。項目のデータを共有参照で読むだけ）
            WM_MEASUREITEM if menu_draw::on_measure_item(hwnd, lparam) => LRESULT(1),
            WM_DRAWITEM if menu_draw::on_draw_item(lparam) => LRESULT(1),
            WM_MENUCHAR => match menu_draw::on_menu_char(wparam, lparam) {
                Some(result) => result,
                None => DefWindowProcW(hwnd, msg, wparam, lparam),
            },
            WM_MEASUREITEM => {
                let mis = &mut *(lparam.0 as *mut MEASUREITEMSTRUCT);
                if mis.CtlType == ODT_LISTVIEW
                    && let Some(ctx) = ctx_ref(hwnd)
                {
                    mis.itemHeight = ctx.metrics.borrow().row_height as u32;
                    return LRESULT(1);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            // 読み取り専用の EDIT はこのメッセージで色を問い合わせる。「（プレビューなし）」のときだけ、
            // 既定の処理（背景・ブラシ）の後で文字をシステムの薄い文字の色にする
            WM_CTLCOLORSTATIC => {
                let result = DefWindowProcW(hwnd, msg, wparam, lparam);
                let is_preview = GetDlgItem(Some(hwnd), ID_PREVIEW).is_ok_and(|edit| edit.0 == lparam.0 as *mut _);
                if is_preview && ctx_ref(hwnd).is_some_and(|ctx| ctx.preview_none.get()) {
                    SetTextColor(HDC(wparam.0 as *mut _), COLORREF(GetSysColor(COLOR_GRAYTEXT)));
                }
                result
            }
            WM_DRAWITEM => {
                let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
                if dis.CtlType == ODT_LISTVIEW
                    && let Some(ctx) = ctx_ref(hwnd)
                {
                    draw_row(ctx, dis);
                    return LRESULT(1);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_NOTIFY => on_notify(hwnd, lparam).unwrap_or_else(|| DefWindowProcW(hwnd, msg, wparam, lparam)),
            // lParam が 0 のときだけが ShowWindow による表示・非表示（0 以外は所有者のウィンドウの
            // 最小化・復元などによるもの）。なお ShowWindow に SW_SHOWNORMAL を渡すとこの
            // メッセージは送られないため、show() は SW_SHOW・SW_RESTORE を使う
            WM_SHOWWINDOW if lparam.0 == 0 => {
                if let Some(ctx) = ctx_ref(hwnd) {
                    let handler = Rc::clone(&ctx.handler);
                    if wparam.0 != 0 {
                        SetTimer(Some(hwnd), AGE_TIMER_ID, AGE_REFRESH_MS, None);
                        handler.on_shown(hwnd);
                    } else {
                        let _ = KillTimer(Some(hwnd), AGE_TIMER_ID);
                        release_images(ctx, handler.keeps_list_thumbnails());
                        handler.on_hidden(hwnd);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_ACTIVATE => {
                if ctx_ref(hwnd).is_some_and(|ctx| keep_focus_across_activation(hwnd, ctx, wparam)) {
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_APP_SELECTION => {
                if let Some(ctx) = ctx_ref(hwnd) {
                    deliver_selection(hwnd, ctx);
                }
                LRESULT(0)
            }
            WM_APP_EDIT_DONE => {
                if let Some(ctx) = ctx_ref(hwnd) {
                    complete_edit(hwnd, ctx);
                }
                LRESULT(0)
            }
            WM_APP_OPEN_FOLDER => {
                if let Some(ctx) = ctx_ref(hwnd)
                    && let Some(id) = ctx.open_folder.take()
                {
                    open_folder(hwnd, ctx, id);
                }
                LRESULT(0)
            }
            // 終了の要求の後もメニュー・確認ダイアログが開いていれば、閉じる要求をやり直す（メニューの
            // モーダルループの中でも届く）。閉じていれば止める
            WM_TIMER if wparam.0 == CLOSE_RETRY_TIMER_ID => {
                if modal_is_open(hwnd) {
                    #[cfg(test)]
                    tests::CLOSE_RETRIES.with(|n| n.set(n.get() + 1));
                    cancel_modal(hwnd);
                } else {
                    let _ = KillTimer(Some(hwnd), CLOSE_RETRY_TIMER_ID);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == PREVIEW_REFIT_TIMER_ID => {
                let _ = KillTimer(Some(hwnd), PREVIEW_REFIT_TIMER_ID);
                if let Some(ctx) = ctx_ref(hwnd) {
                    refit_preview(hwnd, ctx);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == AGE_TIMER_ID => {
                // 描き直すだけ（経過時間は `Row::detail` が描くたびに作る）
                if let Ok(list) = GetDlgItem(Some(hwnd), ID_LIST) {
                    let _ = InvalidateRect(Some(list), None, false);
                }
                LRESULT(0)
            }
            WM_APP_IMAGE => {
                if let Some(ctx) = ctx_ref(hwnd) {
                    receive_images(hwnd, ctx);
                }
                LRESULT(0)
            }
            WM_COMMAND => on_command(hwnd, wparam, lparam).unwrap_or_else(|| DefWindowProcW(hwnd, msg, wparam, lparam)),
            WM_TIMER if wparam.0 == SEARCH_TIMER_ID => {
                let _ = KillTimer(Some(hwnd), SEARCH_TIMER_ID);
                if let (Some(ctx), Ok(search)) = (ctx_ref(hwnd), GetDlgItem(Some(hwnd), ID_SEARCH)) {
                    let text = window_text(search);
                    let handler = Rc::clone(&ctx.handler);
                    handler.on_search_changed(hwnd, text);
                }
                LRESULT(0)
            }
            WM_APP_WAKE => {
                // ハンドラの Rc を複製してから呼ぶ（呼び出し中にウィンドウが破棄されても解放されない）
                if let Some(ctx) = ctx_ref(hwnd) {
                    // メニュー・確認ダイアログを閉じた後の起床で、保留していたメニューバーの作り直しを行う
                    if ctx.menu_bar_pending.get() {
                        rebuild_menu_bar(hwnd, ctx, GetDpiForWindow(hwnd));
                    }
                    let handler = Rc::clone(&ctx.handler);
                    handler.on_wake(hwnd);
                }
                LRESULT(0)
            }
            WM_APP_SHOW_REQUEST => {
                show(hwnd);
                LRESULT(0)
            }
            // 一覧・ツリーの右クリック・Shift+F10・アプリケーションキー（コントロールの既定の処理が親へ回す）
            WM_CONTEXTMENU => {
                let from = HWND(wparam.0 as *mut _);
                if ctx_ref(hwnd).is_some_and(|ctx| show_context_menu(hwnd, ctx, from, lparam)) {
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            // メニューのモーダルループの中でウィンドウを破棄しない（ビューアのウィンドウの破棄はメッセージループを抜けた後の
            // `main` だけ）。デバッグ時の検出で、
            // 安全を保つのは破棄の経路のほう
            WM_DESTROY => {
                if let Some(ctx) = ctx_ref(hwnd) {
                    debug_assert!(!ctx.menu_open.get(), "ビューアのウィンドウをメニューの表示中に破棄した");
                    debug_assert!(ctx.dialog.get() == 0, "ビューアのウィンドウを確認ダイアログの表示中に破棄した");
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CLOSE => {
                if let Some(ctx) = ctx_ref(hwnd) {
                    let handler = Rc::clone(&ctx.handler);
                    handler.on_close(hwnd);
                }
                LRESULT(0)
            }
            // セッションの終了（Microsoft Learn の WM_ENDSESSION の説明）。WM_QUERYENDSESSION は
            // 既定処理（終了してよい）に任せる。取りやめ（wParam = FALSE）では何もしない
            WM_ENDSESSION => {
                if wparam.0 != 0
                    && let Some(ctx) = ctx_ref(hwnd)
                {
                    let handler = Rc::clone(&ctx.handler);
                    handler.on_end_session(hwnd);
                }
                LRESULT(0)
            }
            WM_NCDESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowCtx;
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let ctx = Box::from_raw(ptr);
                    for icon in ctx.icons {
                        if !icon.is_invalid() {
                            let _ = DestroyIcon(icon);
                        }
                    }
                    if !ctx.accel.is_invalid() {
                        let _ = DestroyAcceleratorTable(ctx.accel);
                    }
                    // フォントは Metrics の Drop で解放する
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_DPICHANGED => {
                if let Some(ctx) = ctx_ref(hwnd) {
                    on_dpi_changed(hwnd, ctx, (wparam.0 & 0xFFFF) as u32, &*(lparam.0 as *const RECT));
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests;
