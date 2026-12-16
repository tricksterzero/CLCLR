//! 一覧の行・ツリーの項目のドラッグ（ピン留めの行の移動、履歴の行のピン留め）。

use super::*;

// --- 一覧の行のドラッグ（ピン留めの行の移動、履歴の行のピン留め） ---

/// ドラッグで落とす先（マークを出す所）。一覧の行は添字ではなく ID で持つ（ドラッグの間に一覧が作り直されても、
/// マークが別の行へずれない）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DropMark {
    /// 一覧の行の間（`before` の行の上。None は最後の行の下）
    Before(Option<Uuid>),
    /// 一覧のフォルダの行の中（そのフォルダの末尾）
    Into(Uuid),
    /// ツリーのピン留めのフォルダ（None はルート）の末尾
    Tree(Option<Uuid>),
}

/// ドラッグ中の一覧の行・ツリーのピン留めのフォルダ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RowDrag {
    pub(super) target: RowTarget,
    /// ピン留めの行・フォルダが今いるフォルダ（None はルート）。ツリーのここへは落とせない（落としても動かない）。
    /// 履歴の行では使わない（None）
    pub(super) parent: Option<Uuid>,
    /// 一覧の上に落とせるときの、一覧に出しているピン留めのフォルダ（内の None はルート）。行の間へ落としたときの
    /// 入れる先。外の None は一覧の上に落とせない（履歴の行、検索中・自分の中を出しているときのツリーのフォルダ）
    pub(super) list_folder: Option<Option<Uuid>>,
    /// 今の落とす先（None は落とせない所）
    pub(super) mark: Option<DropMark>,
}

impl RowDrag {
    /// 落とす先への操作。ピン留めの行・フォルダは移動（`RowCommand::Place`）、履歴の行はツリーのピン留めへの
    /// ピン留め（`RowCommand::Pin`）。一覧の上の落とす先は、一覧に落とせないドラッグには None。
    pub(super) fn command(&self, mark: DropMark) -> Option<RowCommand> {
        match (self.target.pinned, mark) {
            (true, DropMark::Before(before)) => self.list_folder.map(|to| RowCommand::Place { to, before }),
            (true, DropMark::Into(folder)) => {
                self.list_folder.map(|_| RowCommand::Place { to: Some(folder), before: None })
            }
            (true, DropMark::Tree(folder)) => Some(RowCommand::Place { to: folder, before: None }),
            (false, DropMark::Tree(folder)) => Some(RowCommand::Pin(folder)),
            (false, DropMark::Before(_) | DropMark::Into(_)) => None,
        }
    }
}

/// 一覧の上の位置から落とす先を決める。`hit` は行の添字と、行の上端からの距離・行の高さ（None は最後の行より
/// 下）。フォルダの行は上下の 1/4 を行の間、残りの中央をそのフォルダの中とし、項目の行（とドラッグしている
/// フォルダ自身）は上半分を前の行の間、下半分を後ろの行の間とする。落としても動かない所（ドラッグしている行の
/// すぐ上・すぐ下の間）は None。
pub(super) fn list_drop_mark(rows: &[Row], dragged: Uuid, hit: Option<(usize, i32, i32)>) -> Option<DropMark> {
    let gap_before = |i: usize| DropMark::Before(rows.get(i).map(|r| r.id));
    let mark = match hit {
        None => DropMark::Before(None),
        Some((i, y, height)) => {
            let row = rows.get(i)?;
            if row.folder.is_some() && row.id != dragged {
                let band = height / 4;
                if y < band {
                    gap_before(i)
                } else if y >= height - band {
                    gap_before(i + 1)
                } else {
                    DropMark::Into(row.id)
                }
            } else if y < height / 2 {
                gap_before(i)
            } else {
                gap_before(i + 1)
            }
        }
    };
    let at = rows.iter().position(|r| r.id == dragged);
    let unchanged = at.is_some_and(|d| mark == gap_before(d) || mark == gap_before(d + 1));
    (!unchanged).then_some(mark)
}

