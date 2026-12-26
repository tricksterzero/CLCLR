//! 一覧の行とツリーの右クリックメニュー（作る・出す・選んだコマンドの解釈）。

use super::*;

/// 右クリックメニューのコマンド ID。テキスト変換は `MENU_TRANSFORM_BASE` + `TextTransform::ALL` の添字、
/// ピン留めの入れる先（「ピン留めに追加」「移動」の子メニュー）は `MENU_TARGET_BASE` + `RowMenu::pin_targets`
/// の添字（テキスト変換の範囲と重ならない）。
pub(super) const MENU_SEND: usize = 1;
pub(super) const MENU_PIN: usize = 2;
pub(super) const MENU_OPEN_IMAGE: usize = 3;
pub(super) const MENU_DELETE: usize = 4;
pub(super) const MENU_RENAME: usize = 5;
pub(super) const MENU_OPEN_IMAGE_LOCATION: usize = 6;
pub(super) const MENU_MOVE_UP: usize = 7;
pub(super) const MENU_MOVE_DOWN: usize = 8;
pub(super) const MENU_SEND_TEXT_ONLY: usize = 9;
pub(super) const MENU_TRANSFORM_BASE: usize = 100;
pub(super) const MENU_TARGET_BASE: usize = 1000;
/// `TrackPopupMenu` が返すコマンド ID は 16 ビットに収める
pub(super) const MENU_TARGET_MAX: usize = u16::MAX as usize;

/// 入れる先の子メニューに、`pin_targets` をツリーの線（`PinTarget::guide`。自前描画で行の高さいっぱいに
/// 描く）を付けて並べる（名前の `&` は `&&` にする）。`current` の所は灰色。ID が 16 ビットを超える分は出さない。
pub(super) fn append_pin_targets(menu: &mut PopupMenu, sub: HMENU, spec: &RowMenu, current: Option<Option<Uuid>>) {
    for (i, target) in spec.pin_targets.iter().enumerate() {
        let Some(id) = MENU_TARGET_BASE.checked_add(i).filter(|id| *id <= MENU_TARGET_MAX) else {
            break;
        };
        let text = menu_draw::escape_menu_text(&target.title);
        let flags = if current == Some(target.folder) { MF_STRING | MF_GRAYED } else { MF_STRING };
        menu.append_guided_command(sub, id, &text, flags, &target.guide);
    }
}

/// 「上へ」「下へ」を足す（`spec.reorder` があるときだけ。先頭・末尾で選べない方は灰色）。
pub(super) fn append_reorder(menu: &mut PopupMenu, root: HMENU, spec: &RowMenu) {
    if let Some(reorder) = spec.reorder {
        let flags = |enabled: bool| if enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
        menu.append_command(root, MENU_MOVE_UP, "上へ", flags(reorder.up), None);
        menu.append_command(root, MENU_MOVE_DOWN, "下へ", flags(reorder.down), None);
    }
}

