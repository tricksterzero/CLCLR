//! ビューアの境目（スプリッタ）と、ツリー・検索欄・一覧・プレビューの配置。

use super::*;

/// 境目（スプリッタ）の太さと、境目で動かせる範囲の最小値（96 DPI 基準の px）。
pub(super) const SPLITTER_SIZE: i32 = 4;
/// ツリーの幅の最小
pub(super) const TREE_MIN_WIDTH: i32 = 80;
/// 右側（検索欄・一覧・プレビュー）の幅の最小
pub(super) const RIGHT_MIN_WIDTH: i32 = 200;
/// 一覧・プレビューの高さの最小
pub(super) const PANE_MIN_HEIGHT: i32 = 60;
/// コンテキストを置く前（ウィンドウの作成中の WM_SIZE）に使う、検索欄の仮の高さ（px）。コンテキストを置いた後に
/// 配置し直すので、表示には残らない。
const PROVISIONAL_SEARCH_HEIGHT: i32 = 24;

/// 境目の種類。縦の境目はツリーと右側の間、横の境目は一覧とプレビューの間。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Splitter {
    Vertical,
    Horizontal,
}

/// ドラッグ中の境目と、押した位置の境目の端からのずれ（px）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Drag {
    pub(super) splitter: Splitter,
    pub(super) offset: i32,
}

/// 子コントロールと境目の配置（クライアント座標の px）。
#[derive(Debug, PartialEq)]
pub(super) struct PaneLayout {
    pub(super) tree: RECT,
    pub(super) search: RECT,
    pub(super) list: RECT,
    pub(super) preview: RECT,
    pub(super) vertical_bar: RECT,
    pub(super) horizontal_bar: RECT,
}

/// `v` を `lo` 以上 `hi` 以下にする。`hi` が `lo` より小さい（ウィンドウが狭すぎる）ときは `lo` を優先する。
pub(super) fn clamp_low_first(v: i32, lo: i32, hi: i32) -> i32 {
    v.min(hi).max(lo)
}

/// ツリーの幅（px）。`tree_width` はドラッグで決めた幅（96 DPI 基準）で、None ならクライアント領域の幅の 1/4
/// （既定の配置）。最小値で制限し、右側の最小の幅を残す。
pub(super) fn tree_width_px(w: i32, dpi: u32, tree_width: Option<u32>) -> i32 {
    let s = |v: i32| dpi::scale_for_dpi(v, dpi);
    let desired = tree_width.map_or(w / 4, |v| s(v as i32));
    clamp_low_first(desired, s(TREE_MIN_WIDTH), w - s(SPLITTER_SIZE) - s(RIGHT_MIN_WIDTH))
}

/// プレビューの高さ（px）。`preview_height` はドラッグで決めた高さ（96 DPI 基準）で、None なら既定の配置
/// （一覧の下端がクライアント領域の高さの 6 割）。最小値で制限し、一覧の最小の高さを残す。
pub(super) fn preview_height_px(h: i32, search_h: i32, dpi: u32, preview_height: Option<u32>) -> i32 {
    let s = |v: i32| dpi::scale_for_dpi(v, dpi);
    let bar = s(SPLITTER_SIZE);
    let desired = preview_height.map_or(h - (h * 6 / 10).max(search_h) - bar, |v| s(v as i32));
    clamp_low_first(desired, s(PANE_MIN_HEIGHT), h - search_h - bar - s(PANE_MIN_HEIGHT))
}

/// クライアント領域 `w`×`h` での配置。左にツリー（ウィンドウの高さいっぱい）、縦の境目、右の一番上に検索欄、
/// その下に一覧、横の境目、プレビュー。
pub(super) fn compute_layout(
    w: i32,
    h: i32,
    search_h: i32,
    dpi: u32,
    tree_width: Option<u32>,
    preview_height: Option<u32>,
) -> PaneLayout {
    let bar = dpi::scale_for_dpi(SPLITTER_SIZE, dpi);
    let rect = |left: i32, top: i32, width: i32, height: i32| RECT {
        left,
        top,
        right: left + width.max(0),
        bottom: top + height.max(0),
    };
    let tree_w = tree_width_px(w, dpi, tree_width);
    let right_x = tree_w + bar;
    let right_w = w - right_x;
    let preview_h = preview_height_px(h, search_h, dpi, preview_height);
    let list_h = h - search_h - bar - preview_h;
    let bar_y = search_h + list_h.max(0);
    PaneLayout {
        tree: rect(0, 0, tree_w, h),
        vertical_bar: rect(tree_w, 0, bar, h),
        search: rect(right_x, 0, right_w, search_h),
        list: rect(right_x, search_h, right_w, list_h),
        horizontal_bar: rect(right_x, bar_y, right_w, bar),
        preview: rect(right_x, bar_y + bar, right_w, h - bar_y - bar),
    }
}