/// ツリーの `point`（ツリーのクライアント座標）の項目へ落とす先（ピン留めのルート・フォルダ）。ピン留めでない
/// 項目は None。ピン留めの行・フォルダでは、ドラッグしているフォルダ自身とその中、今いるフォルダも None
/// （履歴の行はどのピン留めへも入れられる）。
pub(super) unsafe fn tree_drop_mark(ctx: &WindowCtx, tree: HWND, point: POINT, drag: &RowDrag) -> Option<DropMark> {
    let item = unsafe { tree_item_at_point(tree, point) };
    if item.0 == 0 {
        return None;
    }
    let Some(Source::Pinned(folder)) = (unsafe { tree_item_source(ctx, tree, item) }) else {
        return None;
    };
    if drag.target.pinned && folder == drag.parent {
        return None;
    }
    if drag.target.folder && unsafe { tree_item_within(ctx, tree, item, drag.target.id) } {
        return None;
    }
    Some(DropMark::Tree(folder))
}

/// ツリーの項目の親の項目（無ければ 0）。
pub(super) unsafe fn tree_parent_item(tree: HWND, item: HTREEITEM) -> HTREEITEM {
    HTREEITEM(unsafe {
        SendMessageW(tree, TVM_GETNEXTITEM, Some(WPARAM(TVGN_PARENT as usize)), Some(LPARAM(item.0))).0
    })
}

/// ツリーの項目が、ピン留めのフォルダ `folder` 自身かその中か（項目から根へ辿って探す）。
pub(super) unsafe fn tree_item_within(ctx: &WindowCtx, tree: HWND, item: HTREEITEM, folder: Uuid) -> bool {
    let wanted = Source::Pinned(Some(folder));
    let mut at = item;
    while at.0 != 0 {
        if unsafe { tree_item_source(ctx, tree, at) } == Some(wanted) {
            return true;
        }
        at = unsafe { tree_parent_item(tree, at) };
    }
    false
}

/// ウィンドウのクライアント座標 `point` が `child` の中にあれば、`child` のクライアント座標を返す。
pub(super) unsafe fn point_in_child(hwnd: HWND, child: HWND, point: POINT) -> Option<POINT> {
    let mut points = [point];
    unsafe {
        MapWindowPoints(Some(hwnd), Some(child), &mut points);
    }
    let mut rc = RECT::default();
    unsafe { GetClientRect(child, &mut rc) }.ok()?;
    let p = points[0];
    (p.x >= rc.left && p.x < rc.right && p.y >= rc.top && p.y < rc.bottom).then_some(p)
}

/// ウィンドウのクライアント座標 `point` で落とす先（一覧の上なら行の間・フォルダの行、ツリーの上ならピン留めの項目）。
/// 一覧の上は、一覧に落とせるドラッグ（`RowDrag::list_folder`）で、一覧がまだそのフォルダを出しているときだけ
/// （`list_still_droppable`）。
pub(super) unsafe fn drop_mark_at(hwnd: HWND, ctx: &WindowCtx, drag: &RowDrag, point: POINT) -> Option<DropMark> {
    unsafe {
        if let Ok(list) = GetDlgItem(Some(hwnd), ID_LIST) {
            if let Some(p) = point_in_child(hwnd, list, point) {
                if !list_still_droppable(hwnd, ctx, drag) {
                    return None;
                }
                let mut hit = LVHITTESTINFO { pt: p, ..Default::default() };
                let index =
                    SendMessageW(list, LVM_HITTEST, Some(WPARAM(0)), Some(LPARAM(&mut hit as *mut _ as isize))).0;
                let hit = match usize::try_from(index) {
                    Ok(index) => {
                        let mut rc = RECT { left: LVIR_BOUNDS as i32, ..Default::default() };
                        SendMessageW(
                            list,
                            LVM_GETITEMRECT,
                            Some(WPARAM(index)),
                            Some(LPARAM(&mut rc as *mut _ as isize)),
                        );
                        Some((index, p.y - rc.top, (rc.bottom - rc.top).max(1)))
                    }
                    Err(_) => None,
                };
                return list_drop_mark(&ctx.view.borrow().rows, drag.target.id, hit);
            }
        }
        if let Ok(tree) = GetDlgItem(Some(hwnd), ID_TREE) {
            if let Some(p) = point_in_child(hwnd, tree, point) {
                return tree_drop_mark(ctx, tree, p, drag);
            }
        }
    }
    None
}