/// 右クリックメニューを作る（自前描画で、`dpi` はメニューを出す位置のモニターの DPI）。
/// フォルダがあれば、履歴の行の「ピン留めに追加」は入れる先の子メニューにし、ピン留めの行には「移動」の
/// 子メニューを出す。フォルダの行は「開く」・「移動」（ほかに入れる先のフォルダがあるとき）・並べ替え・
/// 「名前の変更...」・「削除...」だけ。破棄は戻り値の `PopupMenu` の破棄（子メニューごと）。
pub(super) fn build_row_menu(spec: &RowMenu, dpi: u32) -> WinResult<PopupMenu> {
    let mut menu = PopupMenu::new(dpi, None)?;
    let root = menu.handle();
    let has_folders = spec.pin_targets.len() > 1;
    let append_move = |menu: &mut PopupMenu| {
        if has_folders
            && let Some(current) = spec.current
            && let Some(sub) = menu.add_submenu("移動", None)
        {
            append_pin_targets(menu, sub, spec, Some(current));
        }
    };
    if spec.folder {
        menu.append_command(root, MENU_SEND, "開く", MF_STRING, None);
        append_move(&mut menu);
        append_reorder(&mut menu, root, spec);
        menu.append_command(root, MENU_RENAME, "名前の変更...", MF_STRING, None);
        menu.append_command(root, MENU_DELETE, "削除...", MF_STRING, None);
        return Ok(menu);
    }
    menu.append_command(root, MENU_SEND, "クリップボードへ送る", MF_STRING, None);
    if spec.can_send_text_only {
        menu.append_command(root, MENU_SEND_TEXT_ONLY, "テキストだけで送る", MF_STRING, None);
    }
    if spec.can_pin {
        if has_folders {
            if let Some(sub) = menu.add_submenu("ピン留めに追加", None) {
                append_pin_targets(&mut menu, sub, spec, None);
            }
        } else {
            menu.append_command(root, MENU_PIN, "ピン留めに追加", MF_STRING, None);
        }
    }
    append_move(&mut menu);
    append_reorder(&mut menu, root, spec);
    // ピン留めの行の名前の変更（名前を聞くダイアログを出す）
    if spec.current.is_some() {
        menu.append_command(root, MENU_RENAME, "名前の変更...", MF_STRING, None);
    }
    if spec.has_image {
        menu.append_command(root, MENU_OPEN_IMAGE, "画像を関連付けで開く", MF_STRING, None);
        // 一時フォルダに書き出したコピーを選んだ状態でフォルダを開く
        menu.append_command(root, MENU_OPEN_IMAGE_LOCATION, "画像を書き出してフォルダで表示", MF_STRING, None);
    }
    if spec.has_text
        && let Some(sub) = menu.add_submenu("テキスト変換", None)
    {
        for (i, transform) in TextTransform::ALL.iter().enumerate() {
            menu.append_command(sub, MENU_TRANSFORM_BASE + i, transform.label(), MF_STRING, None);
        }
    }
    menu.append_command(root, MENU_DELETE, "削除", MF_STRING, None);
    Ok(menu)
}

/// 右クリックメニューのコマンド ID から操作へ（0・知らない ID・灰色の「上へ」「下へ」は None）。入れる先の
/// ID は、メニューを作ったときと同じ `spec` の `pin_targets` で引く（ピン留めの行なら移動、履歴の行ならピン留め）。
pub(super) fn row_command(id: usize, spec: &RowMenu) -> Option<RowCommand> {
    match id {
        MENU_SEND => Some(RowCommand::Send),
        MENU_SEND_TEXT_ONLY if spec.can_send_text_only => Some(RowCommand::SendTextOnly),
        MENU_PIN => Some(RowCommand::Pin(None)),
        MENU_OPEN_IMAGE => Some(RowCommand::OpenImage),
        MENU_OPEN_IMAGE_LOCATION => Some(RowCommand::OpenImageLocation),
        MENU_DELETE => Some(RowCommand::Delete),
        MENU_RENAME if spec.current.is_some() || spec.folder => Some(RowCommand::Rename),
        MENU_MOVE_UP if spec.reorder.is_some_and(|r| r.up) => Some(RowCommand::Reorder(Direction::Up)),
        MENU_MOVE_DOWN if spec.reorder.is_some_and(|r| r.down) => Some(RowCommand::Reorder(Direction::Down)),
        _ if id >= MENU_TARGET_BASE => {
            let target = spec.pin_targets.get(id - MENU_TARGET_BASE)?;
            Some(if spec.current.is_some() { RowCommand::Move(target.folder) } else { RowCommand::Pin(target.folder) })
        }
        _ => id
            .checked_sub(MENU_TRANSFORM_BASE)
            .and_then(|i| TextTransform::ALL.get(i))
            .map(|t| RowCommand::Transform(*t)),
    }
}

