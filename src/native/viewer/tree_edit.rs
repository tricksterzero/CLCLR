//! ビューアのツリーの名前の編集（ピン留めのフォルダの名前の変更と、フォルダの作成）。

use super::*;

/// ツリーの仮の項目（フォルダの作成で名前を入れる間だけ置く）の lParam。`tree_tokens` に無いので、
/// 表示元として扱われない。
pub(super) const TEMP_TOKEN: usize = usize::MAX;
/// 仮の項目の最初の名前。
pub(super) const NEW_FOLDER_LABEL: &str = "新しいフォルダ";

/// ツリーの名前の編集の対象。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EditTarget {
    /// ピン留めのフォルダの名前の変更
    Rename { id: Uuid },
    /// `parent`（None はピン留めの根）の中にフォルダを作る（名前は仮の項目で入れる）
    Create { parent: Option<Uuid> },
}

/// ツリーの名前の編集の状態。`None` 以外の間は、ツリーの作り直しを保留し、新しい編集・
/// 右クリックメニュー・確認ダイアログ・失敗の通知を止め、選択の変化を表示元の切り替えとして伝えない。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EditState {
    None,
    /// `TVM_EDITLABEL` を送る前から、`TVN_BEGINLABELEDIT` が来るまで（取り消しのフラグは `TreeEdit::cancel`）
    Starting(EditTarget),
    Editing(EditTarget),
    /// `TVN_ENDLABELEDIT`（または開始の失敗）から、後始末（`WM_APP_EDIT_DONE`）が終わるまで
    Finishing,
}

/// ツリーの名前の編集の状態と、編集の間に覚えておくもの（`WindowCtx::edit`）。
pub(super) struct TreeEdit {
    pub(super) state: Cell<EditState>,
    /// 編集を始めている途中（`Starting`）に隠す・終了の要求が来たフラグ。`begin_edit` の最初に下ろし、
    /// `begin_edit` から戻るまで保持する（`accept_edit` も見る）
    pub(super) cancel: Cell<bool>,
    /// 編集を始めたときに選んでいた表示元（後始末で選び直す候補）
    restore: Cell<Option<Source>>,
    /// 編集の間にユーザーがマウス・キーボードで選んだ表示元（編集を終わらせたクリックなど。後始末で採る）
    pub(super) user_choice: Cell<Option<Source>>,
    /// 作成の仮の項目（`HTREEITEM` の値。0 は無し）
    temp: Cell<isize>,
    /// 編集の結果（対象と、確定なら入力した文字）。`finish_edit` が置き、後始末が取り出す
    pub(super) done: RefCell<Option<(EditTarget, Option<String>)>>,
    /// 編集の間に保留したツリーの構成と、アプリが選ぶように指定した表示元（最後のものだけ）
    pub(super) pending_tree: RefCell<Option<(Vec<TreeNode>, Source)>>,
}

impl TreeEdit {
    pub(super) fn new() -> Self {
        TreeEdit {
            state: Cell::new(EditState::None),
            cancel: Cell::new(false),
            restore: Cell::new(None),
            user_choice: Cell::new(None),
            temp: Cell::new(0),
            done: RefCell::new(None),
            pending_tree: RefCell::new(None),
        }
    }

    /// 名前の編集中か（始めている途中と、後始末が終わるまでを含む）。
    pub(super) fn is_active(&self) -> bool {
        self.state.get() != EditState::None
    }
}