/// 一覧の上に落とせるか: 一覧に落とせるドラッグ（`RowDrag::list_folder`）で、ツリーが今もそのフォルダを選んでいて、
/// ハンドラが今もドラッグを許すとき（検索を始めていない）だけ。ドラッグの間にツリーの選択が変わる（キー操作・
/// 表示中のフォルダが消えた後の作り直し）・検索を始めると、一覧が始めたときと別のものを出すので、一覧の上の
/// 位置と、行の間へ落としたときの入れる先（始めたときのフォルダ）がずれる。
pub(super) unsafe fn list_still_droppable(hwnd: HWND, ctx: &WindowCtx, drag: &RowDrag) -> bool {
    let Some(folder) = drag.list_folder else {
        return false;
    };
    let Ok(tree) = (unsafe { GetDlgItem(Some(hwnd), ID_TREE) }) else {
        return false;
    };
    if unsafe { selected_tree_source(ctx, tree) } != Some(Source::Pinned(folder)) {
        return false;
    }
    let handler = Rc::clone(&ctx.handler);
    handler.can_drag_row(drag.target)
}

/// 落とす先のマークを出し直す（`on` なら出し、そうでなければ消す）。一覧の行は描き直す（描画が `row_drag` のマークを
/// 読むので、先に `row_drag` を変えておく）。ツリーは項目を強調する（`TVGN_DROPHILITE`）。
pub(super) unsafe fn refresh_drop_mark(hwnd: HWND, ctx: &WindowCtx, mark: Option<DropMark>, on: bool) {
    let Some(mark) = mark else {
        return;
    };
    unsafe {
        match mark {
            DropMark::Before(_) | DropMark::Into(_) => {
                let Ok(list) = GetDlgItem(Some(hwnd), ID_LIST) else {
                    return;
                };
                let index = {
                    let view = ctx.view.borrow();
                    match mark {
                        DropMark::Before(Some(id)) | DropMark::Into(id) => {
                            crate::native::model::index_of(&view.rows, id)
                        }
                        _ => view.rows.len().checked_sub(1),
                    }
                };
                if let Some(i) = index {
                    SendMessageW(list, LVM_REDRAWITEMS, Some(WPARAM(i)), Some(LPARAM(i as isize)));
                    let _ = UpdateWindow(list);
                }
            }
            DropMark::Tree(folder) => {
                let Ok(tree) = GetDlgItem(Some(hwnd), ID_TREE) else {
                    return;
                };
                let item = if on { find_tree_item(ctx, tree, Source::Pinned(folder)).map_or(0, |i| i.0) } else { 0 };
                SendMessageW(tree, TVM_SELECTITEM, Some(WPARAM(TVGN_DROPHILITE as usize)), Some(LPARAM(item)));
            }
        }
    }
}

/// ドラッグ中のカーソル（落とせる所は矢印、落とせない所は禁止のマーク）。マウスを捕まえている間は `WM_SETCURSOR`
/// が来ないので、動くたびに合わせる。
pub(super) fn set_drag_cursor(droppable: bool) {
    unsafe {
        if let Ok(cursor) = LoadCursorW(None, if droppable { IDC_ARROW } else { IDC_NO }) {
            SetCursor(Some(cursor));
        }
    }
}

/// 一覧の行のドラッグを始める（`LVN_BEGINDRAG`）。ドラッグできる行（ハンドラが決める）だけで、始めない場合は
/// `can_begin_drag`。ピン留めの行は、一覧に出しているフォルダ（今いるフォルダ）をツリーで選んでいる項目から
/// 決める（ピン留めでなければ始めない）。履歴の行は一覧の上には落とせない。始めたらウィンドウがマウスを捕まえる
/// （`start_drag`。境目のドラッグと同じ）。
pub(super) fn begin_row_drag(hwnd: HWND, ctx: &WindowCtx, index: i32) {
    if !can_begin_drag(ctx) {
        return;
    }
    let Some((target, look)) = usize::try_from(index).ok().and_then(|i| {
        let view = ctx.view.borrow();
        view.rows.get(i).map(|row| {
            let look = DragLook {
                icon: ctx.row_icon(row),
                thumb: row.thumb.as_ref().map(|_| row.id),
                label: row.label.clone(),
            };
            (row.target(), look)
        })
    }) else {
        return;
    };
    let folder = if target.pinned {
        let Ok(tree) = (unsafe { GetDlgItem(Some(hwnd), ID_TREE) }) else {
            return;
        };
        let Some(Source::Pinned(folder)) = (unsafe { selected_tree_source(ctx, tree) }) else {
            return;
        };
        folder
    } else {
        None
    };
    let handler = Rc::clone(&ctx.handler);
    if !handler.can_drag_row(target) {
        return;
    }
    let list_folder = target.pinned.then_some(folder);
    start_drag(hwnd, ctx, RowDrag { target, parent: folder, list_folder, mark: None }, &look);
}