/// 右クリックメニューを `point`（画面座標）に出し、選ばれたコマンド ID を返す（閉じただけなら 0）。モーダルループの間は
/// `menu_open` を立てる（戻るときに必ず下ろす）。
pub(super) fn track_menu(hwnd: HWND, ctx: &WindowCtx, menu: &PopupMenu, point: POINT) -> usize {
    let _busy = BusyGuard::enter(&ctx.menu_open);
    unsafe { TrackPopupMenu(menu.handle(), TPM_RETURNCMD | TPM_RIGHTBUTTON, point.x, point.y, Some(0), hwnd, None) }.0
        as usize
}

/// `WM_CONTEXTMENU` を出したコントロール `from` に合う右クリックメニュー（一覧は `show_row_menu`、ツリーは
/// `show_tree_menu`）を出す。処理したら true、ほかのコントロールのもの（既定の処理へ渡す）なら false。
pub(super) unsafe fn show_context_menu(hwnd: HWND, ctx: &WindowCtx, from: HWND, lparam: LPARAM) -> bool {
    unsafe {
        if GetDlgItem(Some(hwnd), ID_LIST).is_ok_and(|list| from == list) {
            // ツリーで押したまま一覧の上で離した分がここへ来たら（ツリーがマウスを捕まえ
            // 損ねた場合）、一覧の右クリックとして扱わない。キーボード（-1, -1）は扱う
            if lparam.0 as u32 == u32::MAX || ctx.tree_rpress.take().is_none() {
                show_row_menu(hwnd, ctx, from, lparam);
            }
            return true;
        }
        if GetDlgItem(Some(hwnd), ID_TREE).is_ok_and(|tree| from == tree) {
            show_tree_menu(hwnd, ctx, from, lparam);
            return true;
        }
        false
    }
}

/// 一覧の `WM_CONTEXTMENU`（右クリック・Shift+F10・アプリケーションキー）で、行の右クリック
/// メニューを出す。マウスなら右クリックした行を先に選び、行の無い所ならメニューを
/// 出さない。キーボード（座標が -1, -1）なら選んでいる先頭の行の位置に出す。
/// 選ばれた操作は、メニューが閉じた後にハンドラへ伝える（`TPM_RETURNCMD`）。メニューの
/// モーダルループの間は `menu_open` を立て、`ViewState` の借用を持たない（モーダルの間は
/// ウィンドウのプロシージャが再入するため）。
pub(super) unsafe fn show_row_menu(hwnd: HWND, ctx: &WindowCtx, list: HWND, lparam: LPARAM) {
    unsafe {
        // ツリーの名前の編集の後始末が済むまでは出さない（一覧の右クリックでフォーカスが移って
        // 編集が終わった直後など）。確認ダイアログの表示中も出さない（ツリーの側と同じ）
        if !can_open_dialog(ctx) {
            return;
        }
        let (x, y) = mouse_point(lparam);
        let (index, point) = if x == -1 && y == -1 {
            let Some(index) = selected_index(list) else {
                return;
            };
            SendMessageW(list, LVM_ENSUREVISIBLE, Some(WPARAM(index)), Some(LPARAM(0)));
            let rc = list_item_rect(list, index);
            let pad = ctx.metrics.borrow().pad;
            let mut point = POINT { x: rc.left + pad, y: rc.bottom };
            let _ = ClientToScreen(list, &mut point);
            (index, point)
        } else {
            let mut hit = LVHITTESTINFO { pt: POINT { x, y }, ..Default::default() };
            let _ = ScreenToClient(list, &mut hit.pt);
            let Ok(index) = usize::try_from(
                SendMessageW(list, LVM_HITTEST, Some(WPARAM(0)), Some(LPARAM(&mut hit as *mut _ as isize))).0,
            ) else {
                return;
            };
            // 右クリックした行だけを選ぶ（選択の変化はいつもどおりハンドラへ伝わる）
            set_item_state(list, -1, 0);
            set_item_state(list, index as i32, LVIS_SELECTED.0 | LVIS_FOCUSED.0);
            (index, POINT { x, y })
        };
        let Some(target) = ctx.view.borrow().rows.get(index).map(Row::target) else {
            return;
        };
        let handler = Rc::clone(&ctx.handler);
        let Some(spec) = handler.row_menu(target) else {
            return;
        };
        // メニュー全体を、出す位置のモニターの DPI で描く（ウィンドウの DPI とは違うことがある）
        let Ok(menu) = build_row_menu(&spec, dpi::dpi_at_point(point.x, point.y)) else {
            return;
        };
        let command = track_menu(hwnd, ctx, &menu, point);
        // メニュー（子メニューごと）を破棄してから、項目の描画の材料を解放する
        drop(menu);
        // メニューの表示中に保留した処理（失敗の通知など）を、閉じた後の起床で行わせる
        post_wake(hwnd);
        match row_command(command, &spec) {
            // 名前はメニューが閉じた後にダイアログで聞く（`menu_open` は下りている）
            Some(RowCommand::Rename) => rename_pinned_row(hwnd, ctx, target),
            // フォルダの行の「開く」と、確認してからの削除
            Some(RowCommand::Send) if target.folder => activate_row(hwnd, ctx, target),
            Some(RowCommand::Delete) if target.folder => delete_row(hwnd, ctx, target),
            Some(command) => handler.on_row_command(hwnd, target, command),
            None => {}
        }
    }
}