/// テストだけで差し込む仕掛けの関数（名前の編集を始める途中の決まった所で呼ぶ）。
#[cfg(test)]
pub(super) type EditHook = Box<dyn Fn(HWND, &'static str)>;

#[cfg(test)]
thread_local! {
    /// テストだけで差し込む仕掛け（名前の編集を始める途中の決まった所で呼ぶ。`edit_hook`）
    pub(super) static EDIT_HOOK: RefCell<Option<EditHook>> = RefCell::new(None);
}

/// テストの仕掛け（`EDIT_HOOK`）を呼ぶ。テスト以外では何もしない。
fn edit_hook(hwnd: HWND, point: &'static str) {
    #[cfg(test)]
    EDIT_HOOK.with(|hook| {
        if let Some(f) = hook.borrow().as_ref() {
            f(hwnd, point);
        }
    });
    #[cfg(not(test))]
    let _ = (hwnd, point);
}

/// ツリーの名前の編集を始める。ほかの編集・メニュー・確認ダイアログの表示中は
/// 始めない。名前の変更は対象のフォルダの項目、作成は親の項目の子の末尾に仮の項目（`TEMP_TOKEN`）を
/// 挿入してその項目を編集する。取り消しのフラグ（`TreeEdit::cancel`）はここから戻るまで保持し、ツリーへ
/// フォーカスを移した後・`TVN_BEGINLABELEDIT` で確かめる。後始末の投稿は `finish_edit` だけが行う。
pub(super) unsafe fn begin_edit(hwnd: HWND, ctx: &WindowCtx, target: EditTarget) {
    unsafe {
        if ctx.edit.is_active() || ctx.menu_open.get() || dialog_active(ctx) {
            return;
        }
        let Ok(tree) = GetDlgItem(Some(hwnd), ID_TREE) else {
            return;
        };
        let restore = selected_tree_source(ctx, tree);
        let item = match target {
            EditTarget::Rename { id } => find_tree_item(ctx, tree, Source::Pinned(Some(id))),
            EditTarget::Create { parent } => {
                find_tree_item(ctx, tree, Source::Pinned(parent)).and_then(|parent_item| {
                    let image = tree_image(Source::Pinned(Some(Uuid::nil())));
                    let temp = insert_tree_item(tree, parent_item, NEW_FOLDER_LABEL, image, TEMP_TOKEN);
                    if temp.0 == 0 {
                        return None;
                    }
                    SendMessageW(tree, TVM_EXPAND, Some(WPARAM(TVE_EXPAND.0 as usize)), Some(LPARAM(parent_item.0)));
                    SendMessageW(tree, TVM_ENSUREVISIBLE, None, Some(LPARAM(temp.0)));
                    ctx.edit.temp.set(temp.0);
                    Some(temp)
                })
            }
        };
        let Some(item) = item else {
            return;
        };
        ctx.edit.cancel.set(false);
        ctx.edit.user_choice.set(None);
        ctx.edit.restore.set(restore);
        ctx.edit.state.set(EditState::Starting(target));
        // TVM_EDITLABEL の前にツリーへフォーカスを移す（Microsoft Learn の TreeView_EditLabel）
        let _ = SetFocus(Some(tree));
        edit_hook(hwnd, "after_focus");
        if ctx.edit.cancel.get() {
            finish_edit(hwnd, ctx, None);
            return;
        }
        let edit = SendMessageW(tree, TVM_EDITLABELW, None, Some(LPARAM(item.0))).0;
        match ctx.edit.state.get() {
            // 始まらなかった（TVN_BEGINLABELEDIT が来なかった、または来て断った。断ったときは
            // TVN_ENDLABELEDIT が来ない。実機で確かめた）
            EditState::Starting(_) if edit == 0 => finish_edit(hwnd, ctx, None),
            // 防御の分岐（今の規則では、フラグが立っていれば TVN_BEGINLABELEDIT で断るので、通常は起きない）
            EditState::Editing(_) if ctx.edit.cancel.get() => {
                SendMessageW(tree, TVM_ENDEDITLABELNOW, Some(WPARAM(1)), None);
            }
            _ => {}
        }
    }
}

/// `TVN_BEGINLABELEDIT` に答える: 編集を始めてよいか。よいのは `begin_edit` が始めた（`Starting`）ときだけで、
/// 取り消しのフラグが立っていれば断る（このとき `TVN_ENDLABELEDIT` は来ない）。文字のクリックで始まる編集も断る。
pub(super) fn accept_edit(hwnd: HWND, ctx: &WindowCtx) -> bool {
    let EditState::Starting(target) = ctx.edit.state.get() else {
        return false;
    };
    edit_hook(hwnd, "before_begin");
    if ctx.edit.cancel.get() {
        return false;
    }
    ctx.edit.state.set(EditState::Editing(target));
    true
}

/// 名前の編集を終わらせ、後始末を投げる。`Starting`・`Editing` から `Finishing` へ変えるのはここだけで、
/// ほかの状態から呼ばれたら何もしない（開始の失敗と `TVN_ENDLABELEDIT` が重なっても、後始末は一度だけ）。
/// `text` は確定なら入力した文字、取り消しなら None。
pub(super) fn finish_edit(hwnd: HWND, ctx: &WindowCtx, text: Option<String>) {
    let target = match ctx.edit.state.get() {
        EditState::Starting(target) | EditState::Editing(target) => target,
        EditState::None | EditState::Finishing => return,
    };
    ctx.edit.state.set(EditState::Finishing);
    *ctx.edit.done.borrow_mut() = Some((target, text));
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_APP_EDIT_DONE, WPARAM(0), LPARAM(0));
    }
}