/// ツリーのピン留めのフォルダのドラッグを始める（`TVN_BEGINDRAG`）。ルートの「ピン留め」・履歴の項目は
/// ドラッグしない。始めない場合は一覧の行と同じ（`can_begin_drag`）。今いるフォルダはツリーの親の項目から
/// 決める。一覧の上に落とせるのは、一覧にピン留めのフォルダを出していて、行を動かせるとき（ハンドラが決める。
/// 検索中は動かせない）で、それがドラッグしているフォルダ自身でもその中でもないときだけ。
pub(super) fn begin_tree_drag(hwnd: HWND, ctx: &WindowCtx, item: HTREEITEM) {
    if !can_begin_drag(ctx) {
        return;
    }
    let Ok(tree) = (unsafe { GetDlgItem(Some(hwnd), ID_TREE) }) else {
        return;
    };
    let Some(Source::Pinned(Some(id))) = (unsafe { tree_item_source(ctx, tree, item) }) else {
        return;
    };
    let Some(Source::Pinned(parent)) = (unsafe { tree_item_source(ctx, tree, tree_parent_item(tree, item)) }) else {
        return;
    };
    let target = RowTarget { id, pinned: true, folder: true };
    let handler = Rc::clone(&ctx.handler);
    let selected = HTREEITEM(unsafe { SendMessageW(tree, TVM_GETNEXTITEM, Some(WPARAM(TVGN_CARET as usize)), None).0 });
    let list_folder = match unsafe { tree_item_source(ctx, tree, selected) } {
        Some(Source::Pinned(folder))
            if handler.can_drag_row(target) && !unsafe { tree_item_within(ctx, tree, selected, id) } =>
        {
            Some(folder)
        }
        _ => None,
    };
    let look = DragLook { icon: ctx.icons[4], thumb: None, label: unsafe { tree_item_text(tree, item) } };
    start_drag(hwnd, ctx, RowDrag { target, parent, list_folder, mark: None }, &look);
}