/// ツリーの右クリックメニューのコマンド ID。
pub(super) const TREE_MENU_CLEAR_HISTORY: usize = 1;
pub(super) const TREE_MENU_DELETE_FOLDER: usize = 2;
pub(super) const TREE_MENU_CREATE_FOLDER: usize = 3;
pub(super) const TREE_MENU_RENAME_FOLDER: usize = 4;

/// ツリーの右クリックメニューを作る（自前描画。`dpi` はメニューを出す位置のモニターの DPI）。
pub(super) fn build_tree_menu(spec: &TreeMenu, dpi: u32) -> WinResult<PopupMenu> {
    let mut menu = PopupMenu::new(dpi, None)?;
    let root = menu.handle();
    match spec {
        TreeMenu::History => menu.append_command(root, TREE_MENU_CLEAR_HISTORY, "履歴のクリア...", MF_STRING, None),
        TreeMenu::PinnedRoot => menu.append_command(root, TREE_MENU_CREATE_FOLDER, "フォルダの作成", MF_STRING, None),
        TreeMenu::PinnedFolder { .. } => {
            menu.append_command(root, TREE_MENU_CREATE_FOLDER, "フォルダの作成", MF_STRING, None);
            menu.append_command(root, TREE_MENU_RENAME_FOLDER, "名前の変更", MF_STRING, None);
            menu.append_separator(root);
            menu.append_command(root, TREE_MENU_DELETE_FOLDER, "削除...", MF_STRING, None);
        }
    }
    Ok(menu)
}

/// ツリーの項目の文字の部分の矩形（ツリーのクライアント座標）。TVM_GETITEMRECT は、渡す RECT の先頭に
/// 項目のハンドルを置く（RECT は 4 バイト境界なので、整列を仮定せずに書く）。取れなければ None（そのとき
/// RECT には矩形が入らない。Microsoft Learn の TVM_GETITEMRECT の説明）。
pub(super) unsafe fn tree_item_rect(tree: HWND, item: HTREEITEM) -> Option<RECT> {
    let mut rc = RECT::default();
    let ok = unsafe {
        std::ptr::write_unaligned(&mut rc as *mut RECT as *mut isize, item.0);
        SendMessageW(tree, TVM_GETITEMRECT, Some(WPARAM(1)), Some(LPARAM(&mut rc as *mut _ as isize))).0
    };
    (ok != 0).then_some(rc)
}

/// ツリーの項目の表示対象（lParam に置いた `tree_tokens` の添字から引く）。
pub(super) unsafe fn tree_item_source(ctx: &WindowCtx, tree: HWND, item: HTREEITEM) -> Option<Source> {
    let mut tv = TVITEMW { mask: TVIF_HANDLE | TVIF_PARAM, hItem: item, ..Default::default() };
    let ok = unsafe { SendMessageW(tree, TVM_GETITEMW, None, Some(LPARAM(&mut tv as *mut _ as isize))).0 };
    if ok == 0 {
        return None;
    }
    ctx.view.borrow().tree_tokens.get(tv.lParam.0 as usize).copied()
}