/// クライアント座標の点がどの境目の上か。
pub(super) fn splitter_at(layout: &PaneLayout, x: i32, y: i32) -> Option<Splitter> {
    let inside = |r: &RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    if inside(&layout.vertical_bar) {
        Some(Splitter::Vertical)
    } else if inside(&layout.horizontal_bar) {
        Some(Splitter::Horizontal)
    } else {
        None
    }
}

/// 今のウィンドウの配置（コンテキストを置く前の WM_SIZE では、検索欄の高さは仮の値で、境目は動かしていない扱い）。
pub(super) fn current_layout(hwnd: HWND) -> Option<PaneLayout> {
    let mut rc = RECT::default();
    unsafe { GetClientRect(hwnd, &mut rc) }.ok()?;
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let (search_h, tree_width, preview_height) = match unsafe { ctx_ref(hwnd) } {
        Some(ctx) => (ctx.metrics.borrow().search_height, ctx.tree_width.get(), ctx.preview_height.get()),
        None => (PROVISIONAL_SEARCH_HEIGHT, None, None),
    };
    Some(compute_layout(rc.right, rc.bottom, search_h, dpi, tree_width, preview_height))
}

/// クライアント座標の点が境目の上なら、そのドラッグを始める（ウィンドウがマウスを捕まえる）。始めたかを返す。
pub(super) fn begin_splitter_drag(hwnd: HWND, ctx: &WindowCtx, x: i32, y: i32) -> bool {
    let Some(pane) = current_layout(hwnd) else {
        return false;
    };
    let Some(splitter) = splitter_at(&pane, x, y) else {
        return false;
    };
    let offset = match splitter {
        Splitter::Vertical => x - pane.vertical_bar.left,
        Splitter::Horizontal => y - pane.horizontal_bar.top,
    };
    ctx.drag.set(Some(Drag { splitter, offset }));
    unsafe {
        SetCapture(hwnd);
    }
    set_splitter_cursor(splitter);
    true
}

/// ドラッグ中の境目を、マウスの位置（クライアント座標）に合わせて動かす。動かした境目の大きさは、
/// 最小値で制限したものを 96 DPI 基準で覚える（ウィンドウを狭めて表示の上で縮めた分は覚えない）。
pub(super) fn drag_to(hwnd: HWND, ctx: &WindowCtx, drag: Drag, x: i32, y: i32) {
    let mut rc = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut rc) }.is_err() {
        return;
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    match drag.splitter {
        Splitter::Vertical => {
            let px = tree_width_px(rc.right, dpi, Some(unscale(x - drag.offset, dpi)));
            ctx.tree_width.set(Some(unscale(px, dpi)));
        }
        Splitter::Horizontal => {
            let bar = dpi::scale_for_dpi(SPLITTER_SIZE, dpi);
            let search_h = ctx.metrics.borrow().search_height;
            // 境目の上端が (y - offset) になるプレビューの高さ
            let desired = rc.bottom - (y - drag.offset) - bar;
            let px = preview_height_px(rc.bottom, search_h, dpi, Some(unscale(desired, dpi)));
            ctx.preview_height.set(Some(unscale(px, dpi)));
        }
    }
    layout(hwnd);
}

/// 境目の上のカーソル（左右・上下の矢印）。
pub(super) fn set_splitter_cursor(splitter: Splitter) {
    let id = match splitter {
        Splitter::Vertical => IDC_SIZEWE,
        Splitter::Horizontal => IDC_SIZENS,
    };
    unsafe {
        if let Ok(cursor) = LoadCursorW(None, id) {
            SetCursor(Some(cursor));
        }
    }
}

/// 子コントロールを `compute_layout` の配置に置く。境目のすき間にはウィンドウの背景（`COLOR_BTNFACE`）が見える。
pub(super) fn layout(hwnd: HWND) {
    let Some(pane) = current_layout(hwnd) else {
        return;
    };
    unsafe {
        let place = |id: i32, r: &RECT| {
            if let Ok(child) = GetDlgItem(Some(hwnd), id) {
                let _ = MoveWindow(child, r.left, r.top, r.right - r.left, r.bottom - r.top, true);
            }
        };
        place(ID_TREE, &pane.tree);
        place(ID_SEARCH, &pane.search);
        place(ID_LIST, &pane.list);
        place(ID_PREVIEW, &pane.preview);
        place(ID_IMAGE, &pane.preview);
        // 1列の幅を一覧の内側の幅に合わせる
        if let Ok(list) = GetDlgItem(Some(hwnd), ID_LIST) {
            let mut lrc = RECT::default();
            if GetClientRect(list, &mut lrc).is_ok() {
                SendMessageW(list, LVM_SETCOLUMNWIDTH, Some(WPARAM(0)), Some(LPARAM(lrc.right as isize)));
            }
        }
    }
    // プレビュー欄が広がったら、画像を大きく読み直す（ウィンドウの大きさ・境目・DPI の変更のどれでも通る）
    schedule_preview_refit(hwnd);
}