/// 隠す・終了の要求で名前の編集を取り消す（`cancel_modal` から）。始めている途中ならフラグを立て（`begin_edit`・
/// `TVN_BEGINLABELEDIT` が見る）、編集中なら取り消す（後始末は `TVN_ENDLABELEDIT` → `finish_edit`）。
pub(super) fn cancel_edit(hwnd: HWND, ctx: &WindowCtx) {
    match ctx.edit.state.get() {
        EditState::Starting(_) => ctx.edit.cancel.set(true),
        EditState::Editing(_) => unsafe {
            if let Ok(tree) = GetDlgItem(Some(hwnd), ID_TREE) {
                SendMessageW(tree, TVM_ENDEDITLABELNOW, Some(WPARAM(1)), None);
            }
        },
        EditState::None | EditState::Finishing => {}
    }
}

/// `IsDialogMessageW` が Enter・Esc から作った `IDOK`・`IDCANCEL` で、名前の編集を確定・取り消しする
/// （編集中の Enter・Esc は編集欄に届かない。実機で確かめた）。始めている途中・後始末を待つ間は何も
/// しないが、true を返して一覧への送出・検索欄の消去へは流さない。編集して
/// いなければ false。
pub(super) fn end_edit_by_key(hwnd: HWND, ctx: &WindowCtx, cancel: bool) -> bool {
    match ctx.edit.state.get() {
        EditState::None => false,
        EditState::Editing(_) => {
            unsafe {
                if let Ok(tree) = GetDlgItem(Some(hwnd), ID_TREE) {
                    SendMessageW(tree, TVM_ENDEDITLABELNOW, Some(WPARAM(cancel as usize)), None);
                }
            }
            true
        }
        EditState::Starting(_) | EditState::Finishing => true,
    }
}

/// 名前の編集の後始末（`WM_APP_EDIT_DONE`）。初めから終わりまで選択の通知を止め、仮の項目を
/// 消し、表示元を選び（編集を終わらせたユーザーの選択 → 保留の `selected` → 編集を始めたときの選択 →
/// 「履歴」のうち、作り直す構成にある最初のもの）、保留の構成があれば作り直して保留を消費する。選んだ
/// 表示元がアプリの今の表示元と違えば1回伝え、確定した名前をハンドラへ頼む（保存が済んだ後の起床で
/// ツリーに出る）。最後に自分を起こす（保留した失敗の通知を出させる）。
pub(super) unsafe fn complete_edit(hwnd: HWND, ctx: &WindowCtx) {
    unsafe {
        if ctx.edit.state.get() != EditState::Finishing {
            return;
        }
        let done = ctx.edit.done.borrow_mut().take();
        let Ok(tree) = GetDlgItem(Some(hwnd), ID_TREE) else {
            ctx.edit.state.set(EditState::None);
            return;
        };
        ctx.tree_rebuilding.set(true);
        let temp = ctx.edit.temp.replace(0);
        if temp != 0 {
            SendMessageW(tree, TVM_DELETEITEM, Some(WPARAM(0)), Some(LPARAM(temp)));
        }
        let pending = ctx.edit.pending_tree.borrow_mut().take();
        let restore = ctx.edit.restore.take();
        let user_choice = ctx.edit.user_choice.take();
        let exists = |source: Source| match &pending {
            Some((nodes, _)) => crate::native::model::tree_contains(nodes, source),
            None => ctx.view.borrow().tree_tokens.contains(&source),
        };
        let chosen = [user_choice, pending.as_ref().map(|(_, selected)| *selected), restore, Some(Source::History)]
            .into_iter()
            .flatten()
            .find(|source| exists(*source))
            .unwrap_or(Source::History);
        // アプリの今の表示元: 保留があればアプリが最後に指定したもの、無ければ編集を始めたときのもの
        // （編集の間は選択の変化を伝えていない）
        let app_source = pending.as_ref().map(|(_, selected)| *selected).or(restore);
        match &pending {
            Some((nodes, _)) => rebuild_tree_now(ctx, tree, nodes, chosen),
            None => {
                if let Some(item) = find_tree_item(ctx, tree, chosen) {
                    select_tree_item(tree, TVGN_CARET, item);
                }
            }
        }
        ctx.tree_rebuilding.set(false);
        ctx.edit.state.set(EditState::None);
        let handler = Rc::clone(&ctx.handler);
        if app_source != Some(chosen) {
            handler.on_source_selected(hwnd, chosen);
        }
        if let Some((target, Some(text))) = done {
            let title = text.trim().to_string();
            if !title.is_empty() {
                let command = match target {
                    EditTarget::Rename { id } => TreeCommand::RenameFolder { id, title },
                    EditTarget::Create { parent } => TreeCommand::CreateFolder { parent, title },
                };
                handler.on_tree_command(hwnd, command);
            }
        }
        post_wake(hwnd);
    }
}