/// ツリーの `WM_CONTEXTMENU`（右クリック・Shift+F10・アプリケーションキー）で、項目の右クリック
/// メニューを出す。マウスなら右クリックした項目が対象で、選択
/// （表示元）は変えず、メニューの間だけその項目を強調する（C 版と同じ見え方。一覧を入れ替えない）。
/// 項目の無い所ならメニューを出さない。キーボード（座標が -1, -1）なら選んでいる項目が対象。
/// 削除を伴う操作は、メニューが閉じた後に確認を出し、「削除」のときだけハンドラへ伝える。
/// モーダルの扱いは `show_row_menu` と同じ。
pub(super) unsafe fn show_tree_menu(hwnd: HWND, ctx: &WindowCtx, tree: HWND, lparam: LPARAM) {
    unsafe {
        if !can_open_dialog(ctx) {
            return;
        }
        let (x, y) = mouse_point(lparam);
        let (item, point, by_mouse) = if x == -1 && y == -1 {
            let item = tree_next_item(tree, TVGN_CARET, HTREEITEM(0));
            if item.0 == 0 {
                return;
            }
            SendMessageW(tree, TVM_ENSUREVISIBLE, None, Some(LPARAM(item.0)));
            let Some(rc) = tree_item_rect(tree, item) else {
                return;
            };
            let mut point = POINT { x: rc.left, y: rc.bottom };
            let _ = ClientToScreen(tree, &mut point);
            (item, point, false)
        } else {
            let mut client = POINT { x, y };
            let _ = ScreenToClient(tree, &mut client);
            let item = tree_item_at_point(tree, client);
            if item.0 == 0 {
                return;
            }
            (item, POINT { x, y }, true)
        };
        let Some(source) = tree_item_source(ctx, tree, item) else {
            return;
        };
        let handler = Rc::clone(&ctx.handler);
        let Some(spec) = handler.tree_menu(source) else {
            return;
        };
        let Ok(menu) = build_tree_menu(&spec, dpi::dpi_at_point(point.x, point.y)) else {
            return;
        };
        if by_mouse {
            // メニューの間にツリーが作り直されたら、`set_tree` がこの表示対象の新しい項目へ付け直す
            ctx.tree_hilite.set(Some(source));
            select_tree_item(tree, TVGN_DROPHILITE, item);
        }
        let command = track_menu(hwnd, ctx, &menu, point);
        // 強調を外す（今の項目がどれでも、外すだけなので古いハンドルは使わない）
        if by_mouse {
            ctx.tree_hilite.set(None);
            select_tree_item(tree, TVGN_DROPHILITE, HTREEITEM(0));
        }
        drop(menu);
        // メニューの表示中に保留した処理（失敗の通知など）を、閉じた後の起床で行わせる
        post_wake(hwnd);
        match (command, &spec) {
            (TREE_MENU_CLEAR_HISTORY, TreeMenu::History) => {
                if confirm_clear_history(hwnd, ctx) {
                    handler.on_tool_command(hwnd, ToolCommand::ClearHistory);
                }
            }
            // 確認に出す名前・件数は、メニューを出したときの ID で、確認の直前に取り直す
            (TREE_MENU_DELETE_FOLDER, TreeMenu::PinnedFolder { id, .. }) => delete_folder_after_confirm(hwnd, ctx, *id),
            (TREE_MENU_CREATE_FOLDER, TreeMenu::PinnedRoot) => {
                begin_edit(hwnd, ctx, EditTarget::Create { parent: None })
            }
            (TREE_MENU_CREATE_FOLDER, TreeMenu::PinnedFolder { id, .. }) => {
                begin_edit(hwnd, ctx, EditTarget::Create { parent: Some(*id) })
            }
            (TREE_MENU_RENAME_FOLDER, TreeMenu::PinnedFolder { id, .. }) => {
                begin_edit(hwnd, ctx, EditTarget::Rename { id: *id })
            }
            _ => {}
        }
    }
}