/// ツリーの項目の文字（取れなければ空）。
pub(super) unsafe fn tree_item_text(tree: HWND, item: HTREEITEM) -> String {
    let mut buf = [0u16; 512];
    let mut tv = TVITEMW {
        mask: TVIF_HANDLE | TVIF_TEXT,
        hItem: item,
        pszText: PWSTR(buf.as_mut_ptr()),
        cchTextMax: buf.len() as i32,
        ..Default::default()
    };
    unsafe {
        SendMessageW(tree, TVM_GETITEMW, None, Some(LPARAM(&mut tv as *mut _ as isize)));
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// ドラッグを始めてよいか（名前の編集中・メニューやダイアログの表示中・境目や行のドラッグ中・右ボタンでの
/// 取り消しの後の右ボタンを離す待ちの間は始めない）。
pub(super) fn can_begin_drag(ctx: &WindowCtx) -> bool {
    can_open_dialog(ctx) && ctx.drag.get().is_none() && ctx.row_drag.get().is_none() && !ctx.row_drag_right_up.get()
}

/// ドラッグを始める: 状態を置いて、ウィンドウがマウスを捕まえ（離すまで `WM_MOUSEMOVE`・`WM_LBUTTONUP` を受け取る）、
/// 行の絵を出す。
pub(super) fn start_drag(hwnd: HWND, ctx: &WindowCtx, drag: RowDrag, look: &DragLook) {
    ctx.row_drag.set(Some(drag));
    unsafe {
        SetCapture(hwnd);
    }
    set_drag_cursor(false);
    let mut cursor = POINT::default();
    if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
        show_drag_image(hwnd, ctx, look, cursor);
    }
}

/// ドラッグ中の行の絵の文字の幅の上限と、カーソルから右へずらす量（96 DPI 基準の px）。
pub(super) const DRAG_LABEL_MAX: i32 = 240;
pub(super) const DRAG_IMAGE_OFFSET_X: i32 = 16;

/// ドラッグ中の行の絵の中身: アイコン、サムネイルを持つ項目（読み込んであれば、アイコンの代わりに描く）、名前。
pub(super) struct DragLook {
    icon: HICON,
    thumb: Option<Uuid>,
    label: String,
}

/// ドラッグ中の行の絵を描く: 選んだ行と同じ色の地に、アイコン（`look.thumb` のサムネイルを読み込んであれば
/// それ）と太字の名前を1行で。寸法は一覧の行と同じ（`Metrics`）で、名前の幅は `DRAG_LABEL_MAX` まで（長ければ
/// 末尾を省く）。ビットマップとその大きさを返す。借用はこの中だけ。
pub(super) unsafe fn render_drag_image(hwnd: HWND, ctx: &WindowCtx, look: &DragLook) -> Option<(HBITMAP, i32, i32)> {
    let view = ctx.view.borrow();
    let m = ctx.metrics.borrow();
    let (icon, pad) = (m.icon_size, m.pad);
    unsafe {
        let max_label = crate::menu_tooltip::scale_for_dpi(DRAG_LABEL_MAX, GetDpiForWindow(hwnd));
        let screen = GetDC(Some(hwnd));
        let mem = CreateCompatibleDC(Some(screen));
        let old_font = SelectObject(mem, m.bold_font.into());
        let mut label: Vec<u16> = look.label.encode_utf16().collect();
        let label_width = if label.is_empty() {
            0
        } else {
            let mut rc = RECT::default();
            DrawTextW(mem, &mut label, &mut rc, DT_SINGLELINE | DT_NOPREFIX | DT_CALCRECT);
            (rc.right - rc.left).min(max_label)
        };
        let width = pad * 2 + icon + if label_width > 0 { pad + label_width } else { 0 };
        let height = icon + pad * 2;
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        ReleaseDC(Some(hwnd), screen);
        if bitmap.is_invalid() {
            SelectObject(mem, old_font);
            let _ = DeleteDC(mem);
            return None;
        }
        let old_bitmap = SelectObject(mem, bitmap.into());
        FillRect(mem, &RECT { left: 0, top: 0, right: width, bottom: height }, GetSysColorBrush(COLOR_HIGHLIGHT));
        match look.thumb.and_then(|id| view.thumbs.get(&id)) {
            // サムネイルは長辺 icon に収めてあるので、アイコンの枠の中央に原寸で描く（一覧の行と同じ）
            Some(Some(bmp)) => {
                bmp.draw(mem, pad + (icon - bmp.width) / 2, pad + (icon - bmp.height) / 2, bmp.width, bmp.height)
            }
            _ => {
                let _ = DrawIconEx(mem, pad, pad, look.icon, icon, icon, 0, None, DI_NORMAL);
            }
        }
        SetBkMode(mem, TRANSPARENT);
        SetTextColor(mem, windows::Win32::Foundation::COLORREF(GetSysColor(COLOR_HIGHLIGHTTEXT)));
        let mut rc = RECT { left: pad * 2 + icon, top: 0, right: width - pad, bottom: height };
        draw_text(mem, &look.label, &mut rc, DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | DT_VCENTER);
        SelectObject(mem, old_bitmap);
        SelectObject(mem, old_font);
        let _ = DeleteDC(mem);
        Some((bitmap, width, height))
    }
}

/// 行の絵の左上（画面座標）: カーソルの右へ `DRAG_IMAGE_OFFSET_X`、下へ行の高さの半分と余白。一覧の行の間の線は
/// カーソルから行の高さの半分（と線の太さ）までの所に出るので、絵がその線に重ならないようにする。
pub(super) fn drag_image_origin(hwnd: HWND, ctx: &WindowCtx, cursor: POINT) -> (i32, i32) {
    let m = ctx.metrics.borrow();
    let dx = crate::menu_tooltip::scale_for_dpi(DRAG_IMAGE_OFFSET_X, unsafe { GetDpiForWindow(hwnd) });
    (cursor.x + dx, cursor.y + m.row_height / 2 + m.pad)
}

/// 行の絵を、カーソル（画面座標）の右下に出す。作れなければ出さずにドラッグを続ける。
pub(super) fn show_drag_image(hwnd: HWND, ctx: &WindowCtx, look: &DragLook, cursor: POINT) {
    hide_drag_image(ctx);
    let Some((bitmap, width, height)) = (unsafe { render_drag_image(hwnd, ctx, look) }) else {
        return;
    };
    let (x, y) = drag_image_origin(hwnd, ctx, cursor);
    if let Some(image) = crate::native::drag_image::show(hwnd, bitmap, width, height, x, y) {
        ctx.drag_image.set(image.0 as isize);
    }
}

/// 行の絵を、カーソル（ウィンドウのクライアント座標）に合わせて動かす。
pub(super) fn move_drag_image(hwnd: HWND, ctx: &WindowCtx, x: i32, y: i32) {
    let image = ctx.drag_image.get();
    if image == 0 {
        return;
    }
    let mut cursor = POINT { x, y };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut cursor);
    }
    let (x, y) = drag_image_origin(hwnd, ctx, cursor);
    crate::native::drag_image::move_to(HWND(image as *mut _), x, y);
}

/// 行の絵を消す。出していなければ何もしない（ドラッグの終わり方が重なっても、破棄は1回だけ）。
pub(super) fn hide_drag_image(ctx: &WindowCtx) {
    let image = ctx.drag_image.replace(0);
    if image != 0 {
        crate::native::drag_image::destroy(HWND(image as *mut _));
    }
}

/// ドラッグ中にマウスが動いた（ウィンドウのクライアント座標）: 落とす先を決め直し、変わったらマークを出し直す。ツリーの
/// 強調は変わらなくても付け直す（ドラッグの間に起床でツリーが作り直されると消えるため）。
pub(super) fn drag_row_to(hwnd: HWND, ctx: &WindowCtx, x: i32, y: i32) {
    let Some(drag) = ctx.row_drag.get() else {
        return;
    };
    move_drag_image(hwnd, ctx, x, y);
    let mark = unsafe { drop_mark_at(hwnd, ctx, &drag, POINT { x, y }) };
    if mark != drag.mark {
        ctx.row_drag.set(Some(RowDrag { mark, ..drag }));
        unsafe {
            refresh_drop_mark(hwnd, ctx, drag.mark, false);
            refresh_drop_mark(hwnd, ctx, mark, true);
        }
    } else if matches!(mark, Some(DropMark::Tree(_))) {
        unsafe { refresh_drop_mark(hwnd, ctx, mark, true) };
    }
    set_drag_cursor(mark.is_some());
}

/// ドラッグ中にマウスを離した（ウィンドウのクライアント座標）: マークを消してマウスを放し、落とせる所ならハンドラへ移動・
/// ピン留めを伝える（落とす先は離した位置で決め直す）。
pub(super) fn finish_row_drag(hwnd: HWND, ctx: &WindowCtx, x: i32, y: i32) {
    let Some(drag) = ctx.row_drag.get() else {
        return;
    };
    let mark = unsafe { drop_mark_at(hwnd, ctx, &drag, POINT { x, y }) };
    // フラグを先に下ろす（放すと WM_CAPTURECHANGED が来る）。行の絵はハンドラへ伝える前に消す
    ctx.row_drag.set(None);
    hide_drag_image(ctx);
    unsafe {
        refresh_drop_mark(hwnd, ctx, drag.mark, false);
        if GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
    }
    if let Some(command) = mark.and_then(|mark| drag.command(mark)) {
        let handler = Rc::clone(&ctx.handler);
        handler.on_row_command(hwnd, drag.target, command);
    }
}

/// ドラッグを取り消す（Esc・マウスを失った・隠す・終了）。マークと行の絵を消し、まだ捕まえていればマウスを放す（右
/// ボタンでの取り消しの後、右ボタンを離すのを待っている間も放す）。どちらでもなければ何もしない。
pub(super) fn cancel_row_drag(hwnd: HWND, ctx: &WindowCtx) {
    let drag = ctx.row_drag.take();
    let waiting = ctx.row_drag_right_up.replace(false);
    hide_drag_image(ctx);
    if drag.is_none() && !waiting {
        return;
    }
    unsafe {
        if let Some(drag) = drag {
            refresh_drop_mark(hwnd, ctx, drag.mark, false);
        }
        if GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
    }
}

/// ドラッグ中に右ボタンを押した: ドラッグを取り消してマークと行の絵を消す。マウスは右ボタンを離すまで捕まえたままに
/// し、離す操作はウィンドウが受け取って捨てる（`WM_RBUTTONUP`）。すぐに放すと、離す操作が下の一覧・ツリーへ届き、右クリック
/// のメニューが出うるため。ドラッグしていなければ何もしない（false）。
pub(super) fn cancel_row_drag_by_right_button(hwnd: HWND, ctx: &WindowCtx) -> bool {
    let Some(drag) = ctx.row_drag.take() else {
        return false;
    };
    ctx.row_drag_right_up.set(true);
    hide_drag_image(ctx);
    unsafe {
        refresh_drop_mark(hwnd, ctx, drag.mark, false);
    }
    set_drag_cursor(true);
    true
}
