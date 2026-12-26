//! ビューアのウィンドウのテスト。

use super::*;
use crate::native::model::EntryKind;
use std::cell::Cell;
use uuid::Uuid;
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, IsWindow, MSG, PM_REMOVE, PeekMessageW};

#[derive(Default)]
struct Recorder {
    wakes: Cell<u32>,
    closes: Cell<u32>,
    selected: RefCell<Vec<Source>>,
    row_selections: RefCell<Vec<Option<Uuid>>>,
    searches: RefCell<Vec<String>>,
    metrics_changes: Cell<u32>,
    end_sessions: Cell<u32>,
    activated: RefCell<Vec<Uuid>>,
    deleted: RefCell<Vec<Uuid>>,
    /// 右クリックメニューを求められた行
    menu_requests: RefCell<Vec<Uuid>>,
    /// `row_menu` が返すもの（None ならメニューを出さない）
    menu: RefCell<Option<RowMenu>>,
    commands: RefCell<Vec<(Uuid, RowCommand)>>,
    tools: RefCell<Vec<ToolCommand>>,
    /// 閉じる操作でウィンドウを隠す（アプリのトレイがあるときと同じ）
    hide_on_close: Cell<bool>,
    /// `keeps_list_thumbnails` が返すもの（アプリの設定 `memory_for_speed` がオンのときと同じ）
    keep_thumbs: Cell<bool>,
    /// ツリーの右クリックメニューを求められた項目
    tree_menu_requests: RefCell<Vec<Source>>,
    /// `tree_menu` が返すもの（None ならメニューを出さない）
    tree_menu: RefCell<Option<TreeMenu>>,
    tree_commands: RefCell<Vec<TreeCommand>>,
    /// `pinned_title` が返すもの（外の None はアイテムが無い＝名前の変更のダイアログを出さない）
    pinned_title: RefCell<Option<Option<String>>>,
    /// 名前の変更のダイアログの「OK」で伝えられたもの
    renamed: RefCell<Vec<(Uuid, String)>>,
    /// 行をドラッグできなくする（アプリの検索中のピン留めの行と同じ）。立っていなければどの行もドラッグできる
    no_drag: Cell<bool>,
}

impl ViewerHandler for Recorder {
    fn pinned_title(&self, _id: Uuid) -> Option<Option<String>> {
        self.pinned_title.borrow().clone()
    }
    fn on_rename_pinned(&self, _hwnd: HWND, id: Uuid, title: String) {
        self.renamed.borrow_mut().push((id, title));
    }
    fn tree_menu(&self, source: Source) -> Option<TreeMenu> {
        self.tree_menu_requests.borrow_mut().push(source);
        self.tree_menu.borrow().clone()
    }
    fn on_tree_command(&self, _hwnd: HWND, command: TreeCommand) {
        self.tree_commands.borrow_mut().push(command);
    }
    fn on_tool_command(&self, _hwnd: HWND, command: ToolCommand) {
        self.tools.borrow_mut().push(command);
    }
    fn on_activate(&self, _hwnd: HWND, target: RowTarget) {
        self.activated.borrow_mut().push(target.id);
    }
    fn on_delete(&self, _hwnd: HWND, target: RowTarget) {
        self.deleted.borrow_mut().push(target.id);
    }
    fn row_menu(&self, target: RowTarget) -> Option<RowMenu> {
        self.menu_requests.borrow_mut().push(target.id);
        self.menu.borrow().clone()
    }
    fn on_row_command(&self, _hwnd: HWND, target: RowTarget, command: RowCommand) {
        self.commands.borrow_mut().push((target.id, command));
    }
    fn can_drag_row(&self, _target: RowTarget) -> bool {
        !self.no_drag.get()
    }
    fn on_wake(&self, _hwnd: HWND) {
        self.wakes.set(self.wakes.get() + 1);
    }
    fn on_close(&self, hwnd: HWND) {
        self.closes.set(self.closes.get() + 1);
        if self.hide_on_close.get() {
            hide(hwnd);
        }
    }
    fn on_shown(&self, _hwnd: HWND) {}
    fn on_source_selected(&self, _hwnd: HWND, source: Source) {
        self.selected.borrow_mut().push(source);
    }
    fn on_hidden(&self, _hwnd: HWND) {}
    fn on_selection_changed(&self, _hwnd: HWND, id: Option<Uuid>) {
        self.row_selections.borrow_mut().push(id);
    }
    fn on_search_changed(&self, _hwnd: HWND, text: String) {
        self.searches.borrow_mut().push(text);
    }
    fn on_metrics_changed(&self, _hwnd: HWND) {
        self.metrics_changes.set(self.metrics_changes.get() + 1);
    }
    fn on_end_session(&self, _hwnd: HWND) {
        self.end_sessions.set(self.end_sessions.get() + 1);
    }
    fn keeps_list_thumbnails(&self) -> bool {
        self.keep_thumbs.get()
    }
}

/// 指定の時間だけ、このウィンドウ宛てのメッセージ（タイマーを含む）を処理する。
fn pump(hwnd: HWND, ms: u64) {
    let until = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < until {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn search(window: &ViewerWindow) -> HWND {
    unsafe { GetDlgItem(Some(window.hwnd()), ID_SEARCH).unwrap() }
}

fn create_test_window() -> (ViewerWindow, Rc<Recorder>) {
    let recorder = Rc::new(Recorder::default());
    let handler: Rc<dyn ViewerHandler> = recorder.clone();
    let window = ViewerWindow::create("CLCLR viewer test", (400, 300), None, handler).unwrap();
    (window, recorder)
}

fn row(label: &str) -> Row {
    Row {
        id: Uuid::new_v4(),
        label: label.to_string(),
        modified: 0.0,
        formats: String::new(),
        kind: EntryKind::Text,
        thumb: None,
        pinned: false,
        folder: None,
    }
}

fn list(window: &ViewerWindow) -> HWND {
    unsafe { GetDlgItem(Some(window.hwnd()), ID_LIST).unwrap() }
}

/// ウィンドウは非表示で作られ、一覧・ツリー・プレビューの子コントロールを持つ。
#[test]
fn create_makes_hidden_window_with_child_controls() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    assert!(!is_visible(window.hwnd()));
    for id in [ID_TREE, ID_LIST, ID_PREVIEW] {
        assert!(unsafe { GetDlgItem(Some(window.hwnd()), id) }.is_ok(), "子コントロール {id} がない");
    }
}

/// 閉じる操作はハンドラへ渡すだけで、ウィンドウを破棄しない（DefWindowProcW へ流さない）。
#[test]
fn wm_close_calls_handler_and_keeps_window() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    unsafe {
        SendMessageW(window.hwnd(), WM_CLOSE, None, None);
        assert_eq!(recorder.closes.get(), 1);
        assert!(IsWindow(Some(window.hwnd())).as_bool());
    }
}

/// セッションの終了（wParam = TRUE）だけをハンドラへ伝え、取りやめ（FALSE）は伝えない。
/// ウィンドウは破棄しない。
#[test]
fn end_session_is_reported_only_when_session_really_ends() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    unsafe {
        SendMessageW(window.hwnd(), WM_ENDSESSION, Some(WPARAM(0)), Some(LPARAM(0)));
        assert_eq!(recorder.end_sessions.get(), 0);
        SendMessageW(window.hwnd(), WM_ENDSESSION, Some(WPARAM(1)), Some(LPARAM(0)));
        assert_eq!(recorder.end_sessions.get(), 1);
        assert!(IsWindow(Some(window.hwnd())).as_bool());
    }
}

/// `Waker::wake` が投げた起床要求は、メッセージを処理するとハンドラへ届く。
#[test]
fn waker_posts_wake_to_handler() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    let waker = window.waker();
    std::thread::spawn(move || waker.wake()).join().unwrap();
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, Some(window.hwnd()), 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    assert_eq!(recorder.wakes.get(), 1);
}

/// ウィンドウを破棄するとハンドラの参照が解放される（WM_NCDESTROY）。
#[test]
fn destroying_window_releases_handler() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    assert_eq!(Rc::strong_count(&recorder), 2);
    drop(window);
    assert_eq!(Rc::strong_count(&recorder), 1);
}

/// 先頭に新しい行が入っても、選んでいた項目を UUID で選び直す。
#[test]
fn set_rows_keeps_selection_by_id_when_new_row_is_inserted_at_front() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let (a, b) = (row("a"), row("b"));
    set_rows(window.hwnd(), vec![a.clone(), b.clone()], false);
    unsafe { set_item_state(list(&window), 1, LVIS_SELECTED.0 | LVIS_FOCUSED.0) };
    assert_eq!(selected_index(list(&window)), Some(1));

    set_rows(window.hwnd(), vec![row("new"), a, b.clone()], false);
    assert_eq!(selected_index(list(&window)), Some(2));
    assert_eq!(row_ids(window.hwnd())[2], b.id);
}

/// 選んでいた項目が消えたら、指定があれば先頭を選び、無ければ同じ位置の行を選ぶ（位置を保つ場合は
/// `set_rows_keeps_position_when_selected_row_disappears`）。
#[test]
fn set_rows_selects_first_only_when_requested_if_previous_is_gone() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    set_rows(window.hwnd(), vec![row("x")], true);
    assert_eq!(selected_index(list(&window)), Some(0));
    let rows = vec![row("w"), row("y"), row("z")];
    set_rows(window.hwnd(), rows.clone(), false);
    assert_eq!(selected_index(list(&window)), Some(0), "同じ位置の行を選んでいない");
    unsafe { set_item_state(list(&window), 2, LVIS_SELECTED.0 | LVIS_FOCUSED.0) };
    set_rows(window.hwnd(), vec![row("p"), row("q"), row("r")], true);
    assert_eq!(selected_index(list(&window)), Some(0), "先頭を選んでいない");
}

/// `set_rows` は選んだ項目を戻り値で返し、その間の選択の変化はハンドラへ伝えない。
/// その後のユーザーによる選択の変化（ここではテストから直接変える）は、メッセージを処理した
/// ときに、何回変わっても1回だけ、最後の選択で伝える。
#[test]
fn row_selection_is_returned_by_set_rows_and_reported_once_for_user_changes() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    let (a, b) = (row("a"), row("b"));
    let selected = set_rows(window.hwnd(), vec![a.clone(), b.clone()], true);
    assert_eq!(selected, Some(a.id));
    pump(window.hwnd(), 30);
    assert!(recorder.row_selections.borrow().is_empty());

    unsafe {
        set_item_state(list(&window), -1, 0);
        set_item_state(list(&window), 1, LVIS_SELECTED.0 | LVIS_FOCUSED.0);
    }
    assert!(recorder.row_selections.borrow().is_empty(), "メッセージを処理する前に伝えている");
    pump(window.hwnd(), 30);
    assert_eq!(recorder.row_selections.borrow().as_slice(), [Some(b.id)], "1回にまとまっていない");
}

/// Shift を押したままの範囲選択（仮想一覧では LVN_ITEMCHANGED の代わりに
/// LVN_ODSTATECHANGED が届く）でも、選択の変化をハンドラへ伝える。
#[test]
fn shift_range_selection_is_reported() {
    use windows::Win32::UI::Controls::LVM_GETITEMSTATE;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState, VK_SHIFT, VK_UP};
    use windows::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    let rows = vec![row("a"), row("b"), row("c")];
    set_rows(window.hwnd(), rows.clone(), false);
    let list = list(&window);
    unsafe { set_item_state(list, 2, LVIS_SELECTED.0 | LVIS_FOCUSED.0) };
    pump(window.hwnd(), 30);
    assert_eq!(recorder.row_selections.borrow().last().copied(), Some(Some(rows[2].id)));
    recorder.row_selections.borrow_mut().clear();

    // このスレッドのキーボードの状態で Shift を押したことにして、↑ を送る（一覧は
    // GetKeyState で Shift を見る）
    let mut saved = [0u8; 256];
    unsafe {
        GetKeyboardState(&mut saved).unwrap();
        let mut pressed = saved;
        pressed[VK_SHIFT.0 as usize] = 0x80;
        SetKeyboardState(&pressed).unwrap();
        SendMessageW(list, WM_KEYDOWN, Some(WPARAM(VK_UP.0 as usize)), Some(LPARAM(0)));
        SetKeyboardState(&saved).unwrap();
    }
    let selected: Vec<usize> = (0..3)
        .filter(|&i| unsafe {
            SendMessageW(list, LVM_GETITEMSTATE, Some(WPARAM(i)), Some(LPARAM(LVIS_SELECTED.0 as isize))).0 != 0
        })
        .collect();
    assert_eq!(selected, [1, 2], "範囲選択になっていない（テストの前提）");
    pump(window.hwnd(), 30);
    // 「全部の選択を外す」と「範囲を選ぶ」の通知が届くが、伝えるのは最後の選択で1回だけ
    assert_eq!(recorder.row_selections.borrow().as_slice(), [Some(rows[1].id)]);
}

/// 非アクティブになるときにフォーカスのあった子コントロールを覚え、アクティブに戻ったときに
/// 戻す（Alt+Tab で戻ったとき）。
#[test]
fn focus_returns_to_the_last_focused_child_on_reactivation() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let hwnd = window.hwnd();
    let search = search(&window);
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetFocus(Some(search));
        assert_eq!(GetFocus(), search, "前提: 検索欄にフォーカスを置けない");
        SendMessageW(hwnd, WM_ACTIVATE, Some(WPARAM(WA_INACTIVE as usize)), Some(LPARAM(0)));
        // よそへ移ったことにする（ウィンドウそのものにフォーカス）
        let _ = SetFocus(Some(hwnd));
        assert_eq!(GetFocus(), hwnd);
        const WA_ACTIVE: usize = 1;
        SendMessageW(hwnd, WM_ACTIVATE, Some(WPARAM(WA_ACTIVE)), Some(LPARAM(0)));
        assert_eq!(GetFocus(), search, "フォーカスを戻していない");
    }
}

/// 検索欄の入力は、止まってから遅れてハンドラへ届く。Esc（IDCANCEL）で検索欄が空になる。
#[test]
fn search_input_is_reported_after_delay_and_cleared_by_cancel() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    unsafe {
        let _ = SetWindowTextW(search(&window), w!("クリップ"));
    }
    assert!(recorder.searches.borrow().is_empty(), "遅延の前に届いている");
    pump(window.hwnd(), SEARCH_DELAY_MS as u64 + 200);
    assert_eq!(recorder.searches.borrow().as_slice(), ["クリップ".to_string()]);

    unsafe {
        SendMessageW(window.hwnd(), WM_COMMAND, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(0)));
    }
    assert_eq!(window_text(search(&window)), "");
    pump(window.hwnd(), SEARCH_DELAY_MS as u64 + 200);
    assert_eq!(recorder.searches.borrow().last().map(String::as_str), Some(""));
}

fn attach_test_link(window: &ViewerWindow) -> (Receiver<ImageRequest>, Sender<LoadedImage>) {
    let (req_rx, res_tx, _wanted) = attach_test_link_with_wanted(window);
    (req_rx, res_tx)
}

fn attach_test_link_with_wanted(window: &ViewerWindow) -> (Receiver<ImageRequest>, Sender<LoadedImage>, WantedThumbs) {
    let (req_tx, req_rx) = std::sync::mpsc::channel();
    let (res_tx, res_rx) = std::sync::mpsc::channel();
    let wanted = WantedThumbs::default();
    attach_image_loader(window.hwnd(), req_tx, res_rx, std::sync::Arc::clone(&wanted), WantedPreview::default());
    (req_rx, res_tx, wanted)
}

/// ウィンドウをアクティブにせずに表示し、一覧を今すぐ描かせる（`WM_DRAWITEM` を通す）。
fn show_and_paint(window: &ViewerWindow) {
    use windows::Win32::Graphics::Gdi::UpdateWindow;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;
    unsafe {
        let _ = ShowWindow(window.hwnd(), SW_SHOWNOACTIVATE);
        let _ = UpdateWindow(list(window));
    }
}

/// タイトル・2行目が空の行も描ける（先頭が改行のテキストはタイトルが空になる。空の文字列を
/// そのまま `DrawTextW` に渡すと、ウィンドウプロシージャの中で落ちていた）。
#[test]
fn rows_with_empty_title_or_detail_can_be_drawn() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let empty_title = Row { formats: "CF_UNICODETEXT".into(), modified: crate::native::model::unix_now(), ..row("") };
    // フォルダの行（フォルダのアイコンと中の数）も描ける
    let folder =
        Row { pinned: true, folder: Some(crate::native::model::FolderCounts { items: 1, folders: 0 }), ..row("箱") };
    set_rows(window.hwnd(), vec![empty_title, row(""), folder], false);
    show_and_paint(&window);
    assert!(unsafe { IsWindow(Some(window.hwnd())) }.as_bool());
}

/// 今欲しいサムネイルは、描いて頼んだ行の分だけ持ち、一覧から消えた行・届いたもの・隠したときに
/// 除く（読み込みスレッドは、ここに無い項目のサムネイルの依頼を捨てる）。
#[test]
fn wanted_thumbnails_follow_rows_results_and_hiding() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let (req_rx, res_tx, wanted) = attach_test_link_with_wanted(&window);
    let (a, b) = (
        Row { thumb: Some("a.thumb.webp".into()), ..row("a") },
        Row { thumb: Some("b.thumb.webp".into()), ..row("b") },
    );
    set_rows(window.hwnd(), vec![a.clone(), b.clone()], false);
    show_and_paint(&window);
    let requested: std::collections::HashSet<Uuid> = req_rx.try_iter().map(|r| r.id).collect();
    assert_eq!(requested, [a.id, b.id].into_iter().collect(), "描いた行のサムネイルを頼んでいない");
    assert_eq!(*wanted.lock().unwrap(), requested);

    // 一覧から消えた行は除く
    set_rows(window.hwnd(), vec![a.clone()], false);
    assert_eq!(*wanted.lock().unwrap(), [a.id].into_iter().collect());

    // 届いたものは除く
    let generation = unsafe { ctx_ref(window.hwnd()).unwrap() }.view.borrow().generation;
    res_tx.send(loaded(generation, a.id, Purpose::ListThumb)).unwrap();
    unsafe { SendMessageW(window.hwnd(), WM_APP_IMAGE, None, None) };
    assert!(wanted.lock().unwrap().is_empty());

    // 隠したら全部除く
    wanted.lock().unwrap().insert(b.id);
    unsafe {
        let _ = ShowWindow(window.hwnd(), SW_HIDE);
    }
    assert!(wanted.lock().unwrap().is_empty());
}

/// 隠す前の古い世代の結果が、表示し直した後に同じ項目を頼み直した「欲しいサムネイル」を外さない（外すと読み込み
/// スレッドが新しい依頼を捨て、行が種別アイコンのままになる）。
#[test]
fn old_generation_result_keeps_wanted_of_new_request() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let (req_rx, res_tx, wanted) = attach_test_link_with_wanted(&window);
    let a = Row { thumb: Some("a.thumb.webp".into()), ..row("a") };
    set_rows(window.hwnd(), vec![a.clone()], false);
    show_and_paint(&window);
    let old = unsafe { ctx_ref(window.hwnd()).unwrap() }.view.borrow().generation;
    unsafe {
        let _ = ShowWindow(window.hwnd(), SW_HIDE);
    }
    let _ = req_rx.try_iter().count();
    // 表示し直すと、同じ項目を新しい世代で頼み直す
    show_and_paint(&window);
    assert!(req_rx.try_iter().any(|r| r.id == a.id), "前提: 頼み直していない");
    assert!(wanted.lock().unwrap().contains(&a.id));
    // 隠す前の依頼の結果が遅れて届く
    res_tx.send(loaded(old, a.id, Purpose::ListThumb)).unwrap();
    unsafe { SendMessageW(window.hwnd(), WM_APP_IMAGE, None, None) };
    assert!(wanted.lock().unwrap().contains(&a.id), "古い世代の結果で、新しい依頼を外した");
}

/// TaskDialog を呼んでからウィンドウができる（`TDN_CREATED`）までの開きかけも、モーダルの表示中として扱う。その間の
/// 閉じる要求はフラグに残る（ウィンドウができたら閉じる）。
#[test]
fn opening_dialog_counts_as_modal_and_keeps_cancel_request() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let ctx = unsafe { ctx_ref(window.hwnd()).unwrap() };
    assert!(!modal_is_open(window.hwnd()));
    ctx.dialog_opening.set(true);
    assert!(modal_is_open(window.hwnd()), "開きかけをモーダルとして扱っていない");
    assert!(!can_open_dialog(ctx), "開きかけの間に別のダイアログを開ける");
    cancel_modal(window.hwnd());
    assert!(ctx.dialog_cancel.get(), "開きかけの間の閉じる要求を残していない");
    ctx.dialog_opening.set(false);
    ctx.dialog_cancel.set(false);
}

fn loaded(generation: u64, id: Uuid, purpose: Purpose) -> LoadedImage {
    let content = ImageContent::Pixels { width: 2, height: 1, bgra: vec![255; 8], source_width: 2, source_height: 1 };
    LoadedImage { generation, id, purpose, preview_ticket: 0, content }
}

/// 読み込みの結果は、今の世代で、頼んだ（一覧にある）項目のものだけを受け取る。
#[test]
fn image_results_of_old_generation_are_discarded() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let (_req_rx, res_tx) = attach_test_link(&window);
    let r = Row { thumb: Some("t.thumb.webp".into()), ..row("image") };
    set_rows(window.hwnd(), vec![r.clone()], false);
    let ctx = unsafe { ctx_ref(window.hwnd()).unwrap() };
    ctx.view.borrow_mut().thumbs.insert(r.id, None);
    let generation = ctx.view.borrow().generation;

    res_tx.send(loaded(generation + 1, r.id, Purpose::ListThumb)).unwrap();
    res_tx.send(loaded(generation, Uuid::new_v4(), Purpose::ListThumb)).unwrap();
    unsafe { SendMessageW(window.hwnd(), WM_APP_IMAGE, None, None) };
    assert!(matches!(ctx.view.borrow().thumbs.get(&r.id), Some(None)), "古い世代の結果を受け取っている");
    assert_eq!(ctx.view.borrow().thumbs.len(), 1, "頼んでいない項目の結果を受け取っている");

    res_tx.send(loaded(generation, r.id, Purpose::ListThumb)).unwrap();
    unsafe { SendMessageW(window.hwnd(), WM_APP_IMAGE, None, None) };
    assert!(matches!(ctx.view.borrow().thumbs.get(&r.id), Some(Some(_))));
}

/// 隠すと世代が進み、サムネイルとプレビューの画像を解放する。
#[test]
fn hiding_releases_images_and_advances_generation() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let ctx = unsafe { ctx_ref(window.hwnd()).unwrap() };
    let id = Uuid::new_v4();
    {
        let mut view = ctx.view.borrow_mut();
        view.thumbs.insert(id, Bitmap::from_bgra(2, 1, &[255; 8]));
        view.preview_wanted = Some(id);
        view.preview_image = Bitmap::from_bgra(2, 1, &[255; 8]);
    }
    let before = ctx.view.borrow().generation;
    unsafe { SendMessageW(window.hwnd(), WM_SHOWWINDOW, Some(WPARAM(0)), Some(LPARAM(0))) };
    let view = ctx.view.borrow();
    assert!(view.thumbs.is_empty() && view.preview_image.is_none() && view.preview_wanted.is_none());
    assert_eq!(view.generation, before + 1);
}

/// ハンドラが残すと答えたら、隠しても読み終えたサムネイルは残し、読み込みを待っているものは捨てる。
/// 世代は進め、プレビューの画像は捨てる。
#[test]
fn hiding_keeps_loaded_thumbnails_when_handler_asks() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    recorder.keep_thumbs.set(true);
    let ctx = unsafe { ctx_ref(window.hwnd()).unwrap() };
    let (loaded_id, waiting_id) = (Uuid::new_v4(), Uuid::new_v4());
    {
        let mut view = ctx.view.borrow_mut();
        view.thumbs.insert(loaded_id, Bitmap::from_bgra(2, 1, &[255; 8]));
        view.thumbs.insert(waiting_id, None);
        view.preview_wanted = Some(loaded_id);
        view.preview_image = Bitmap::from_bgra(2, 1, &[255; 8]);
    }
    let before = ctx.view.borrow().generation;
    unsafe { SendMessageW(window.hwnd(), WM_SHOWWINDOW, Some(WPARAM(0)), Some(LPARAM(0))) };
    let view = ctx.view.borrow();
    assert!(matches!(view.thumbs.get(&loaded_id), Some(Some(_))), "読み終えたサムネイルを捨てた");
    assert!(!view.thumbs.contains_key(&waiting_id), "読み込みを待っているサムネイルを残した");
    assert!(view.preview_image.is_none() && view.preview_wanted.is_none());
    assert_eq!(view.generation, before + 1);
}

/// 残したサムネイルは、表示し直したときにそのまま描き、読み込みを頼み直さない。隠したときに読み込みを
/// 待っていた行は、表示し直したときに頼み直す。
#[test]
fn kept_thumbnails_are_drawn_without_new_request_after_showing_again() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    recorder.keep_thumbs.set(true);
    let (req_rx, res_tx, _wanted) = attach_test_link_with_wanted(&window);
    let (a, b) = (
        Row { thumb: Some("a.thumb.webp".into()), ..row("a") },
        Row { thumb: Some("b.thumb.webp".into()), ..row("b") },
    );
    set_rows(window.hwnd(), vec![a.clone(), b.clone()], false);
    show_and_paint(&window);
    let generation = unsafe { ctx_ref(window.hwnd()).unwrap() }.view.borrow().generation;
    // a だけ届いてから隠す（b は読み込みを待ったまま）
    res_tx.send(loaded(generation, a.id, Purpose::ListThumb)).unwrap();
    unsafe { SendMessageW(window.hwnd(), WM_APP_IMAGE, None, None) };
    unsafe {
        let _ = ShowWindow(window.hwnd(), SW_HIDE);
    }
    let _ = req_rx.try_iter().count();

    show_and_paint(&window);
    let requested: Vec<Uuid> = req_rx.try_iter().filter(|r| r.purpose == Purpose::ListThumb).map(|r| r.id).collect();
    assert!(!requested.contains(&a.id), "残したサムネイルの読み込みを頼み直した");
    assert!(requested.contains(&b.id), "待っていたサムネイルの読み込みを頼み直していない");
}

/// 画像のプレビューは EDIT の代わりに画像の子ウィンドウを出し、その大きさに収めた読み込みを頼む。
/// テキストのプレビューに戻すと画像の子ウィンドウを隠す。
#[test]
fn preview_image_swaps_edit_for_image_window_and_requests_fitting_size() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let (req_rx, _res_tx) = attach_test_link(&window);
    let id = Uuid::new_v4();
    show_preview_image(window.hwnd(), id, ImageSource::Blob("x.webp".into()));
    let (edit, image) = unsafe {
        (GetDlgItem(Some(window.hwnd()), ID_PREVIEW).unwrap(), GetDlgItem(Some(window.hwnd()), ID_IMAGE).unwrap())
    };
    let visible = |h: HWND| unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowLongW(h, windows::Win32::UI::WindowsAndMessaging::GWL_STYLE)
            as u32
            & WS_VISIBLE.0
            != 0
    };
    assert!(!visible(edit) && visible(image));
    let request = req_rx.try_recv().expect("読み込みを頼んでいない");
    let mut rc = RECT::default();
    unsafe { GetClientRect(image, &mut rc).unwrap() };
    assert_eq!((request.id, request.purpose), (id, Purpose::Preview));
    assert_eq!((request.max_width, request.max_height), (rc.right as u32, rc.bottom as u32));
    // 頼んだプレビューの番号が、読み込みスレッドと共有する「今欲しいもの」になる
    let wanted_preview = || {
        let ctx = unsafe { ctx_ref(window.hwnd()).unwrap() };
        let images = ctx.images.borrow();
        images.as_ref().unwrap().wanted_preview.load(std::sync::atomic::Ordering::SeqCst)
    };
    assert!(request.preview_ticket != 0 && wanted_preview() == request.preview_ticket);

    set_preview_text(window.hwnd(), "text");
    assert!(visible(edit) && !visible(image));
    assert!(unsafe { ctx_ref(window.hwnd()).unwrap() }.view.borrow().preview_wanted.is_none());
    assert_eq!(wanted_preview(), 0, "テキストに替えても、待っているプレビューの依頼を取り消していない");
}

/// 今のプレビュー欄より小さい画像が届いたら（頼んだ後に欄が広がった場合など）、読み直しの確かめで
/// 同じ読み込み元を今の欄の大きさで頼み直す。届くまでは今の画像を出したまま。欄に収まる最大の
/// 大きさで届いていれば頼み直さない。
#[test]
fn preview_is_reloaded_when_area_allows_larger_image() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let (req_rx, res_tx) = attach_test_link(&window);
    let ctx = unsafe { ctx_ref(window.hwnd()).unwrap() };
    let id = Uuid::new_v4();
    show_preview_image(window.hwnd(), id, ImageSource::Blob("x.webp".into()));
    let first = req_rx.try_recv().expect("読み込みを頼んでいない");
    let (area_w, area_h) = (first.max_width, first.max_height);
    let generation = ctx.view.borrow().generation;
    let deliver = |width: u32, height: u32, preview_ticket: u64| {
        let bgra = vec![255; (width * height * 4) as usize];
        let content = ImageContent::Pixels { width, height, bgra, source_width: 4000, source_height: 3000 };
        res_tx.send(LoadedImage { generation, id, purpose: Purpose::Preview, preview_ticket, content }).unwrap();
        unsafe {
            SendMessageW(window.hwnd(), WM_APP_IMAGE, None, None);
            SendMessageW(window.hwnd(), WM_TIMER, Some(WPARAM(PREVIEW_REFIT_TIMER_ID)), None);
        }
    };
    let (fit_w, fit_h) = crate::native::images::fit_size(4000, 3000, area_w, area_h);
    assert!(fit_w > 40 && fit_h > 30, "前提: テストのウィンドウの欄が小さすぎる（{area_w}×{area_h}）");

    deliver(40, 30, first.preview_ticket);
    let again = req_rx.try_recv().expect("読み直しを頼んでいない");
    assert_eq!((again.id, again.purpose, again.max_width, again.max_height), (id, Purpose::Preview, area_w, area_h));
    assert!(matches!(&again.source, ImageSource::Blob(name) if name == "x.webp"), "{:?}", again.source);
    assert!(ctx.view.borrow().preview_image.is_some(), "届くまで今の画像を出したままにしていない");

    deliver(fit_w, fit_h, again.preview_ticket);
    assert!(req_rx.try_recv().is_err(), "欄に収まる最大の大きさなのに頼み直した");
}

/// 大きすぎて展開しなかったプレビューの画像は、画像の子ウィンドウの代わりに省略の注記を出す。
/// 待っていない項目の結果なら何もしない。
#[test]
fn too_large_preview_image_shows_note_instead() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let (req_rx, res_tx) = attach_test_link(&window);
    let (edit, image) = unsafe {
        (GetDlgItem(Some(window.hwnd()), ID_PREVIEW).unwrap(), GetDlgItem(Some(window.hwnd()), ID_IMAGE).unwrap())
    };
    let visible = |h: HWND| unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowLongW(h, windows::Win32::UI::WindowsAndMessaging::GWL_STYLE)
            as u32
            & WS_VISIBLE.0
            != 0
    };
    let ctx = unsafe { ctx_ref(window.hwnd()).unwrap() };
    let id = Uuid::new_v4();
    show_preview_image(window.hwnd(), id, ImageSource::Blob("x.webp".into()));
    let preview_ticket = req_rx.try_recv().expect("読み込みを頼んでいない").preview_ticket;
    let generation = ctx.view.borrow().generation;
    let too_large = |id| LoadedImage {
        generation,
        id,
        purpose: Purpose::Preview,
        preview_ticket,
        content: ImageContent::TooLarge { width: 20000, height: 15000 },
    };

    res_tx.send(too_large(Uuid::new_v4())).unwrap();
    unsafe { SendMessageW(window.hwnd(), WM_APP_IMAGE, None, None) };
    assert!(!visible(edit) && visible(image), "待っていない項目の結果で切り替えた");

    res_tx.send(too_large(id)).unwrap();
    unsafe { SendMessageW(window.hwnd(), WM_APP_IMAGE, None, None) };
    assert!(visible(edit) && !visible(image));
    assert_eq!(window_text(edit), crate::native::model::image_too_large_note(20000, 15000));
}

/// 読めなかったプレビューの画像は、画像の子ウィンドウの代わりに「（プレビューなし）」を薄い文字で出す。
/// 同じ項目を頼み直した後に届いた古い依頼の結果では切り替えない。
/// ほかの文字に替えると、文字の色を既定に戻す。
#[test]
fn unreadable_preview_image_shows_no_preview_in_gray() {
    use windows::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, GetTextColor};
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let (req_rx, res_tx) = attach_test_link(&window);
    let (edit, image) = unsafe {
        (GetDlgItem(Some(window.hwnd()), ID_PREVIEW).unwrap(), GetDlgItem(Some(window.hwnd()), ID_IMAGE).unwrap())
    };
    let visible = |h: HWND| unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowLongW(h, windows::Win32::UI::WindowsAndMessaging::GWL_STYLE)
            as u32
            & WS_VISIBLE.0
            != 0
    };
    // プレビューの EDIT が問い合わせたときに返す文字の色
    let text_color = || unsafe {
        let dc = CreateCompatibleDC(None);
        assert!(!dc.is_invalid());
        SendMessageW(window.hwnd(), WM_CTLCOLORSTATIC, Some(WPARAM(dc.0 as usize)), Some(LPARAM(edit.0 as isize)));
        let color = GetTextColor(dc);
        let _ = DeleteDC(dc);
        color.0
    };
    let gray = unsafe { GetSysColor(COLOR_GRAYTEXT) };
    let ctx = unsafe { ctx_ref(window.hwnd()).unwrap() };
    let id = Uuid::new_v4();
    let generation = ctx.view.borrow().generation;
    let unreadable = |preview_ticket| LoadedImage {
        generation,
        id,
        purpose: Purpose::Preview,
        preview_ticket,
        content: ImageContent::Unreadable,
    };
    // 同じ項目を2回頼む（選び直し・DPI の変更・読み直しで起こる）
    show_preview_image(window.hwnd(), id, ImageSource::Blob("missing.webp".into()));
    let old = req_rx.try_recv().expect("読み込みを頼んでいない").preview_ticket;
    show_preview_image(window.hwnd(), id, ImageSource::Blob("missing.webp".into()));
    let current = req_rx.try_recv().expect("読み込みを頼んでいない").preview_ticket;
    assert_ne!(old, current);

    res_tx.send(unreadable(old)).unwrap();
    unsafe { SendMessageW(window.hwnd(), WM_APP_IMAGE, None, None) };
    assert!(!visible(edit) && visible(image), "古い依頼の結果で切り替えた");
    assert!(!ctx.preview_none.get());

    res_tx.send(unreadable(current)).unwrap();
    unsafe { SendMessageW(window.hwnd(), WM_APP_IMAGE, None, None) };
    assert!(visible(edit) && !visible(image));
    assert_eq!(window_text(edit), crate::native::model::NO_PREVIEW);
    assert_eq!(text_color(), gray);

    set_preview_text(window.hwnd(), "text");
    assert_eq!(window_text(edit), "text");
    assert!(!ctx.preview_none.get(), "ほかの文字に替えても薄い文字のまま");
    assert_ne!(text_color(), gray, "前提: 既定の文字の色がシステムの薄い文字の色と同じ");

    set_preview_none(window.hwnd());
    assert_eq!(window_text(edit), crate::native::model::NO_PREVIEW);
    assert_eq!(text_color(), gray);
}

fn item_height(list: HWND) -> i32 {
    use windows::Win32::UI::Controls::{LVIR_BOUNDS, LVM_GETITEMRECT};
    let mut rc = RECT { left: LVIR_BOUNDS as i32, ..Default::default() };
    unsafe { SendMessageW(list, LVM_GETITEMRECT, Some(WPARAM(0)), Some(LPARAM(&mut rc as *mut _ as isize))) };
    rc.bottom - rc.top
}

/// DPI の変更（ここでは 144 DPI = 150% を作って送る）で、フォント・行の高さ・検索欄の高さを
/// 作り直し、画像を捨てて世代を進め、ハンドラへ知らせる。サムネイルは、隠すときに残す設定でも捨てる
/// （前の DPI の大きさのため）。
#[test]
fn dpi_change_rebuilds_metrics_and_row_height() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    recorder.keep_thumbs.set(true);
    set_rows(window.hwnd(), vec![row("a"), row("b")], false);
    let ctx = unsafe { ctx_ref(window.hwnd()).unwrap() };
    let before_dpi = unsafe { GetDpiForWindow(window.hwnd()) };
    let (before_row, before_search) = {
        let m = ctx.metrics.borrow();
        (m.row_height, m.search_height)
    };
    assert_eq!(item_height(list(&window)), before_row, "作成時の行の高さ");
    ctx.view.borrow_mut().thumbs.insert(Uuid::new_v4(), None);
    ctx.view.borrow_mut().thumbs.insert(Uuid::new_v4(), Bitmap::from_bgra(2, 1, &[255; 8]));
    let generation = ctx.view.borrow().generation;

    let dpi = before_dpi * 3 / 2;
    let suggested = RECT { left: 100, top: 100, right: 700, bottom: 550 };
    unsafe {
        SendMessageW(
            window.hwnd(),
            WM_DPICHANGED,
            Some(WPARAM((dpi | (dpi << 16)) as usize)),
            Some(LPARAM(&suggested as *const _ as isize)),
        );
    }
    let m = ctx.metrics.borrow();
    assert_eq!(m.icon_size, dpi::scale_for_dpi(ICON_SIZE, dpi));
    assert!(m.row_height > before_row && m.search_height > before_search);
    assert_eq!(item_height(list(&window)), m.row_height, "一覧の行の高さが変わっていない");
    assert!(ctx.view.borrow().thumbs.is_empty());
    assert_eq!(ctx.view.borrow().generation, generation + 1);
    assert_eq!(recorder.metrics_changes.get(), 1);
}

/// ウィンドウのアイコンの一辺（px）。`GetIconInfo` の色のビットマップ（無ければマスク）の幅。
fn icon_width(icon: HICON) -> i32 {
    use windows::Win32::Graphics::Gdi::{BITMAP, GetObjectW};
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(icon, &mut info) }.expect("アイコンの情報を取れない");
    let bitmap = if info.hbmColor.is_invalid() { info.hbmMask } else { info.hbmColor };
    let mut bm = BITMAP::default();
    unsafe {
        GetObjectW(bitmap.into(), std::mem::size_of::<BITMAP>() as i32, Some((&mut bm as *mut BITMAP).cast()));
        for b in [info.hbmColor, info.hbmMask] {
            if !b.is_invalid() {
                let _ = DeleteObject(b.into());
            }
        }
    }
    bm.bmWidth
}

/// ウィンドウに exe のアイコン（小・大）が付き、その大きさはウィンドウの DPI のシステムの寸法に合う。DPI が
/// 変わると、新しい大きさのアイコンへ差し替わる。
#[test]
fn window_icons_are_app_icon_sized_for_dpi() {
    use windows::Win32::UI::WindowsAndMessaging::WM_GETICON;
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let hwnd = window.hwnd();
    let icons = || {
        [ICON_SMALL, ICON_BIG]
            .map(|kind| HICON(unsafe { SendMessageW(hwnd, WM_GETICON, Some(WPARAM(kind as usize)), None) }.0 as *mut _))
    };
    let expected = |dpi: u32| [SM_CXSMICON, SM_CXICON].map(|metric| unsafe { GetSystemMetricsForDpi(metric, dpi) });
    let base = unsafe { GetDpiForWindow(hwnd) };
    let before = icons();
    assert!(before.iter().all(|i| !i.is_invalid()), "ウィンドウにアイコンが付いていない");
    assert_eq!(before.map(icon_width), expected(base));

    let dpi = base * 3 / 2;
    let suggested = RECT { left: 100, top: 100, right: 700, bottom: 550 };
    unsafe {
        SendMessageW(
            hwnd,
            WM_DPICHANGED,
            Some(WPARAM((dpi | (dpi << 16)) as usize)),
            Some(LPARAM(&suggested as *const _ as isize)),
        );
    }
    let after = icons();
    assert!(after.iter().all(|i| !i.is_invalid()));
    assert_ne!(after, before, "DPI の変更でアイコンが差し替わっていない");
    assert_eq!(after.map(icon_width), expected(dpi));
}

/// DPI の変更を繰り返しても、フォント・イメージリストの GDI オブジェクトが増え続けない
/// （差し替えた古いフォントと、外したイメージリストを解放している）。ウィンドウのアイコン（USER
/// オブジェクト）も増え続けない。
#[test]
fn repeated_dpi_changes_do_not_leak_gdi_objects() {
    use windows::Win32::System::Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources};
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    set_rows(window.hwnd(), vec![row("a")], false);
    let base = unsafe { GetDpiForWindow(window.hwnd()) };
    let suggested = RECT { left: 100, top: 100, right: 700, bottom: 550 };
    let change = |dpi: u32| unsafe {
        SendMessageW(
            window.hwnd(),
            WM_DPICHANGED,
            Some(WPARAM((dpi | (dpi << 16)) as usize)),
            Some(LPARAM(&suggested as *const _ as isize)),
        );
    };
    // 1往復目で DC のキャッシュなどが落ち着いてから数える
    change(base * 3 / 2);
    change(base);
    let before = unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) };
    let before_user = unsafe { GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS) };
    for _ in 0..5 {
        change(base * 3 / 2);
        change(base * 2);
        change(base);
    }
    let after = unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) };
    let after_user = unsafe { GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS) };
    assert_eq!(after, before, "DPI の変更で GDI オブジェクトが増えた: {before} → {after}");
    assert_eq!(
        after_user, before_user,
        "DPI の変更で USER オブジェクト（アイコン）が増えた: {before_user} → {after_user}"
    );
}

/// 回帰: どの子コントロールも Tab（と全キー）を自分で求めない。求めると IsDialogMessageW の
/// Tab での移動がそこで止まる（複数行の EDIT のプレビューで起きていた）。
#[test]
fn no_child_control_claims_tab_so_tab_navigation_can_pass() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    for id in [ID_TREE, ID_SEARCH, ID_LIST, ID_PREVIEW] {
        let child = unsafe { GetDlgItem(Some(window.hwnd()), id).unwrap() };
        let code = unsafe { SendMessageW(child, WM_GETDLGCODE, None, None).0 as u32 };
        assert_eq!(code & (DLGC_WANTALLKEYS | DLGC_WANTTAB), 0, "子コントロール {id} が Tab を求めている: {code:#x}");
    }
}

/// ツリーの作り直しでは選択の変化をハンドラへ伝えず、ユーザーの選択だけを伝える。
#[test]
fn set_tree_does_not_report_its_own_selection_changes() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    let folder = Uuid::new_v4();
    let nodes = vec![
        TreeNode { label: "履歴".into(), source: Source::History, children: vec![] },
        TreeNode {
            label: "ピン留め".into(),
            source: Source::Pinned(None),
            children: vec![TreeNode { label: "f".into(), source: Source::Pinned(Some(folder)), children: vec![] }],
        },
    ];
    set_tree(window.hwnd(), &nodes, Source::Pinned(Some(folder)));
    set_tree(window.hwnd(), &nodes, Source::History);
    assert!(recorder.selected.borrow().is_empty());
}

// --- 一覧の操作 ---

/// 行を入れ、`index` の行を選んで、ウィンドウを（前面にせずに）表示する。
fn window_with_rows(labels: &[&str], index: usize) -> (ViewerWindow, Rc<Recorder>, Vec<Uuid>) {
    let (window, recorder) = create_test_window();
    let rows: Vec<Row> = labels.iter().map(|l| row(l)).collect();
    let ids = rows.iter().map(|r| r.id).collect();
    set_rows(window.hwnd(), rows, false);
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;
        let _ = ShowWindow(window.hwnd(), SW_SHOWNOACTIVATE);
        set_item_state(list(&window), index as i32, LVIS_SELECTED.0 | LVIS_FOCUSED.0);
    }
    pump(window.hwnd(), 20);
    (window, recorder, ids)
}

/// キーの押下をダイアログの規則（`IsDialogMessageW`）に通す（メインのメッセージループと同じ）。
fn press_through_dialog_manager(window: &ViewerWindow, target: HWND, vk: u16) {
    use windows::Win32::UI::WindowsAndMessaging::{IsDialogMessageW, WM_KEYDOWN};
    let msg = MSG { hwnd: target, message: WM_KEYDOWN, wParam: WPARAM(vk as usize), ..Default::default() };
    unsafe {
        let _ = IsDialogMessageW(window.hwnd(), &msg);
    }
}

#[test]
fn enter_in_list_activates_selected_row_but_not_in_search() {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, ids) = window_with_rows(&["a", "b"], 1);
    let list = list(&window);
    unsafe {
        let _ = SetFocus(Some(list));
        assert_eq!(GetFocus(), list, "前提: 一覧にフォーカスを置けない");
    }
    press_through_dialog_manager(&window, list, VK_RETURN.0);
    assert_eq!(recorder.activated.borrow().as_slice(), [ids[1]]);
    let search = search(&window);
    unsafe {
        let _ = SetFocus(Some(search));
    }
    press_through_dialog_manager(&window, search, VK_RETURN.0);
    assert_eq!(recorder.activated.borrow().len(), 1, "検索欄の Enter で送った");
}

#[test]
fn delete_key_in_list_reports_selected_row() {
    use windows::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, ids) = window_with_rows(&["a", "b", "c"], 2);
    let list = list(&window);
    unsafe {
        let _ = SetFocus(Some(list));
        SendMessageW(list, WM_KEYDOWN, Some(WPARAM(VK_DELETE.0 as usize)), Some(LPARAM(0)));
    }
    assert_eq!(recorder.deleted.borrow().as_slice(), [ids[2]]);
}

/// 行の上のダブルクリックは、Enter と同じく選んでいる先頭の行を送る（複数選択は先頭だけ）。
/// 行の無い所のダブルクリックでは送らない。
#[test]
fn double_click_on_row_activates_first_selected_row_but_not_on_empty_area() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, ids) = window_with_rows(&["a", "b", "c"], 1);
    let list = list(&window);
    unsafe { set_item_state(list, 2, LVIS_SELECTED.0) };
    for item in [2, -1] {
        let mut nm = NMITEMACTIVATE {
            hdr: NMHDR { hwndFrom: list, idFrom: ID_LIST as usize, code: NM_DBLCLK },
            iItem: item,
            ..Default::default()
        };
        unsafe {
            SendMessageW(
                window.hwnd(),
                WM_NOTIFY,
                Some(WPARAM(ID_LIST as usize)),
                Some(LPARAM(&mut nm as *mut _ as isize)),
            );
        }
    }
    assert_eq!(recorder.activated.borrow().as_slice(), [ids[1]]);
}

/// 削除・押し出しで選んでいた行が消えたら、同じ位置の行を選ぶ（はみ出すなら最後の行）。
/// 何も選んでいなければ何も選ばない。
#[test]
fn set_rows_keeps_position_when_selected_row_disappears() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let rows: Vec<Row> = ["a", "b", "c"].iter().map(|l| row(l)).collect();
    let [a, b, c] = [rows[0].clone(), rows[1].clone(), rows[2].clone()];
    set_rows(window.hwnd(), rows, false);
    unsafe { set_item_state(list(&window), 1, LVIS_SELECTED.0 | LVIS_FOCUSED.0) };
    assert_eq!(set_rows(window.hwnd(), vec![a.clone(), c.clone()], false), Some(c.id), "次の行を選んでいない");
    assert_eq!(set_rows(window.hwnd(), vec![a.clone()], false), Some(a.id), "最後の行を選んでいない");
    assert_eq!(set_rows(window.hwnd(), vec![], false), None);
    assert_eq!(set_rows(window.hwnd(), vec![b, a], false), None, "何も選んでいなかったのに選んだ");
}

#[test]
fn row_menu_items_follow_spec_and_commands_round_trip() {
    let _gui = crate::tray::lock_gui_resource_tests();
    use windows::Win32::UI::WindowsAndMessaging::{GetMenuItemCount, GetSubMenu};
    let minimal =
        build_row_menu(&RowMenu { can_pin: false, has_image: false, has_text: false, ..RowMenu::default() }, 96)
            .unwrap();
    let full = build_row_menu(
        &RowMenu { can_pin: true, has_image: true, has_text: true, can_send_text_only: true, ..RowMenu::default() },
        96,
    )
    .unwrap();
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::GetMenuItemID;
        assert_eq!(GetMenuItemCount(Some(minimal.handle())), 2, "送る・削除だけのはず");
        // 送る・テキストだけで送る・ピン留めに追加・画像を関連付けで開く・画像を書き出してフォルダで表示・テキスト変換・削除
        assert_eq!(GetMenuItemCount(Some(full.handle())), 7);
        assert_eq!(GetMenuItemID(full.handle(), 1), MENU_SEND_TEXT_ONLY as u32, "送るのすぐ下のはず");
        let sub = GetSubMenu(full.handle(), 5);
        assert_eq!(GetMenuItemCount(Some(sub)), TextTransform::ALL.len() as i32);
    }
    let spec = RowMenu::default();
    assert_eq!(row_command(MENU_SEND, &spec), Some(RowCommand::Send));
    // 「テキストだけで送る」は、それを出したメニューだけ
    assert_eq!(row_command(MENU_SEND_TEXT_ONLY, &spec), None);
    let text_only = RowMenu { has_text: true, can_send_text_only: true, ..RowMenu::default() };
    assert_eq!(row_command(MENU_SEND_TEXT_ONLY, &text_only), Some(RowCommand::SendTextOnly));
    assert_eq!(row_command(MENU_PIN, &spec), Some(RowCommand::Pin(None)));
    assert_eq!(row_command(MENU_OPEN_IMAGE, &spec), Some(RowCommand::OpenImage));
    assert_eq!(row_command(MENU_OPEN_IMAGE_LOCATION, &spec), Some(RowCommand::OpenImageLocation));
    assert_eq!(row_command(MENU_DELETE, &spec), Some(RowCommand::Delete));
    // 名前の変更はピン留めの行のメニューだけ
    assert_eq!(row_command(MENU_RENAME, &spec), None);
    let pinned = RowMenu { current: Some(None), ..RowMenu::default() };
    assert_eq!(row_command(MENU_RENAME, &pinned), Some(RowCommand::Rename));
    let pinned_menu = build_row_menu(&pinned, 96).unwrap();
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::GetMenuItemID;
        let ids: Vec<u32> =
            (0..GetMenuItemCount(Some(pinned_menu.handle()))).map(|i| GetMenuItemID(pinned_menu.handle(), i)).collect();
        assert_eq!(ids, [MENU_SEND as u32, MENU_RENAME as u32, MENU_DELETE as u32]);
    }
    for (i, t) in TextTransform::ALL.iter().enumerate() {
        assert_eq!(row_command(MENU_TRANSFORM_BASE + i, &spec), Some(RowCommand::Transform(*t)));
    }
    assert_eq!(row_command(0, &spec), None);
    assert_eq!(row_command(MENU_TRANSFORM_BASE + TextTransform::ALL.len(), &spec), None);
    assert!(MENU_TRANSFORM_BASE + TextTransform::ALL.len() <= MENU_TARGET_BASE, "テキスト変換と入れる先の ID が重なる");
}

/// 入れる先（ルートと、入れ子のフォルダ。名前に `&` を含むもの）。
fn targets_with_folders() -> (Vec<crate::native::model::PinTarget>, Uuid, Uuid) {
    use crate::native::model::PinTarget;
    let (work, nested) = (Uuid::new_v4(), Uuid::new_v4());
    use crate::menu_draw::TreeGuide;
    let targets = vec![
        PinTarget { folder: None, title: crate::native::model::PIN_ROOT_LABEL.into(), depth: 0, guide: vec![] },
        PinTarget { folder: Some(work), title: "仕事&遊び".into(), depth: 1, guide: vec![TreeGuide::Last] },
        PinTarget {
            folder: Some(nested),
            title: "中".into(),
            depth: 2,
            guide: vec![TreeGuide::Blank, TreeGuide::Last],
        },
    ];
    (targets, work, nested)
}

/// フォルダがあると、履歴の行の「ピン留めに追加」は入れる先の子メニュー、ピン留めの行には「移動」の
/// 子メニュー（今いる所は灰色）が出る。子メニューの項目の ID から、ピン留め・移動の入れる先へ戻る。
/// フォルダが無ければ「ピン留めに追加」は1項目のまま、「移動」は出さない。
#[test]
fn row_menu_offers_pin_targets_and_move_when_folders_exist() {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetMenuItemCount, GetMenuItemID, GetMenuState, GetSubMenu, MF_BYPOSITION,
    };
    let _gui = crate::tray::lock_gui_resource_tests();
    let (targets, work, nested) = targets_with_folders();
    let root_only = vec![targets[0].clone()];

    let history = RowMenu { can_pin: true, pin_targets: targets.clone(), ..RowMenu::default() };
    let pinned =
        RowMenu { can_pin: false, pin_targets: targets.clone(), current: Some(Some(work)), ..RowMenu::default() };
    let history_no_folders = RowMenu { can_pin: true, pin_targets: root_only.clone(), ..RowMenu::default() };
    let pinned_no_folders =
        RowMenu { can_pin: false, pin_targets: root_only, current: Some(None), ..RowMenu::default() };
    unsafe {
        // 送る・ピン留めに追加（子メニュー）・削除
        let menu = build_row_menu(&history, 96).unwrap();
        assert_eq!(GetMenuItemCount(Some(menu.handle())), 3);
        let sub = GetSubMenu(menu.handle(), 1);
        assert_eq!(GetMenuItemCount(Some(sub)), 3);
        let ids: Vec<usize> = (0..3).map(|i| GetMenuItemID(sub, i) as usize).collect();
        assert_eq!(ids, [MENU_TARGET_BASE, MENU_TARGET_BASE + 1, MENU_TARGET_BASE + 2]);
        for pos in 0..3 {
            assert_eq!(GetMenuState(sub, pos, MF_BYPOSITION) & MF_GRAYED.0, 0, "ピン留めに追加に灰色がある");
        }
        assert_eq!(row_command(ids[0], &history), Some(RowCommand::Pin(None)));
        assert_eq!(row_command(ids[2], &history), Some(RowCommand::Pin(Some(nested))));

        // 送る・移動（子メニュー）・名前の変更・削除。今いる「仕事&遊び」は灰色
        let menu = build_row_menu(&pinned, 96).unwrap();
        assert_eq!(GetMenuItemCount(Some(menu.handle())), 4);
        assert_eq!(GetMenuItemID(menu.handle(), 2) as usize, MENU_RENAME);
        let sub = GetSubMenu(menu.handle(), 1);
        assert_eq!(GetMenuItemCount(Some(sub)), 3);
        assert_eq!(GetMenuState(sub, 0, MF_BYPOSITION) & MF_GRAYED.0, 0);
        assert_ne!(GetMenuState(sub, 1, MF_BYPOSITION) & MF_GRAYED.0, 0, "今いる所が灰色でない");
        assert_eq!(row_command(MENU_TARGET_BASE, &pinned), Some(RowCommand::Move(None)));
        assert_eq!(row_command(MENU_TARGET_BASE + 2, &pinned), Some(RowCommand::Move(Some(nested))));
        assert_eq!(row_command(MENU_TARGET_BASE + 3, &pinned), None, "並びの外の ID を受け付けた");

        let menu = build_row_menu(&history_no_folders, 96).unwrap();
        assert_eq!(GetMenuItemCount(Some(menu.handle())), 3);
        assert_eq!(GetMenuItemID(menu.handle(), 1) as usize, MENU_PIN, "フォルダが無いのに子メニューにした");
        let menu = build_row_menu(&pinned_no_folders, 96).unwrap();
        assert_eq!(GetMenuItemCount(Some(menu.handle())), 3, "フォルダが無いのに移動を出した");

        // フォルダの行: 開く・移動（子メニュー）・名前の変更...・削除...。今いる所は灰色で、選ぶと移動になる
        let folder = RowMenu { folder: true, ..pinned.clone() };
        let menu = build_row_menu(&folder, 96).unwrap();
        assert_eq!(GetMenuItemCount(Some(menu.handle())), 4);
        assert_eq!(GetMenuItemID(menu.handle(), 0) as usize, MENU_SEND);
        assert_eq!(GetMenuItemID(menu.handle(), 2) as usize, MENU_RENAME);
        let sub = GetSubMenu(menu.handle(), 1);
        assert_eq!(GetMenuItemCount(Some(sub)), 3);
        assert_ne!(GetMenuState(sub, 1, MF_BYPOSITION) & MF_GRAYED.0, 0, "今いる所が灰色でない");
        assert_eq!(row_command(MENU_TARGET_BASE + 2, &folder), Some(RowCommand::Move(Some(nested))));
        // ほかに入れる先が無ければ（ルートだけ）出さない
        let folder_alone = RowMenu { folder: true, ..pinned_no_folders.clone() };
        assert_eq!(GetMenuItemCount(Some(build_row_menu(&folder_alone, 96).unwrap().handle())), 3);
    }
}

thread_local! {
    /// メニューのモーダルループの中でタイマーから行うこと（テスト用）
    static IN_MENU: RefCell<Option<Box<dyn FnOnce()>>> = RefCell::new(None);
    /// 予備のタイマー（メニューが閉じなかったときに閉じてテストを止めない）の ID と、使われたか
    static FALLBACK: Cell<(usize, bool)> = const { Cell::new((0, false)) };
    /// `IN_MENU` を行うタイマーの ID（メニューを出さなかったとき、後のテストの仕掛けを奪わないよう片付ける）
    static PRIMARY: Cell<usize> = const { Cell::new(0) };
}

unsafe extern "system" fn run_in_menu(_hwnd: HWND, _msg: u32, id: usize, _time: u32) {
    unsafe {
        let _ = KillTimer(None, id);
    }
    if let Some(f) = IN_MENU.with(|slot| slot.borrow_mut().take()) {
        f();
    }
}

unsafe extern "system" fn fallback_close(_hwnd: HWND, _msg: u32, id: usize, _time: u32) {
    unsafe {
        let _ = KillTimer(None, id);
        let _ = EndMenu();
    }
    FALLBACK.with(|f| f.set((0, true)));
}

/// メニューを出す前に、モーダルループの中で `f` を行う仕掛けを置く。あわせて、3秒たっても
/// メニューが閉じていなければ閉じる予備のタイマーを置く（`finish_menu_test` で片付ける）。
fn during_menu(f: impl FnOnce() + 'static) {
    IN_MENU.with(|slot| *slot.borrow_mut() = Some(Box::new(f)));
    unsafe {
        PRIMARY.with(|p| p.set(SetTimer(None, 0, 150, Some(run_in_menu))));
        let fallback = SetTimer(None, 0, 3000, Some(fallback_close));
        FALLBACK.with(|f| f.set((fallback, false)));
    }
}

/// タイマー（予備と、`IN_MENU` を行うもの）を片付け、予備が使われた（= 仕掛けではメニューが閉じ
/// なかった）かを返す。使われなかった `IN_MENU` は残す（呼び出し側が確かめて片付ける）。
fn finish_menu_test() -> bool {
    let (id, used) = FALLBACK.with(|f| f.replace((0, false)));
    let primary = PRIMARY.with(|p| p.replace(0));
    unsafe {
        for timer in [id, primary] {
            if timer != 0 {
                let _ = KillTimer(None, timer);
            }
        }
    }
    used
}

fn context_menu_at(window: &ViewerWindow, x: i32, y: i32) {
    let lparam = ((y as u16 as u32) << 16 | (x as u16 as u32)) as isize;
    unsafe {
        SendMessageW(window.hwnd(), WM_CONTEXTMENU, Some(WPARAM(list(window).0 as usize)), Some(LPARAM(lparam)));
    }
}

/// キーボード（Shift+F10 など）から開いたメニューは、隠す・終了の要求（`cancel_modal`）で閉じ、
/// 操作は伝えない。メニューの表示中フラグは下りる。
#[test]
fn keyboard_menu_is_closed_by_cancel_without_command() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, ids) = window_with_rows(&["a", "b"], 1);
    *recorder.menu.borrow_mut() =
        Some(RowMenu { can_pin: true, has_image: false, has_text: true, ..RowMenu::default() });
    let hwnd = window.hwnd();
    let (measured, drawn) = crate::menu_draw::test_support::counts();
    during_menu(move || {
        assert!(unsafe { ctx_ref(hwnd) }.unwrap().menu_open.get(), "メニューの表示中になっていない");
        cancel_modal(hwnd);
    });
    context_menu_at(&window, -1, -1);
    assert!(!finish_menu_test(), "cancel_modal でメニューが閉じなかった");
    // 右クリックメニュー（送る・ピン留め・テキスト変換・削除の4行）は自前描画の経路を通る
    let (measured_after, drawn_after) = crate::menu_draw::test_support::counts();
    assert!(measured_after >= measured + 4 && drawn_after >= drawn + 4, "自前描画の経路を通っていない");
    assert_eq!(recorder.menu_requests.borrow().as_slice(), [ids[1]]);
    assert!(recorder.commands.borrow().is_empty());
    assert!(!modal_is_open(hwnd));
    // 閉じた後に自分を起こす（メニューの表示中に保留した通知を出させる）
    let before = recorder.wakes.get();
    pump(hwnd, 30);
    assert_eq!(recorder.wakes.get(), before + 1, "閉じた後に起こしていない");
}

/// メニューのモーダルループの中で終了の要求が来たとき（トレイの「終了」・トレイなしで閉じる）、
/// アプリは `cancel_modal` でメニューを閉じてから `PostQuitMessage` を呼ぶ（`App::begin_exit`）。
/// この順で、メニューは閉じ、WM_QUIT が残る（メインのメッセージループが抜けられる）。
/// `PostQuitMessage` だけではメニューは閉じない（メッセージボックスとは違う）ので、`cancel_modal` を省かない。
#[test]
fn menu_closed_by_cancel_before_quit_leaves_wm_quit() {
    use windows::Win32::UI::WindowsAndMessaging::{PostQuitMessage, WM_QUIT};
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, _ids) = window_with_rows(&["a"], 0);
    *recorder.menu.borrow_mut() =
        Some(RowMenu { can_pin: false, has_image: false, has_text: false, ..RowMenu::default() });
    let hwnd = window.hwnd();
    during_menu(move || {
        cancel_modal(hwnd);
        unsafe { PostQuitMessage(0) };
    });
    context_menu_at(&window, -1, -1);
    assert!(!finish_menu_test(), "メニューが閉じなかった");
    assert!(recorder.commands.borrow().is_empty());
    // メインのメッセージループと同じく、残っているメッセージを順に処理すると WM_QUIT が来る
    // （PostQuitMessage の WM_QUIT は、ほかの投稿されたメッセージ（閉じた後の起床など）の後に届く）
    let mut quit = false;
    for _ in 0..100 {
        let mut msg = MSG::default();
        if !unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            break;
        }
        if msg.message == WM_QUIT {
            quit = true;
            break;
        }
        unsafe { DispatchMessageW(&msg) };
    }
    assert!(quit, "WM_QUIT が残っていない");
}

/// マウスで行の上を右クリックすると、その行だけを選んでからメニューを出す。行の無い所では
/// メニューを出さない。
#[test]
fn right_click_selects_row_first_and_empty_area_shows_no_menu() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, ids) = window_with_rows(&["a", "b"], 0);
    *recorder.menu.borrow_mut() =
        Some(RowMenu { can_pin: true, has_image: false, has_text: false, ..RowMenu::default() });
    let list = list(&window);
    let hwnd = window.hwnd();
    let screen = |index: usize, below: bool| unsafe {
        let mut rc = RECT { left: LVIR_BOUNDS as i32, ..Default::default() };
        SendMessageW(list, LVM_GETITEMRECT, Some(WPARAM(index)), Some(LPARAM(&mut rc as *mut _ as isize)));
        let height = rc.bottom - rc.top;
        let mut pt = POINT { x: rc.left + 10, y: if below { rc.bottom + height } else { rc.top + height / 2 } };
        let _ = ClientToScreen(list, &mut pt);
        pt
    };
    let on_second = screen(1, false);
    during_menu(move || cancel_modal(hwnd));
    context_menu_at(&window, on_second.x, on_second.y);
    assert!(!finish_menu_test(), "cancel_modal でメニューが閉じなかった");
    assert_eq!(recorder.menu_requests.borrow().as_slice(), [ids[1]]);
    assert_eq!(selected_index(list), Some(1), "右クリックした行を選んでいない");

    let below_last = screen(1, true);
    // 誤って出た場合に止まらないよう、仕掛けは置いておく
    during_menu(move || cancel_modal(hwnd));
    context_menu_at(&window, below_last.x, below_last.y);
    finish_menu_test();
    IN_MENU.with(|slot| slot.borrow_mut().take());
    assert_eq!(recorder.menu_requests.borrow().len(), 1, "行の無い所でメニューを出した");
}

// --- ウィンドウとメニューバー ---

/// メニューバーは「ツール」「ヘルプ」。どの項目も選べる。最前面に表示の
/// 切り替えは、ウィンドウの最前面の属性とメニューのチェックを合わせる。
#[test]
fn menu_bar_and_topmost() {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetMenuItemCount, GetMenuState, GetSubMenu, GetWindowLongW, WS_EX_TOPMOST,
    };
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let hwnd = window.hwnd();
    unsafe {
        let bar = GetMenu(hwnd);
        assert_eq!(GetMenuItemCount(Some(bar)), 2);
        let tools = GetSubMenu(bar, 0);
        let state = |menu: HMENU, id: u16| GetMenuState(menu, id as u32, MF_BYCOMMAND);
        assert_eq!(state(tools, CMD_SETTINGS) & MF_GRAYED.0, 0, "設定が選べない");
        assert_eq!(state(tools, CMD_CLEAR_HISTORY) & MF_GRAYED.0, 0);
        assert_eq!(state(tools, CMD_CLEAR_CLIPBOARD) & MF_GRAYED.0, 0);
        assert_eq!(state(GetSubMenu(bar, 1), CMD_ABOUT) & MF_GRAYED.0, 0, "バージョン情報が選べない");

        let topmost = || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        assert!(!topmost());
        set_topmost(hwnd, true);
        assert!(topmost());
        assert_ne!(state(tools, CMD_TOPMOST) & MF_CHECKED.0, 0);
        set_topmost(hwnd, false);
        assert!(!topmost());
        assert_eq!(state(tools, CMD_TOPMOST) & MF_CHECKED.0, 0);
    }
}

/// メニューバーのドロップダウン（「ツール」）を開くと、項目を自前で描く。ドロップダウンのアクセスキー
/// （`(&H)` など）は `WM_MENUCHAR` で位置が返る。
#[test]
fn menu_bar_dropdown_is_owner_drawn_and_mnemonics_resolve() {
    use windows::Win32::UI::WindowsAndMessaging::{GetSubMenu, MNC_EXECUTE, SW_SHOWNOACTIVATE};
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let hwnd = window.hwnd();
    let tools = unsafe { GetSubMenu(GetMenu(hwnd), 0) };
    let ask = |c: char| unsafe {
        SendMessageW(hwnd, WM_MENUCHAR, Some(WPARAM(c as usize | (0x10 << 16))), Some(LPARAM(tools.0 as isize)))
    };
    let execute = |pos: u32| LRESULT(((MNC_EXECUTE << 16) | pos) as isize);
    // 位置: 0 設定・1 区切り線・2 履歴のクリア・3 クリップボードのクリア・4 データのチェック・5 区切り線・6 最前面
    assert_eq!(ask('h'), execute(2));
    assert_eq!(ask('C'), execute(3));
    assert_eq!(ask('d'), execute(4));
    assert_eq!(ask('t'), execute(6));
    assert_eq!(ask('s'), execute(0), "「設定」を候補にしていない");

    // ドロップダウンのメニューをオーナー（ビューアのウィンドウ）の下で出し、項目が自前描画の経路を通ることを見る
    // （テストのウィンドウはアクティブにしないので、メニューバーからは開かず、ドロップダウンを直接出す）
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    let (measured, drawn) = crate::menu_draw::test_support::counts();
    during_menu(|| unsafe {
        let _ = EndMenu();
    });
    unsafe {
        let _ = TrackPopupMenu(tools, TPM_RETURNCMD, 100, 100, Some(0), hwnd, None);
    }
    assert!(!finish_menu_test(), "ドロップダウンが閉じなかった");
    let (measured_after, drawn_after) = crate::menu_draw::test_support::counts();
    assert!(measured_after >= measured + 6 && drawn_after >= drawn + 6, "ドロップダウンを自前で描いていない");
}

/// DPI が変わるとメニューバーを作り直して付け替え、古いメニューバーは破棄する。「最前面に表示」の
/// チェックは引き継ぐ。メニューの表示中は作り直さずに保留し、閉じた後の起床で行う。ウィンドウの破棄では、
/// メニューバーを外してから破棄する。
#[test]
fn menu_bar_is_rebuilt_on_dpi_change_and_released_with_window() {
    use windows::Win32::UI::WindowsAndMessaging::{GetMenuState, GetSubMenu, IsMenu};
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let hwnd = window.hwnd();
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    set_topmost(hwnd, true);
    let first = unsafe { GetMenu(hwnd) };
    let dpi = unsafe { GetDpiForWindow(hwnd) };

    rebuild_menu_bar(hwnd, ctx, dpi * 2);
    let second = unsafe { GetMenu(hwnd) };
    assert_ne!(first, second, "付け替えていない");
    assert!(!unsafe { IsMenu(first) }.as_bool(), "古いメニューバーを破棄していない");
    assert_eq!(ctx.menu_bar.borrow().as_ref().map(MenuBar::dpi), Some(dpi * 2));
    let checked = unsafe { GetMenuState(GetSubMenu(second, 0), CMD_TOPMOST as u32, MF_BYCOMMAND) } & MF_CHECKED.0;
    assert_ne!(checked, 0, "最前面のチェックを引き継いでいない");

    let last = unsafe { GetMenu(hwnd) };
    drop(window);
    assert!(!unsafe { IsMenu(last) }.as_bool(), "ウィンドウの破棄でメニューバーを破棄していない");
}

/// 右クリックメニュー・確認ダイアログの表示中に DPI が変わっても、メニューバーは付け替えない（表示中の
/// メニューを差し替え・解放しない）。閉じた後に、製品側が投げる起床（`WM_APP_WAKE`）で付け替える。
#[test]
fn menu_bar_rebuild_waits_until_menu_or_dialog_closes() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, _ids) = window_with_rows(&["a"], 0);
    *recorder.menu.borrow_mut() =
        Some(RowMenu { can_pin: false, has_image: false, has_text: false, ..RowMenu::default() });
    let hwnd = window.hwnd();
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    // 表示中に DPI の変更（同じ DPI で、今の位置と大きさを勧める）を届け、そのときの様子を記録する
    let seen: Rc<Cell<Option<(bool, bool)>>> = Rc::default();
    let during = |seen: Rc<Cell<Option<(bool, bool)>>>, before: isize| {
        move || unsafe {
            let mut rc = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rc);
            let param = WPARAM(((dpi as usize) << 16) | dpi as usize);
            SendMessageW(hwnd, WM_DPICHANGED, Some(param), Some(LPARAM(&rc as *const _ as isize)));
            let pending = ctx_ref(hwnd).is_some_and(|c| c.menu_bar_pending.get());
            seen.set(Some((pending, GetMenu(hwnd).0 as isize == before)));
            cancel_modal(hwnd);
        }
    };

    let before = unsafe { GetMenu(hwnd) };
    during_menu(during(Rc::clone(&seen), before.0 as isize));
    context_menu_at(&window, -1, -1);
    assert!(!finish_menu_test(), "右クリックメニューが閉じなかった");
    assert_eq!(seen.take(), Some((true, true)), "右クリックメニューの表示中に保留しなかった（保留, 付け替えていない）");
    assert_eq!(unsafe { GetMenu(hwnd) }, before, "起床の前に付け替えた");
    pump(hwnd, 30);
    assert!(!ctx.menu_bar_pending.get(), "閉じた後の起床で作り直していない");
    assert_ne!(unsafe { GetMenu(hwnd) }, before);

    let before = unsafe { GetMenu(hwnd) };
    during_dialog(hwnd, during(Rc::clone(&seen), before.0 as isize));
    send_command(hwnd, CMD_CLEAR_HISTORY);
    assert!(!finish_menu_test(), "確認ダイアログが閉じなかった");
    assert_eq!(seen.take(), Some((true, true)), "確認ダイアログの表示中に保留しなかった（保留, 付け替えていない）");
    pump(hwnd, 30);
    assert!(!ctx.menu_bar_pending.get(), "閉じた後の起床で作り直していない");
    assert_ne!(unsafe { GetMenu(hwnd) }, before);
}

/// ウィンドウの大きさ: クライアント領域が指定の大きさ（96 DPI 基準）になり、最小の大きさは
/// クライアント領域で 400×300。最大化・最小化の大きさは覚えない。
#[test]
fn client_size_minimum_and_normal_size() {
    use windows::Win32::UI::WindowsAndMessaging::{SIZE_MAXIMIZED, SIZE_MINIMIZED};
    let _gui = crate::tray::lock_gui_resource_tests();
    let recorder = Rc::new(Recorder::default());
    let handler: Rc<dyn ViewerHandler> = recorder.clone();
    let window = ViewerWindow::create("CLCLR viewer size test", (640, 480), None, handler).unwrap();
    let hwnd = window.hwnd();
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    assert_eq!((unscale(rc.right, dpi), unscale(rc.bottom, dpi)), (640, 480));
    assert_eq!(normal_size(hwnd), Some((640, 480)));

    let mut info = MINMAXINFO::default();
    unsafe {
        SendMessageW(hwnd, WM_GETMINMAXINFO, None, Some(LPARAM(&mut info as *mut _ as isize)));
    }
    let (w, h) = window_size_for_client((crate::config::VIEWER_MIN_WIDTH, crate::config::VIEWER_MIN_HEIGHT), dpi);
    assert_eq!((info.ptMinTrackSize.x, info.ptMinTrackSize.y), (w, h));

    for kind in [SIZE_MAXIMIZED, SIZE_MINIMIZED] {
        let lparam = (2000 << 16 | 3000) as isize;
        unsafe {
            SendMessageW(hwnd, WM_SIZE, Some(WPARAM(kind as usize)), Some(LPARAM(lparam)));
        }
        assert_eq!(normal_size(hwnd), Some((640, 480)), "最大化・最小化の大きさを覚えた");
    }
    let (w, h) = window_size_for_client((800, 600), dpi);
    unsafe {
        let _ = SetWindowPos(hwnd, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    assert_eq!(normal_size(hwnd), Some((800, 600)));
}

/// 作業領域に収める計算。タスクバーが下・上・左・右のどこにあっても、作業領域の4辺で決まる。
/// 左右と下は枠の太さまではみ出してよく、上ははみ出させない。作業領域より大きい向きは左・上をそろえる。
#[test]
fn fit_into_keeps_window_inside_work_area_on_every_taskbar_edge() {
    let rect = |x: i32, y: i32, w: i32, h: i32| RECT { left: x, top: y, right: x + w, bottom: y + h };
    let screen = (1920, 1080);
    // タスクバー（高さ・幅 48）が下・上・左・右にあるときの作業領域
    let bottom = rect(0, 0, screen.0, screen.1 - 48);
    let top = rect(0, 48, screen.0, screen.1 - 48);
    let left = rect(48, 0, screen.0 - 48, screen.1);
    let right = rect(0, 0, screen.0 - 48, screen.1);
    let (frame_x, frame_bottom) = (8, 8);
    for work in [bottom, top, left, right] {
        // 中にあれば動かさない
        assert_eq!(fit_into(rect(300, 200, 800, 600), work, frame_x, frame_bottom), (300, 200));
        // 左上の外（タスクバーの上を含む）からは、作業領域の左上へ。左は枠の分まで、上ははみ出させない
        assert_eq!(fit_into(rect(-500, -500, 800, 600), work, frame_x, frame_bottom), (work.left - frame_x, work.top));
        // 右下の外からは、右・下の端へ（枠の分まではみ出してよい）
        assert_eq!(
            fit_into(rect(5000, 5000, 800, 600), work, frame_x, frame_bottom),
            (work.right + frame_x - 800, work.bottom + frame_bottom - 600)
        );
    }
    // 枠の分だけ外に出ているウィンドウは動かさない
    assert_eq!(fit_into(rect(-8, 0, 800, 1040), bottom, frame_x, frame_bottom), (-8, 0));
    // 作業領域より大きい向きは左・上をそろえる
    assert_eq!(fit_into(rect(100, 100, 3000, 2000), top, frame_x, frame_bottom), (-frame_x, 48));
    // 負の座標のモニター（主モニターの左）でも同じ
    let negative = rect(-1920, -200, 1920, 1032);
    assert_eq!(fit_into(rect(-100, 100, 800, 600), negative, frame_x, frame_bottom), (-800 + frame_x, 100));
}

/// 主モニターの作業領域（テスト用）。
fn primary_work_area() -> RECT {
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        assert!(GetMonitorInfoW(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY), &mut info).as_bool());
    }
    info.rcWork
}

fn window_rect(hwnd: HWND) -> RECT {
    let mut rc = RECT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rc) }.unwrap();
    rc
}

/// 保存した位置にウィンドウを作り、その位置を覚える。動かすと覚え直し、最大化・最小化中の位置は覚えない。
#[test]
fn create_at_saved_position_and_remember_normal_position() {
    use windows::Win32::UI::WindowsAndMessaging::{GWL_STYLE, WS_MAXIMIZE};
    let _gui = crate::tray::lock_gui_resource_tests();
    let work = primary_work_area();
    let saved = (work.left + 40, work.top + 30);
    let recorder = Rc::new(Recorder::default());
    let handler: Rc<dyn ViewerHandler> = recorder.clone();
    let window = ViewerWindow::create("CLCLR viewer position test", (400, 300), Some(saved), handler).unwrap();
    let hwnd = window.hwnd();
    let rc = window_rect(hwnd);
    assert_eq!((rc.left, rc.top), saved);
    assert_eq!(normal_position(hwnd), Some(saved));

    let moved = (saved.0 + 10, saved.1 + 20);
    unsafe {
        let _ = SetWindowPos(hwnd, None, moved.0, moved.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    assert_eq!(normal_position(hwnd), Some(moved));

    // 最大化中（スタイルだけ立てて表示はしない）に動いても覚えない
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style | WS_MAXIMIZE.0 as isize);
        let _ = SetWindowPos(hwnd, None, saved.0, saved.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style);
    }
    assert_eq!(normal_position(hwnd), Some(moved), "最大化中の位置を覚えた");
}

/// 表示するとき、作業領域からはみ出していれば収める（動作中にタイトルバーをつかめない所へ動かしても、
/// 出し直せば戻る）。収まっていれば動かさない。
#[test]
fn show_fits_window_moved_outside_work_area() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let work = primary_work_area();
    let inside = (work.left + 40, work.top + 30);
    let recorder = Rc::new(Recorder::default());
    let handler: Rc<dyn ViewerHandler> = recorder.clone();
    let window = ViewerWindow::create("CLCLR viewer show fit test", (400, 300), Some(inside), handler).unwrap();
    let hwnd = window.hwnd();

    show(hwnd);
    let rc = window_rect(hwnd);
    assert_eq!((rc.left, rc.top), inside, "収まっているウィンドウを動かした");
    hide(hwnd);

    // 作業領域の左端から大きくはみ出させる（左にタスクバーがあってその下へ動かした場合と同じ形）
    let outside = (work.left - 300, work.top + 30);
    unsafe {
        let _ = SetWindowPos(hwnd, None, outside.0, outside.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    show(hwnd);
    let rc = window_rect(hwnd);
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        assert!(GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool());
    }
    let (frame_x, _) = frame_thickness(unsafe { GetDpiForWindow(hwnd) });
    assert!(rc.left >= info.rcWork.left - frame_x, "作業領域 {:?} の外のまま: {rc:?}", info.rcWork);
    assert_eq!(normal_position(hwnd), Some((rc.left, rc.top)));
    hide(hwnd);
}

/// 保存した位置のウィンドウがどのモニターにも重ならなければ（モニターを外したときなど）、その位置を使わない。
#[test]
fn create_ignores_position_off_every_monitor() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let recorder = Rc::new(Recorder::default());
    let handler: Rc<dyn ViewerHandler> = recorder.clone();
    let window =
        ViewerWindow::create("CLCLR viewer off-screen test", (400, 300), Some((100_000, 100_000)), handler).unwrap();
    let hwnd = window.hwnd();
    let rc = window_rect(hwnd);
    assert!(!unsafe { MonitorFromRect(&rc, MONITOR_DEFAULTTONULL) }.is_invalid(), "画面の外に作った: {rc:?}");
    assert_eq!(normal_position(hwnd), Some((rc.left, rc.top)));
}

/// 保存した位置のウィンドウが作業領域から一部はみ出していれば、いちばん重なるモニターの作業領域に収める。
#[test]
fn create_fits_partly_outside_position_into_work_area() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let work = primary_work_area();
    // 主モニターの作業領域の右下の角に、ウィンドウの大部分がはみ出す位置
    let saved = (work.right - 100, work.bottom - 50);
    let recorder = Rc::new(Recorder::default());
    let handler: Rc<dyn ViewerHandler> = recorder.clone();
    let window = ViewerWindow::create("CLCLR viewer fit test", (400, 300), Some(saved), handler).unwrap();
    let hwnd = window.hwnd();
    let rc = window_rect(hwnd);
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        assert!(GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool());
    }
    let (frame_x, frame_bottom) = frame_thickness(unsafe { GetDpiForWindow(hwnd) });
    let w = info.rcWork;
    assert_ne!((rc.left, rc.top), saved, "動かしていない");
    assert!(
        rc.left >= w.left - frame_x
            && rc.right <= w.right + frame_x
            && rc.top >= w.top
            && rc.bottom <= w.bottom + frame_bottom,
        "作業領域 {w:?} に収まっていない: {rc:?}"
    );
    assert_eq!(normal_position(hwnd), Some((rc.left, rc.top)));
}

/// ツリーの「履歴」は件数を添えて表示し、件数だけが変わったときは項目の表示名だけを
/// 書き換える（作り直さない）。項目にはアイコンを付ける。
#[test]
fn tree_shows_history_count_and_icons() {
    use windows::Win32::UI::Controls::{TVGN_CHILD, TVGN_NEXT, TVGN_ROOT, TVM_GETITEMW, TVM_GETNEXTITEM};
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let hwnd = window.hwnd();
    let tree = unsafe { GetDlgItem(Some(hwnd), ID_TREE).unwrap() };
    let folder = Uuid::new_v4();
    let nodes = vec![
        TreeNode { label: HISTORY_LABEL.into(), source: Source::History, children: vec![] },
        TreeNode {
            label: "ピン留め".into(),
            source: Source::Pinned(None),
            children: vec![TreeNode { label: "f".into(), source: Source::Pinned(Some(folder)), children: vec![] }],
        },
    ];
    let item = |flag: u32, from: isize| unsafe {
        SendMessageW(tree, TVM_GETNEXTITEM, Some(WPARAM(flag as usize)), Some(LPARAM(from))).0
    };
    let read = |handle: isize| -> (String, i32) {
        let mut buf = [0u16; 64];
        let mut tv = TVITEMW {
            mask: TVIF_HANDLE | TVIF_TEXT | TVIF_IMAGE,
            hItem: HTREEITEM(handle),
            pszText: PWSTR(buf.as_mut_ptr()),
            cchTextMax: buf.len() as i32,
            ..Default::default()
        };
        unsafe {
            SendMessageW(tree, TVM_GETITEMW, None, Some(LPARAM(&mut tv as *mut _ as isize)));
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        (String::from_utf16_lossy(&buf[..len]), tv.iImage)
    };
    set_history_count(hwnd, 3);
    set_tree(hwnd, &nodes, Source::History);
    let history = item(TVGN_ROOT, 0);
    let pinned = item(TVGN_NEXT, history);
    let child = item(TVGN_CHILD, pinned);
    assert_eq!(read(history), ("履歴 (3)".to_string(), 0));
    assert_eq!(read(pinned), ("ピン留め".to_string(), 2));
    assert_eq!(read(child), ("f".to_string(), 1));

    set_history_count(hwnd, 12);
    assert_eq!(item(TVGN_ROOT, 0), history, "件数の変化でツリーを作り直した");
    assert_eq!(read(history).0, "履歴 (12)");
    assert!(!unsafe { ctx_ref(hwnd) }.unwrap().metrics.borrow().tree_images.is_invalid());
}

thread_local! {
    /// 確認ダイアログのテストの予備のタイマーが閉じるウィンドウ（ビューア）
    static DIALOG_OWNER: Cell<isize> = const { Cell::new(0) };
}

unsafe extern "system" fn fallback_cancel_dialog(_hwnd: HWND, _msg: u32, id: usize, _time: u32) {
    unsafe {
        let _ = KillTimer(None, id);
    }
    cancel_modal(HWND(DIALOG_OWNER.with(Cell::get) as *mut _));
    FALLBACK.with(|f| f.set((0, true)));
}

/// 確認ダイアログを出す前に、そのモーダルループの中で `f` を行う仕掛けを置く（3秒たっても
/// 閉じていなければキャンセルで閉じる予備のタイマーも置く。`finish_menu_test` で片付ける）。
fn during_dialog(owner: HWND, f: impl FnOnce() + 'static) {
    DIALOG_OWNER.with(|o| o.set(owner.0 as isize));
    IN_MENU.with(|slot| *slot.borrow_mut() = Some(Box::new(f)));
    unsafe {
        PRIMARY.with(|p| p.set(SetTimer(None, 0, 300, Some(run_in_menu))));
        let fallback = SetTimer(None, 0, 3000, Some(fallback_cancel_dialog));
        FALLBACK.with(|f| f.set((fallback, false)));
    }
}

fn send_command(hwnd: HWND, id: u16) {
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(id as usize)), Some(LPARAM(0)));
    }
}

/// 履歴のクリアは確認で「削除」を選んだときだけハンドラへ伝える。表示中は `modal_is_open`。
/// 隠す要求（閉じる）・`cancel_modal` ではキャンセルになり、伝えない。
#[test]
fn clear_history_is_reported_only_after_confirmation() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    let hwnd = window.hwnd();

    during_dialog(hwnd, move || {
        let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
        assert!(modal_is_open(hwnd), "確認の表示中になっていない");
        unsafe {
            SendMessageW(
                HWND(ctx.dialog.get() as *mut _),
                TDM_CLICK_BUTTON.0 as u32,
                Some(WPARAM(CONFIRM_DELETE as usize)),
                Some(LPARAM(0)),
            );
        }
    });
    send_command(hwnd, CMD_CLEAR_HISTORY);
    assert!(!finish_menu_test(), "「削除」で閉じなかった");
    assert_eq!(recorder.tools.borrow().as_slice(), [ToolCommand::ClearHistory]);
    assert!(!modal_is_open(hwnd));

    during_dialog(hwnd, move || cancel_modal(hwnd));
    send_command(hwnd, CMD_CLEAR_HISTORY);
    assert!(!finish_menu_test(), "cancel_modal で閉じなかった");

    recorder.hide_on_close.set(true);
    during_dialog(hwnd, move || unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    });
    send_command(hwnd, CMD_CLEAR_HISTORY);
    assert!(!finish_menu_test(), "閉じる要求で確認が閉じなかった");
    assert_eq!(recorder.tools.borrow().len(), 1, "キャンセルなのに伝えた");
    // 閉じた後に自分を起こす（表示中に保留した通知を出させる）
    let before = recorder.wakes.get();
    pump(hwnd, 30);
    assert!(recorder.wakes.get() > before, "閉じた後に起こしていない");
}

/// データのチェックの結果: 見つかったものがあれば「削除」のときだけ true。「キャンセル」・
/// `cancel_modal` では false。表示中は `modal_is_open`。何も無ければ知らせるだけ（false）。削除の結果も同じく
/// 追跡して閉じられる。
#[test]
fn data_report_dialog_returns_true_only_for_delete() {
    use crate::datacheck::FileEntry;
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let hwnd = window.hwnd();
    let found = DataReport { orphans: vec![FileEntry { name: "x".into(), size: 1 }], ..DataReport::default() };
    let click = move |id: i32| {
        move || {
            assert!(modal_is_open(hwnd), "結果の表示中になっていない");
            let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
            unsafe {
                SendMessageW(
                    HWND(ctx.dialog.get() as *mut _),
                    TDM_CLICK_BUTTON.0 as u32,
                    Some(WPARAM(id as usize)),
                    Some(LPARAM(0)),
                );
            }
        }
    };
    during_dialog(hwnd, click(CONFIRM_DELETE));
    assert!(show_data_report(hwnd, &found));
    assert!(!finish_menu_test());
    during_dialog(hwnd, click(IDCANCEL.0));
    assert!(!show_data_report(hwnd, &found));
    assert!(!finish_menu_test());
    during_dialog(hwnd, move || cancel_modal(hwnd));
    assert!(!show_data_report(hwnd, &found));
    assert!(!finish_menu_test(), "cancel_modal で閉じなかった");
    during_dialog(hwnd, click(IDCLOSE.0));
    assert!(!show_data_report(hwnd, &DataReport::default()));
    assert!(!finish_menu_test());
    during_dialog(hwnd, move || cancel_modal(hwnd));
    show_clean_result(hwnd, &CleanResult::default());
    assert!(!finish_menu_test(), "削除の結果が cancel_modal で閉じなかった");
    assert!(!modal_is_open(hwnd));
}

/// 保存先のフォルダの権限の警告: 「今後は確かめない」のときだけ `StopChecking`。「このまま使う」・Esc（キャンセル）・
/// `cancel_modal`（隠す・終了の要求）は `Continue`。表示中は `modal_is_open`。ほかのダイアログの表示中は出さない
/// （`NotShown`）。
#[test]
fn folder_report_dialog_choices() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let hwnd = window.hwnd();
    let report = FolderReport {
        dir: std::path::PathBuf::from(r"C:\Tools\CLCLR"),
        unverified: vec![Unverified::NoAcl],
        ..FolderReport::default()
    };
    let click = move |id: i32| {
        move || {
            assert!(modal_is_open(hwnd), "警告の表示中になっていない");
            let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
            unsafe {
                SendMessageW(
                    HWND(ctx.dialog.get() as *mut _),
                    TDM_CLICK_BUTTON.0 as u32,
                    Some(WPARAM(id as usize)),
                    Some(LPARAM(0)),
                );
            }
        }
    };
    during_dialog(hwnd, click(FOLDER_STOP_CHECKING));
    assert_eq!(show_folder_report(hwnd, &report), FolderChoice::StopChecking);
    assert!(!finish_menu_test());
    during_dialog(hwnd, click(FOLDER_CONTINUE));
    assert_eq!(show_folder_report(hwnd, &report), FolderChoice::Continue);
    assert!(!finish_menu_test());
    during_dialog(hwnd, click(IDCANCEL.0));
    assert_eq!(show_folder_report(hwnd, &report), FolderChoice::Continue);
    assert!(!finish_menu_test());
    during_dialog(hwnd, move || cancel_modal(hwnd));
    assert_eq!(show_folder_report(hwnd, &report), FolderChoice::Continue);
    assert!(!finish_menu_test(), "cancel_modal で閉じなかった");
    // ほかのダイアログ（警告そのもの）の表示中は出さない
    during_dialog(hwnd, move || {
        assert_eq!(show_folder_report(hwnd, &report_clone()), FolderChoice::NotShown);
        cancel_modal(hwnd);
    });
    assert_eq!(show_folder_report(hwnd, &report), FolderChoice::Continue);
    assert!(!finish_menu_test());
    assert!(!modal_is_open(hwnd));

    fn report_clone() -> FolderReport {
        FolderReport { unverified: vec![Unverified::Remote], ..FolderReport::default() }
    }
}

/// 結果の本文: 件数・大きさ・履歴とピン留めの内訳・対象外・調べていないこと（中身の破損）を書き、名前は「詳細」に
/// 先頭 20 件ずつ（残りは数）。
#[test]
fn data_report_and_clean_result_texts() {
    use crate::datacheck::{FileEntry, MissingItem, TempFile};
    let (content, details) = data_report_text(&DataReport::default());
    assert!(
        content.contains("問題は見つかりませんでした") && content.contains("中身の破損は調べていません"),
        "{content}"
    );
    assert!(details.is_empty());
    let ignored_only = DataReport { ignored: vec!["blobs\\desktop.ini".into()], ..DataReport::default() };
    let (content, details) = data_report_text(&ignored_only);
    assert!(content.contains("問題は見つかりませんでした") && content.contains("対象外のファイル: 1 件"), "{content}");
    assert!(details.contains("blobs\\desktop.ini"), "{details}");
    let report = DataReport {
        orphans: (0..25).map(|i| FileEntry { name: format!("o{i}"), size: 100 }).collect(),
        missing: vec![
            MissingItem { id: Uuid::new_v4(), pinned: false, label: "欠けた履歴".into() },
            MissingItem { id: Uuid::new_v4(), pinned: true, label: "欠けたピン".into() },
        ],
        temps: vec![TempFile { place: TempPlace::DataDir, name: "history.toml.tmp".into(), size: 2048 }],
        ignored: vec!["blobs\\desktop.ini".into()],
    };
    let (content, details) = data_report_text(&report);
    for part in [
        "25 件（2.4 KB）",
        "履歴 1 件・ピン留め 1 件",
        "1 件（2.0 KB）",
        "対象外のファイル: 1 件",
        "中身の破損は調べていません",
    ] {
        assert!(content.contains(part), "{part} が無い: {content}");
    }
    for part in [
        "blobs\\o0",
        "blobs\\o19",
        "ほか 5 件",
        "履歴: 欠けた履歴",
        "ピン留め: 欠けたピン",
        "history.toml.tmp",
        "blobs\\desktop.ini",
    ] {
        assert!(details.contains(part), "{part} が無い: {details}");
    }
    assert!(!details.contains("blobs\\o20"));
    let (content, details) = clean_result_text(&CleanResult {
        files_removed: 3,
        bytes_removed: 3 * 1_048_576,
        items_removed: 2,
        failures: vec!["blobs\\a: 使用中".into()],
        interrupted: true,
        index_error: Some("書けない".into()),
    });
    for part in ["3 件（3.0 MB）", "項目: 2 件", "途中でやめました", "書き直せませんでした", "1 件あります"]
    {
        assert!(content.contains(part), "{part} が無い: {content}");
    }
    assert!(details.contains("blobs\\a: 使用中"));
    assert_eq!(readable_bytes(1023), "1023 バイト");

    // 名前は出す分（先頭 20 件）だけ作り、合計は上限で止める
    let made = Cell::new(0usize);
    let text = list_names(
        "x",
        (0..100_000).map(|i| {
            made.set(made.get() + 1);
            format!("n{i}")
        }),
    );
    assert_eq!(made.get(), REPORT_LIST_MAX, "出さない名前まで作った");
    assert!(text.contains("ほか 99980 件"), "{text}");
    assert_eq!(total_size([u64::MAX, 1].into_iter()), u64::MAX);
    let huge = DataReport {
        orphans: vec![FileEntry { name: "a".into(), size: u64::MAX }, FileEntry { name: "b".into(), size: 1 }],
        ..DataReport::default()
    };
    assert!(data_report_text(&huge).0.contains("16777216.0 TB"));
}

/// 保存先のフォルダの権限の警告: 保存先・親のフォルダ・確かめられないものを本文で分けて書き、詳細には項目ごとの
/// 内容をアカウント名（引けなければ SID）で並べる。
#[test]
fn folder_report_text_separates_folder_ancestor_and_unverified() {
    use crate::folder_security::Finding;
    use std::path::PathBuf;
    let mut report = FolderReport { dir: PathBuf::from(r"C:\Tools\CLCLR"), ..FolderReport::default() };
    report.names.insert("S-1-5-11".into(), r"NT AUTHORITY\Authenticated Users".into());
    report.findings.push(Finding {
        path: PathBuf::from(r"C:\Tools\CLCLR\history.toml"),
        concern: Concern::Read,
        sids: vec!["S-1-5-11".into(), "S-1-5-21-9".into()],
        ancestor: false,
    });
    let (content, details) = folder_report_text(&report);
    assert!(content.contains(r"C:\Tools\CLCLR"), "{content}");
    // 読めるだけなら、書き換え・差し替えとは書かない
    assert!(content.contains("ほかのアカウントが、履歴を読むことのできる設定になっています。"), "{content}");
    assert!(!content.contains("書き換え") && !content.contains("差し替え"), "{content}");
    assert!(!content.contains("親のフォルダ"), "{content}");
    assert!(!content.contains("確かめられない"), "{content}");
    assert!(
        details.contains(r"C:\Tools\CLCLR\history.toml: NT AUTHORITY\Authenticated Users、S-1-5-21-9 が中身を読めます"),
        "{details}"
    );

    let report = FolderReport {
        dir: PathBuf::from(r"C:\Tools\CLCLR"),
        findings: vec![Finding {
            path: PathBuf::from(r"C:\Tools"),
            concern: Concern::Replace,
            sids: vec!["S-1-5-11".into()],
            ancestor: true,
        }],
        unverified: vec![Unverified::Link(PathBuf::from(r"C:\Tools\CLCLR\blobs"))],
        ..FolderReport::default()
    };
    let (content, details) = folder_report_text(&report);
    assert!(!content.contains("ほかのアカウントが"), "{content}");
    assert!(content.contains("親のフォルダが") && content.contains("確かめられないところ"), "{content}");
    assert!(details.contains("見つかったこと:") && details.contains("確かめられなかったこと:"), "{details}");
    assert!(details.contains(r"C:\Tools\CLCLR\blobs: リンク"), "{details}");
    // 削除・改名だけのときは、権限を変えられるとは書かない
    assert!(details.contains(r"C:\Tools: S-1-5-11 が、このフォルダかその中の項目を削除・改名できます"), "{details}");
    assert!(!details.contains("権限・所有者"), "{details}");
}

/// 本文の「ほかのアカウントができること」は、見つかった種類と項目に合わせる（exe の書き換えは差し替え、保存先の
/// フォルダへの書き込みは中の履歴と exe の両方、権限・所有者は権限の変更）。
#[test]
fn folder_report_text_lists_only_found_effects() {
    use crate::folder_security::Finding;
    use std::path::PathBuf;
    let dir = PathBuf::from(r"C:\Tools\CLCLR");
    let finding = |path: PathBuf, concern| Finding { path, concern, sids: vec!["S-1-5-11".into()], ancestor: false };
    let effects = |findings: Vec<Finding>| {
        let report = FolderReport { dir: dir.clone(), findings, ..FolderReport::default() };
        folder_report_text(&report).0
    };
    let exe_only = effects(vec![finding(dir.join("CLCLR.exe"), Concern::Write)]);
    assert!(exe_only.contains("ほかのアカウントが、CLCLR.exe を差し替えることのできる設定"), "{exe_only}");
    assert!(!exe_only.contains("履歴を読む") && !exe_only.contains("履歴を書き換え"), "{exe_only}");
    let folder = effects(vec![finding(dir.clone(), Concern::Write), finding(dir.join("blobs"), Concern::Permissions)]);
    assert!(
        folder.contains(
            "ほかのアカウントが、履歴を書き換え・削除する、CLCLR.exe を差し替える、権限を変えることのできる設定"
        ),
        "{folder}"
    );
    let blob = effects(vec![
        finding(dir.join("blobs").join("a_0.bin"), Concern::Write),
        finding(dir.clone(), Concern::Inherit),
    ]);
    assert!(
        blob.contains(
            "ほかのアカウントが、履歴を書き換え・削除する、中に新しく作られるファイルを読むか書き換えることのできる設定"
        ),
        "{blob}"
    );
    assert!(!blob.contains("CLCLR.exe を差し替える"), "{blob}");
}

/// ピン留めの行（先頭）と履歴の行を入れ、先頭を選んで表示する。
fn window_with_pinned_row() -> (ViewerWindow, Rc<Recorder>, Uuid) {
    let (window, recorder) = create_test_window();
    let pinned = Row { pinned: true, ..row("p") };
    let id = pinned.id;
    set_rows(window.hwnd(), vec![pinned, row("h")], false);
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;
        let _ = ShowWindow(window.hwnd(), SW_SHOWNOACTIVATE);
        set_item_state(list(&window), 0, LVIS_SELECTED.0 | LVIS_FOCUSED.0);
    }
    pump(window.hwnd(), 20);
    (window, recorder, id)
}

fn press_f2(window: &ViewerWindow) {
    use windows::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
    unsafe {
        SendMessageW(list(window), WM_KEYDOWN, Some(WPARAM(VK_F2.0 as usize)), Some(LPARAM(0)));
    }
}

/// 名前の変更のダイアログの入力欄。
fn name_edit(hwnd: HWND) -> HWND {
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    unsafe { GetDlgItem(Some(HWND(ctx.dialog.get() as *mut _)), crate::native::settings::IDC_RENAME_NAME).unwrap() }
}

/// ピン留めの行の F2 で名前の変更のダイアログが開き（表示中は `modal_is_open`、入力欄には今の名前）、
/// 「OK」のときだけ入力を伝える。「キャンセル」・`cancel_modal`・隠す要求（閉じる）・終了の後のやり直しの
/// タイマーでは閉じて伝えない。閉じた後に自分を起こす。履歴の行・アイテムが無いときは開かない。
#[test]
fn rename_dialog_reports_name_only_on_ok() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, id) = window_with_pinned_row();
    let hwnd = window.hwnd();
    *recorder.pinned_title.borrow_mut() = Some(Some("旧名".into()));

    let seen = Rc::new(RefCell::new(String::new()));
    let seen_in = Rc::clone(&seen);
    during_dialog(hwnd, move || {
        assert!(modal_is_open(hwnd), "名前の変更の表示中になっていない");
        let edit = name_edit(hwnd);
        *seen_in.borrow_mut() = window_text(edit);
        let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
        unsafe {
            let _ = SetWindowTextW(edit, w!("新名"));
            SendMessageW(HWND(ctx.dialog.get() as *mut _), WM_COMMAND, Some(WPARAM(IDOK.0 as usize)), Some(LPARAM(0)));
        }
    });
    press_f2(&window);
    assert!(!finish_menu_test(), "「OK」で閉じなかった");
    assert_eq!(seen.borrow().as_str(), "旧名");
    assert_eq!(recorder.renamed.borrow().as_slice(), [(id, "新名".to_string())]);
    assert!(!modal_is_open(hwnd));
    let before = recorder.wakes.get();
    pump(hwnd, 30);
    assert!(recorder.wakes.get() > before, "閉じた後に起こしていない");

    let cancel_button = move || {
        let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
        unsafe {
            SendMessageW(
                HWND(ctx.dialog.get() as *mut _),
                WM_COMMAND,
                Some(WPARAM(IDCANCEL.0 as usize)),
                Some(LPARAM(0)),
            );
        }
    };
    during_dialog(hwnd, cancel_button);
    press_f2(&window);
    assert!(!finish_menu_test(), "「キャンセル」で閉じなかった");
    during_dialog(hwnd, move || cancel_modal(hwnd));
    press_f2(&window);
    assert!(!finish_menu_test(), "cancel_modal で閉じなかった");
    CLOSE_RETRIES.with(|n| n.set(0));
    during_dialog(hwnd, move || retry_modal_close(hwnd));
    press_f2(&window);
    assert!(!finish_menu_test(), "やり直しのタイマーで閉じなかった");
    assert!(CLOSE_RETRIES.with(Cell::get) >= 1);
    assert_eq!(recorder.renamed.borrow().len(), 1, "キャンセルなのに伝えた");

    recorder.hide_on_close.set(true);
    during_dialog(hwnd, move || unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    });
    press_f2(&window);
    assert!(!finish_menu_test(), "閉じる要求で閉じなかった");
    assert_eq!(recorder.renamed.borrow().len(), 1, "キャンセルなのに伝えた");

    // 履歴の行・アイテムが無くなっていたときは開かない（開いたら予備のタイマーが閉じる）
    let opened = Rc::new(Cell::new(false));
    let (window, recorder, _id) = window_with_pinned_row();
    let hwnd = window.hwnd();
    *recorder.pinned_title.borrow_mut() = None;
    let opened_in = Rc::clone(&opened);
    during_dialog(hwnd, move || {
        opened_in.set(true);
        cancel_modal(hwnd);
    });
    press_f2(&window);
    unsafe {
        set_item_state(list(&window), -1, 0);
        set_item_state(list(&window), 1, LVIS_SELECTED.0 | LVIS_FOCUSED.0);
    }
    *recorder.pinned_title.borrow_mut() = Some(None);
    press_f2(&window);
    finish_menu_test();
    assert!(!opened.get(), "履歴の行・無いアイテムでダイアログを開いた");
    assert!(recorder.renamed.borrow().is_empty());
}

/// 確認ダイアログの表示中に終了の要求が来たとき（アプリは `cancel_modal` の後に
/// `PostQuitMessage`）、確認は閉じて伝えず、WM_QUIT が残る（メインのメッセージループが抜けられる）。
#[test]
fn dialog_closed_by_cancel_before_quit_leaves_wm_quit() {
    use windows::Win32::UI::WindowsAndMessaging::{PostQuitMessage, WM_QUIT};
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    let hwnd = window.hwnd();
    during_dialog(hwnd, move || {
        cancel_modal(hwnd);
        unsafe { PostQuitMessage(0) };
    });
    send_command(hwnd, CMD_CLEAR_HISTORY);
    assert!(!finish_menu_test(), "確認が閉じなかった");
    assert!(recorder.tools.borrow().is_empty());
    let mut quit = false;
    for _ in 0..100 {
        let mut msg = MSG::default();
        if !unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            break;
        }
        if msg.message == WM_QUIT {
            quit = true;
            break;
        }
        unsafe { DispatchMessageW(&msg) };
    }
    assert!(quit, "WM_QUIT が残っていない");
}

/// バージョン情報: 表示中は `modal_is_open`、タイトルは「バージョン情報」。「閉じる」・
/// `cancel_modal`・隠す要求（閉じる）のどれでも閉じ、ハンドラへは何も伝えない。
#[test]
fn about_dialog_is_tracked_and_closed_like_confirmation() {
    use windows::Win32::UI::WindowsAndMessaging::IDCLOSE;
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    let hwnd = window.hwnd();

    let title = Rc::new(RefCell::new(String::new()));
    let seen = Rc::clone(&title);
    during_dialog(hwnd, move || {
        let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
        assert!(modal_is_open(hwnd), "バージョン情報の表示中になっていない");
        let dialog = HWND(ctx.dialog.get() as *mut _);
        *seen.borrow_mut() = window_text(dialog);
        unsafe {
            SendMessageW(dialog, TDM_CLICK_BUTTON.0 as u32, Some(WPARAM(IDCLOSE.0 as usize)), Some(LPARAM(0)));
        }
    });
    send_command(hwnd, CMD_ABOUT);
    assert!(!finish_menu_test(), "「閉じる」で閉じなかった");
    assert_eq!(title.borrow().as_str(), "バージョン情報");
    assert!(!modal_is_open(hwnd));

    during_dialog(hwnd, move || cancel_modal(hwnd));
    send_command(hwnd, CMD_ABOUT);
    assert!(!finish_menu_test(), "cancel_modal で閉じなかった");

    recorder.hide_on_close.set(true);
    during_dialog(hwnd, move || unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    });
    send_command(hwnd, CMD_ABOUT);
    assert!(!finish_menu_test(), "閉じる要求でバージョン情報が閉じなかった");
    assert!(recorder.tools.borrow().is_empty(), "ハンドラへ操作を伝えた");

    let content = about_content();
    for line in [
        "Windows クリップボード履歴マネージャ",
        "Copyright (c) 2026 tsZ",
        "MIT License",
        "Based on CLCL by Ohno Tomoaki (nakkag/CLCL)",
    ] {
        assert!(content.contains(line), "本文に「{line}」がない");
    }
    assert!(content.starts_with(&format!("バージョン {}", env!("CARGO_PKG_VERSION"))));
}

/// ビューアの TaskDialog（バージョン情報）の表示中に設定画面を閉じても、閉じる要求はそのモーダルループの中か後で
/// 1回だけ処理され、ウィンドウは壊れない。
#[test]
fn settings_closed_during_viewer_dialog_is_destroyed_once() {
    use crate::native::settings::{OnClosed, OnOk, SettingsWindow};
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let hwnd = window.hwnd();
    let slot: Rc<RefCell<Option<SettingsWindow>>> = Rc::default();
    let closed = Rc::new(Cell::new(0));
    let on_ok: OnOk = Rc::new(|_, _| Err(crate::native::app::ApplyError::Busy));
    let on_closed: OnClosed = {
        let (slot, closed) = (Rc::clone(&slot), Rc::clone(&closed));
        Rc::new(move || {
            closed.set(closed.get() + 1);
            let window = slot.borrow_mut().take();
            drop(window);
        })
    };
    let settings = SettingsWindow::create(Some(hwnd), crate::config::Config::default(), on_ok, on_closed).unwrap();
    let dialog = settings.hwnd();
    *slot.borrow_mut() = Some(settings);

    during_dialog(hwnd, move || unsafe {
        SendMessageW(dialog, WM_COMMAND, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(0)));
        SendMessageW(dialog, WM_COMMAND, Some(WPARAM(IDOK.0 as usize)), Some(LPARAM(0)));
        SendMessageW(dialog, WM_COMMAND, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(0)));
        cancel_modal(hwnd);
    });
    send_command(hwnd, CMD_ABOUT);
    assert!(!finish_menu_test(), "バージョン情報が閉じなかった");
    // 閉じる要求は設定画面宛て（`pump` はビューア宛てだけを取り出すので、スレッドのメッセージを全部配送する）
    let until = std::time::Instant::now() + std::time::Duration::from_millis(100);
    while std::time::Instant::now() < until {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(closed.get(), 1, "設定画面を1回だけ閉じていない");
    assert!(slot.borrow().is_none() && !unsafe { IsWindow(Some(dialog)) }.as_bool());
}

// --- ツリーの右クリックメニュー ---

/// 「履歴」「ピン留め」（子にフォルダ f）のツリーを作り、`selected` を選んで、ウィンドウを（前面にせずに）
/// 表示する。戻り値のハンドルは 履歴・ピン留め・f の順。
fn window_with_tree(selected: Source, folder: Uuid) -> (ViewerWindow, Rc<Recorder>, HWND, [HTREEITEM; 3]) {
    use windows::Win32::UI::Controls::{TVGN_CHILD, TVGN_NEXT, TVGN_ROOT};
    let (window, recorder) = create_test_window();
    let hwnd = window.hwnd();
    let nodes = vec![
        TreeNode { label: HISTORY_LABEL.into(), source: Source::History, children: vec![] },
        TreeNode {
            label: "ピン留め".into(),
            source: Source::Pinned(None),
            children: vec![TreeNode { label: "f".into(), source: Source::Pinned(Some(folder)), children: vec![] }],
        },
    ];
    set_tree(hwnd, &nodes, selected);
    let tree = unsafe { GetDlgItem(Some(hwnd), ID_TREE).unwrap() };
    let next = |flag: u32, from: HTREEITEM| unsafe {
        HTREEITEM(SendMessageW(tree, TVM_GETNEXTITEM, Some(WPARAM(flag as usize)), Some(LPARAM(from.0))).0)
    };
    let history = next(TVGN_ROOT, HTREEITEM(0));
    let pinned = next(TVGN_NEXT, history);
    let folder_item = next(TVGN_CHILD, pinned);
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    pump(hwnd, 20);
    (window, recorder, tree, [history, pinned, folder_item])
}

fn tree_item_at(tree: HWND, flag: u32) -> HTREEITEM {
    HTREEITEM(unsafe { SendMessageW(tree, TVM_GETNEXTITEM, Some(WPARAM(flag as usize)), Some(LPARAM(0))).0 })
}

/// 項目の文字の部分の中央（`below` なら最後の項目よりずっと下）の画面座標。
fn tree_point(tree: HWND, item: HTREEITEM, below: bool) -> POINT {
    let rc = unsafe { tree_item_rect(tree, item) }.expect("項目の矩形が取れない");
    let height = rc.bottom - rc.top;
    let mut pt =
        POINT { x: (rc.left + rc.right) / 2, y: if below { rc.bottom + height * 3 } else { (rc.top + rc.bottom) / 2 } };
    unsafe {
        let _ = ClientToScreen(tree, &mut pt);
    }
    pt
}

fn tree_context_menu(hwnd: HWND, tree: HWND, x: i32, y: i32) {
    let lparam = ((y as u16 as u32) << 16 | (x as u16 as u32)) as isize;
    unsafe {
        SendMessageW(hwnd, WM_CONTEXTMENU, Some(WPARAM(tree.0 as usize)), Some(LPARAM(lparam)));
    }
}

/// マウスで右クリックした項目が対象になり、選択（表示元）は変わらない。メニューの間だけその項目を
/// 強調し、閉じたら外す。項目の無い所ではメニューを出さない。キーボードでは選んでいる項目が対象。
#[test]
fn tree_menu_targets_clicked_item_without_changing_selection() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let folder = Uuid::new_v4();
    let (window, recorder, tree, [history, _pinned, folder_item]) = window_with_tree(Source::History, folder);
    let hwnd = window.hwnd();
    *recorder.tree_menu.borrow_mut() =
        Some(TreeMenu::PinnedFolder { id: folder, title: "f".into(), items: 0, folders: 0 });

    let on_folder = tree_point(tree, folder_item, false);
    let hilited = Rc::new(Cell::new(0isize));
    let seen = Rc::clone(&hilited);
    during_menu(move || {
        assert!(unsafe { ctx_ref(hwnd) }.unwrap().menu_open.get(), "メニューの表示中になっていない");
        seen.set(tree_item_at(tree, TVGN_DROPHILITE).0);
        cancel_modal(hwnd);
    });
    tree_context_menu(hwnd, tree, on_folder.x, on_folder.y);
    assert!(!finish_menu_test(), "cancel_modal でメニューが閉じなかった");
    assert_eq!(recorder.tree_menu_requests.borrow().as_slice(), [Source::Pinned(Some(folder))]);
    assert_eq!(hilited.get(), folder_item.0, "メニューの間、右クリックした項目を強調していない");
    assert_eq!(tree_item_at(tree, TVGN_DROPHILITE).0, 0, "閉じた後も強調が残っている");
    assert_eq!(tree_item_at(tree, TVGN_CARET), history, "右クリックで選択が変わった");
    assert!(recorder.selected.borrow().is_empty(), "表示元の切り替えを伝えた");
    assert!(recorder.tree_commands.borrow().is_empty());

    let below = tree_point(tree, folder_item, true);
    assert_no_menu(hwnd, || tree_context_menu(hwnd, tree, below.x, below.y), "項目の無い所でメニューを出した");
    assert_eq!(recorder.tree_menu_requests.borrow().len(), 1, "項目の無い所でメニューを求めた");

    *recorder.tree_menu.borrow_mut() = Some(TreeMenu::History);
    during_menu(move || cancel_modal(hwnd));
    tree_context_menu(hwnd, tree, -1, -1);
    assert!(!finish_menu_test(), "キーボードから開いたメニューが閉じなかった");
    assert_eq!(recorder.tree_menu_requests.borrow().last(), Some(&Source::History));

    // ハンドラが None を返す項目（階層表示のフォルダ・ピン留めの根）ではメニューを出さない
    *recorder.tree_menu.borrow_mut() = None;
    assert_no_menu(hwnd, || tree_context_menu(hwnd, tree, on_folder.x, on_folder.y), "None なのにメニューを出した");
    assert_eq!(recorder.tree_menu_requests.borrow().len(), 3);
    assert!(!modal_is_open(hwnd));
}

/// `open` でメニューが出ないこと。出た場合に止まらないよう閉じる仕掛けは置き、自前描画の項目を
/// 測った回数が増えないこと（メニューを出せば必ず測る）と、仕掛けが使われていないことで確かめる。
fn assert_no_menu(hwnd: HWND, open: impl FnOnce(), message: &str) {
    let (measured, _) = crate::menu_draw::test_support::counts();
    during_menu(move || cancel_modal(hwnd));
    open();
    finish_menu_test();
    let unused = IN_MENU.with(|slot| slot.borrow_mut().take()).is_some();
    assert!(unused && crate::menu_draw::test_support::counts().0 == measured, "{message}");
}

/// メニューの間にツリーが作り直されても（履歴の追加で階層表示が変わったときなど）、右クリックした
/// 表示対象の新しい項目を強調し直す。閉じたら外す。
#[test]
fn tree_menu_hilite_is_restored_after_rebuild_during_menu() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let folder = Uuid::new_v4();
    let (window, recorder, tree, [_history, _pinned, folder_item]) = window_with_tree(Source::History, folder);
    let hwnd = window.hwnd();
    *recorder.tree_menu.borrow_mut() =
        Some(TreeMenu::PinnedFolder { id: folder, title: "f".into(), items: 0, folders: 0 });
    let on_folder = tree_point(tree, folder_item, false);
    let seen = Rc::new(Cell::new((0isize, 0isize)));
    let seen_in_menu = Rc::clone(&seen);
    during_menu(move || {
        // 同じ構成で作り直す（項目のハンドルは新しくなる）
        let nodes = vec![
            TreeNode { label: HISTORY_LABEL.into(), source: Source::History, children: vec![] },
            TreeNode {
                label: "ピン留め".into(),
                source: Source::Pinned(None),
                children: vec![TreeNode { label: "f".into(), source: Source::Pinned(Some(folder)), children: vec![] }],
            },
        ];
        set_tree(hwnd, &nodes, Source::History);
        let new_folder = {
            use windows::Win32::UI::Controls::{TVGN_CHILD, TVGN_NEXT, TVGN_ROOT};
            let next = |flag: u32, from: isize| unsafe {
                SendMessageW(tree, TVM_GETNEXTITEM, Some(WPARAM(flag as usize)), Some(LPARAM(from))).0
            };
            next(TVGN_CHILD, next(TVGN_NEXT, next(TVGN_ROOT, 0)))
        };
        seen_in_menu.set((new_folder, tree_item_at(tree, TVGN_DROPHILITE).0));
        cancel_modal(hwnd);
    });
    tree_context_menu(hwnd, tree, on_folder.x, on_folder.y);
    assert!(!finish_menu_test(), "cancel_modal でメニューが閉じなかった");
    let (new_folder, hilited) = seen.get();
    assert_ne!(new_folder, 0);
    assert_eq!(hilited, new_folder, "作り直した後の項目を強調していない");
    assert_eq!(tree_item_at(tree, TVGN_DROPHILITE).0, 0, "閉じた後も強調が残っている");
    assert_eq!(unsafe { ctx_ref(hwnd) }.unwrap().tree_hilite.get(), None);
}

/// ツリーの右ボタンはサブクラスが扱う: 押したらマウスを捕まえて項目を
/// 覚え、押したのと同じ項目の上で離したときだけメニュー（`show_tree_menu`）へ進む。押した項目は
/// 強調しない（既定の処理へ渡さない）。ほかの場所で離す・押下を覚えていない離す操作・離す前に
/// マウスを失った場合は何もしない。ツリーで押している間に一覧から来たマウスの右クリックメニューの
/// 要求は無視する（キーボードからの要求は扱う）。
#[test]
fn tree_right_button_shows_menu_only_when_released_on_pressed_item() {
    use windows::Win32::UI::WindowsAndMessaging::{WM_RBUTTONDOWN, WM_RBUTTONUP};
    let _gui = crate::tray::lock_gui_resource_tests();
    let folder = Uuid::new_v4();
    let (window, recorder, tree, [history, _pinned, folder_item]) = window_with_tree(Source::History, folder);
    let hwnd = window.hwnd();
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    let client = |item: HTREEITEM, below: bool| {
        let mut pt = tree_point(tree, item, below);
        unsafe {
            let _ = ScreenToClient(tree, &mut pt);
        }
        LPARAM(((pt.y as u16 as u32) << 16 | pt.x as u16 as u32) as isize)
    };
    let (on_folder, on_history, below) =
        (client(folder_item, false), client(history, false), client(folder_item, true));
    let down = |at: LPARAM| unsafe {
        SendMessageW(tree, WM_RBUTTONDOWN, Some(WPARAM(0x0002)), Some(at));
    };
    let up = |at: LPARAM| unsafe {
        SendMessageW(tree, WM_RBUTTONUP, Some(WPARAM(0)), Some(at));
    };
    *recorder.tree_menu.borrow_mut() =
        Some(TreeMenu::PinnedFolder { id: folder, title: "f".into(), items: 0, folders: 0 });

    // 同じ項目で押して離す: メニューが出る。押している間は強調せず、マウスを捕まえている
    let seen = Rc::new(Cell::new(0isize));
    let seen_in_menu = Rc::clone(&seen);
    during_menu(move || {
        seen_in_menu.set(tree_item_at(tree, TVGN_DROPHILITE).0);
        cancel_modal(hwnd);
    });
    down(on_folder);
    assert_eq!(tree_item_at(tree, TVGN_DROPHILITE).0, 0, "押した項目を強調した");
    assert_eq!(unsafe { GetCapture() }, tree, "ツリーの外で離しても届くようにマウスを捕まえていない");
    up(on_folder);
    assert!(!finish_menu_test(), "cancel_modal でメニューが閉じなかった");
    assert_eq!(seen.get(), folder_item.0, "メニューの間、右クリックした項目を強調していない");
    assert_eq!(recorder.tree_menu_requests.borrow().as_slice(), [Source::Pinned(Some(folder))]);
    assert_ne!(unsafe { GetCapture() }, tree, "離した後もマウスを捕まえている");
    assert_eq!(ctx.tree_rpress.get(), None);
    assert_eq!(tree_item_at(tree, TVGN_CARET), history, "選択が変わった");

    // 押している間にツリーが作り直されても（項目のハンドルは新しくなる）、同じ表示元の項目で離せば出る
    // （押した項目は表示元で覚える）
    let nodes = vec![
        TreeNode { label: HISTORY_LABEL.into(), source: Source::History, children: vec![] },
        TreeNode {
            label: "ピン留め".into(),
            source: Source::Pinned(None),
            children: vec![TreeNode { label: "f".into(), source: Source::Pinned(Some(folder)), children: vec![] }],
        },
    ];
    during_menu(move || cancel_modal(hwnd));
    down(on_folder);
    set_tree(hwnd, &nodes, Source::History);
    up(on_folder);
    assert!(!finish_menu_test(), "作り直しの後に同じ項目で離してメニューが閉じなかった（出なかった）");
    assert_eq!(recorder.tree_menu_requests.borrow().len(), 2, "作り直しの後に同じ項目で離してもメニューを求めなかった");

    // 別の項目・項目の無い所で離す、押下を覚えていない離す操作: 何もしない
    assert_no_menu(
        hwnd,
        || {
            down(on_folder);
            up(on_history);
        },
        "別の項目で離してメニューを出した",
    );
    assert_no_menu(
        hwnd,
        || {
            down(on_folder);
            up(below);
        },
        "項目の無い所で離してメニューを出した",
    );
    assert_no_menu(hwnd, || up(on_folder), "押下の無い離す操作でメニューを出した");
    assert_eq!(recorder.tree_menu_requests.borrow().len(), 2, "メニューを求めた");

    // 離す前にマウスを失ったら（Alt+Tab など）、押下は終わったものとする
    down(on_folder);
    unsafe {
        let _ = ReleaseCapture();
    }
    assert_eq!(ctx.tree_rpress.get(), None, "マウスを失っても押下が残った");
    assert_no_menu(hwnd, || up(on_folder), "マウスを失った後の離す操作でメニューを出した");

    // ツリーで押している間に一覧から来たマウスの要求は無視し、押下を終わらせる
    *recorder.menu.borrow_mut() = Some(RowMenu::default());
    down(on_folder);
    assert_no_menu(hwnd, || context_menu_at(&window, 10, 10), "ツリーで押している間に一覧のメニューを出した");
    assert_eq!(ctx.tree_rpress.get(), None);
    assert!(recorder.menu_requests.borrow().is_empty());
    unsafe {
        let _ = ReleaseCapture();
    }
}

/// メニューのモーダルループの中で `keys`（↓ で先頭、↑ で最後の項目へ）と Enter を送って項目を選ぶ。
/// `in_dialog` があれば、その後に出る確認ダイアログの中で行う仕掛けを置く（メニューの予備のタイマーは
/// 片付ける）。
fn choose_in_menu(hwnd: HWND, keys: &'static [u16], in_dialog: Option<Box<dyn FnOnce()>>) {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;
    use windows::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
    during_menu(move || {
        finish_menu_test();
        if let Some(f) = in_dialog {
            during_dialog(hwnd, f);
        }
        unsafe {
            for key in keys.iter().copied().chain([VK_RETURN.0]) {
                let _ = PostMessageW(Some(hwnd), WM_KEYDOWN, WPARAM(key as usize), LPARAM(0));
            }
        }
    });
}

const KEY_FIRST: &[u16] = &[windows::Win32::UI::Input::KeyboardAndMouse::VK_DOWN.0];
const KEY_SECOND: &[u16] =
    &[windows::Win32::UI::Input::KeyboardAndMouse::VK_DOWN.0, windows::Win32::UI::Input::KeyboardAndMouse::VK_DOWN.0];
const KEY_LAST: &[u16] = &[windows::Win32::UI::Input::KeyboardAndMouse::VK_UP.0];

/// 最後の項目（「削除...」「履歴のクリア...」）を選び、確認ダイアログの中で `in_dialog` を行う。
fn choose_last_then_in_dialog(hwnd: HWND, in_dialog: impl FnOnce() + 'static) {
    choose_in_menu(hwnd, KEY_LAST, Some(Box::new(in_dialog)));
}

/// 確認ダイアログのボタンを押す。確認の表示中（メニューの表示中ではない）でなければ失敗させる。
fn click_dialog_button(hwnd: HWND, button: i32) {
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    assert!(ctx.dialog.get() != 0 && !ctx.menu_open.get(), "確認の表示中になっていない");
    unsafe {
        SendMessageW(
            HWND(ctx.dialog.get() as *mut _),
            TDM_CLICK_BUTTON.0 as u32,
            Some(WPARAM(button as usize)),
            Some(LPARAM(0)),
        );
    }
}

/// ツリーのメニューの操作は、確認で「削除」を選んだときだけハンドラへ伝える。「履歴」の履歴のクリアは
/// メニューバーと同じ `on_tool_command`、ピン留めのフォルダの削除は `on_tree_command`。
#[test]
fn tree_menu_commands_are_reported_only_after_confirmation() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let folder = Uuid::new_v4();
    let (window, recorder, tree, _items) = window_with_tree(Source::Pinned(Some(folder)), folder);
    let hwnd = window.hwnd();
    *recorder.tree_menu.borrow_mut() =
        Some(TreeMenu::PinnedFolder { id: folder, title: "f".into(), items: 2, folders: 0 });

    let reached = Rc::new(Cell::new(false));
    let reached_in_dialog = Rc::clone(&reached);
    choose_last_then_in_dialog(hwnd, move || {
        reached_in_dialog.set(true);
        click_dialog_button(hwnd, IDCANCEL.0);
    });
    tree_context_menu(hwnd, tree, -1, -1);
    assert!(!finish_menu_test(), "メニューで選べなかったか、確認が閉じなかった");
    assert!(reached.get(), "確認ダイアログまで進んでいない");
    assert!(recorder.tree_commands.borrow().is_empty(), "キャンセルなのに伝えた");
    // メニューを出すときと、確認の直前（名前・件数の取り直し）の2回求める
    assert_eq!(recorder.tree_menu_requests.borrow().as_slice(), [Source::Pinned(Some(folder)); 2]);

    choose_last_then_in_dialog(hwnd, move || click_dialog_button(hwnd, CONFIRM_DELETE));
    tree_context_menu(hwnd, tree, -1, -1);
    assert!(!finish_menu_test(), "メニューで選べなかったか、確認が閉じなかった");
    assert_eq!(recorder.tree_commands.borrow().as_slice(), [TreeCommand::DeleteFolder(folder)]);
    assert!(recorder.tools.borrow().is_empty());

    *recorder.tree_menu.borrow_mut() = Some(TreeMenu::History);
    choose_last_then_in_dialog(hwnd, move || click_dialog_button(hwnd, CONFIRM_DELETE));
    tree_context_menu(hwnd, tree, -1, -1);
    assert!(!finish_menu_test(), "メニューで選べなかったか、確認が閉じなかった");
    assert_eq!(recorder.tools.borrow().as_slice(), [ToolCommand::ClearHistory]);
    assert_eq!(recorder.tree_commands.borrow().len(), 1);
    assert!(!modal_is_open(hwnd));
}

// --- ピン留めの一覧のフォルダの行と並べ替え ---

/// ピン留めの項目の行は「移動」の後に「上へ」「下へ」（先頭・末尾の方は灰色で、選んでも操作にならない）。
/// フォルダの行は「開く」「上へ」「下へ」「名前の変更...」「削除...」だけ。並べ替えの無い行には出さない。
#[test]
fn row_menu_offers_reorder_and_folder_items() {
    use crate::native::model::Reorder;
    use windows::Win32::UI::WindowsAndMessaging::{GetMenuItemCount, GetMenuItemID, GetMenuState, MF_BYPOSITION};
    let _gui = crate::tray::lock_gui_resource_tests();
    let ids_of = |menu: &PopupMenu| unsafe {
        (0..GetMenuItemCount(Some(menu.handle()))).map(|i| GetMenuItemID(menu.handle(), i) as usize).collect::<Vec<_>>()
    };
    let grayed =
        |menu: &PopupMenu, pos: u32| unsafe { GetMenuState(menu.handle(), pos, MF_BYPOSITION) & MF_GRAYED.0 != 0 };

    let item = RowMenu { current: Some(None), reorder: Some(Reorder { up: false, down: true }), ..RowMenu::default() };
    let menu = build_row_menu(&item, 96).unwrap();
    assert_eq!(ids_of(&menu), [MENU_SEND, MENU_MOVE_UP, MENU_MOVE_DOWN, MENU_RENAME, MENU_DELETE]);
    assert!(grayed(&menu, 1) && !grayed(&menu, 2), "先頭の「上へ」が灰色でない");
    assert_eq!(row_command(MENU_MOVE_UP, &item), None, "灰色の「上へ」を操作にした");
    assert_eq!(row_command(MENU_MOVE_DOWN, &item), Some(RowCommand::Reorder(Direction::Down)));

    let folder = RowMenu { folder: true, reorder: Some(Reorder { up: true, down: true }), ..RowMenu::default() };
    let menu = build_row_menu(&folder, 96).unwrap();
    assert_eq!(ids_of(&menu), [MENU_SEND, MENU_MOVE_UP, MENU_MOVE_DOWN, MENU_RENAME, MENU_DELETE]);
    assert!(!grayed(&menu, 1) && !grayed(&menu, 2));
    assert_eq!(row_command(MENU_MOVE_UP, &folder), Some(RowCommand::Reorder(Direction::Up)));
    assert_eq!(row_command(MENU_RENAME, &folder), Some(RowCommand::Rename));
    let folder_while_searching = RowMenu { folder: true, ..RowMenu::default() };
    assert_eq!(ids_of(&build_row_menu(&folder_while_searching, 96).unwrap()), [MENU_SEND, MENU_RENAME, MENU_DELETE]);
    assert_eq!(row_command(MENU_MOVE_DOWN, &RowMenu::default()), None);
}

/// ツリー（「ピン留め」の下にフォルダ）と、一覧にフォルダの行・ピン留めの項目の行・履歴の行を入れ、
/// 先頭（フォルダの行）を選んで一覧にフォーカスを置く。戻り値の ID は フォルダ・項目・履歴の順。
fn window_with_folder_row() -> (ViewerWindow, Rc<Recorder>, [Uuid; 3]) {
    use crate::native::model::FolderCounts;
    let folder = Uuid::new_v4();
    let (window, recorder, _tree, _items) = window_with_tree(Source::Pinned(None), folder);
    let folder_row = Row { id: folder, pinned: true, folder: Some(FolderCounts { items: 0, folders: 0 }), ..row("f") };
    let item_row = Row { pinned: true, ..row("p") };
    let history_row = row("h");
    let ids = [folder, item_row.id, history_row.id];
    set_rows(window.hwnd(), vec![folder_row, item_row, history_row], false);
    unsafe {
        set_item_state(list(&window), 0, LVIS_SELECTED.0 | LVIS_FOCUSED.0);
        let _ = SetFocus(Some(list(&window)));
    }
    pump(window.hwnd(), 20);
    *recorder.tree_menu.borrow_mut() =
        Some(TreeMenu::PinnedFolder { id: folder, title: "f".into(), items: 0, folders: 0 });
    (window, recorder, ids)
}

fn select_row(window: &ViewerWindow, index: i32) {
    unsafe {
        set_item_state(list(window), -1, 0);
        set_item_state(list(window), index, LVIS_SELECTED.0 | LVIS_FOCUSED.0);
    }
}

/// フォルダの行の Enter・ダブルクリックは送らず、通知の処理から戻った後にツリーでそのフォルダを選ぶ
/// （表示元の切り替えとして伝わる）。項目の行はいつもどおり送る。
#[test]
fn activating_folder_row_selects_folder_in_tree() {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, [folder, item, _]) = window_with_folder_row();
    let hwnd = window.hwnd();
    press_through_dialog_manager(&window, list(&window), VK_RETURN.0);
    assert!(recorder.selected.borrow().is_empty(), "一覧の通知の処理の中でフォルダを開いた");
    pump(hwnd, 30);
    assert_eq!(recorder.selected.borrow().as_slice(), [Source::Pinned(Some(folder))]);
    let tree = unsafe { GetDlgItem(Some(hwnd), ID_TREE).unwrap() };
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    assert_eq!(unsafe { selected_tree_source(ctx, tree) }, Some(Source::Pinned(Some(folder))));
    assert!(recorder.activated.borrow().is_empty(), "フォルダの行を送った");

    // ダブルクリックも同じ（ツリーの選択は済んでいるので、選び直しでは伝わらない。一度「ピン留め」へ戻す）
    unsafe {
        if let Some(item) = find_tree_item(ctx, tree, Source::Pinned(None)) {
            select_tree_item(tree, TVGN_CARET, item);
        }
    }
    recorder.selected.borrow_mut().clear();
    let mut nm = NMITEMACTIVATE {
        hdr: NMHDR { hwndFrom: list(&window), idFrom: ID_LIST as usize, code: NM_DBLCLK },
        iItem: 0,
        ..Default::default()
    };
    unsafe {
        SendMessageW(hwnd, WM_NOTIFY, Some(WPARAM(ID_LIST as usize)), Some(LPARAM(&mut nm as *mut _ as isize)));
    }
    pump(hwnd, 30);
    assert_eq!(recorder.selected.borrow().as_slice(), [Source::Pinned(Some(folder))]);

    select_row(&window, 1);
    press_through_dialog_manager(&window, list(&window), VK_RETURN.0);
    assert_eq!(recorder.activated.borrow().as_slice(), [item]);
}

/// フォルダの行の Delete は確認を出し、「削除」のときだけフォルダの削除（`on_tree_command`）を伝える。
/// `on_delete` には来ない。
#[test]
fn deleting_folder_row_asks_for_confirmation() {
    use windows::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, [folder, ..]) = window_with_folder_row();
    let hwnd = window.hwnd();
    let press_delete = || unsafe {
        SendMessageW(list(&window), WM_KEYDOWN, Some(WPARAM(VK_DELETE.0 as usize)), Some(LPARAM(0)));
    };
    during_dialog(hwnd, move || click_dialog_button(hwnd, IDCANCEL.0));
    press_delete();
    assert!(!finish_menu_test(), "確認がキャンセルで閉じなかった");
    assert!(recorder.tree_commands.borrow().is_empty(), "キャンセルなのに伝えた");
    during_dialog(hwnd, move || click_dialog_button(hwnd, CONFIRM_DELETE));
    press_delete();
    assert!(!finish_menu_test(), "確認が「削除」で閉じなかった");
    assert_eq!(recorder.tree_commands.borrow().as_slice(), [TreeCommand::DeleteFolder(folder)]);
    assert!(recorder.deleted.borrow().is_empty(), "フォルダの行を確認なしの削除で伝えた");
}

/// フォルダの行の F2 はフォルダの名前を聞き、前後の空白を除いて空でなければ名前の変更（`on_tree_command`）を
/// 伝える。空なら伝えない。アイテムの名前の変更（`on_rename_pinned`）には来ない。
#[test]
fn renaming_folder_row_reports_trimmed_name() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, [folder, ..]) = window_with_folder_row();
    let hwnd = window.hwnd();
    let answer = move |text: &'static str| {
        move || {
            let edit = name_edit(hwnd);
            let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
            let wide = wide(text);
            unsafe {
                let _ = SetWindowTextW(edit, PCWSTR(wide.as_ptr()));
                SendMessageW(
                    HWND(ctx.dialog.get() as *mut _),
                    WM_COMMAND,
                    Some(WPARAM(IDOK.0 as usize)),
                    Some(LPARAM(0)),
                );
            }
        }
    };
    let seen = Rc::new(RefCell::new(String::new()));
    let seen_in = Rc::clone(&seen);
    during_dialog(hwnd, move || {
        *seen_in.borrow_mut() = window_text(name_edit(hwnd));
        answer(" 新しい ")();
    });
    press_f2(&window);
    assert!(!finish_menu_test(), "「OK」で閉じなかった");
    assert_eq!(seen.borrow().as_str(), "f", "今の名前を入れていない");
    during_dialog(hwnd, answer("  "));
    press_f2(&window);
    assert!(!finish_menu_test());
    assert_eq!(
        recorder.tree_commands.borrow().as_slice(),
        [TreeCommand::RenameFolder { id: folder, title: "新しい".into() }]
    );
    assert!(recorder.renamed.borrow().is_empty());
}

/// Alt+↑・Alt+↓ はアクセラレータで並べ替えのコマンドになり、一覧にフォーカスがあるときだけ、選んでいる
/// ピン留めの行（フォルダの行を含む）の並べ替えを伝える。履歴の行・一覧の外では伝えない。Alt を押して
/// いなければ変換しない。Alt の状態は、このスレッドのキーの状態を書き換えて作る。
#[test]
fn alt_arrows_reorder_selected_pinned_row_only_in_list() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState, VK_MENU};
    use windows::Win32::UI::WindowsAndMessaging::WM_SYSKEYDOWN;
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, [folder, item, _]) = window_with_folder_row();
    let hwnd = window.hwnd();
    // lParam の 29 ビット目は Alt を押していることを示すフラグ（WM_SYSKEYDOWN の説明）
    let key = |vk: u16| MSG {
        hwnd: list(&window),
        message: WM_SYSKEYDOWN,
        wParam: WPARAM(vk as usize),
        lParam: LPARAM(0x2148_0001),
        ..Default::default()
    };
    let mut saved = [0u8; 256];
    unsafe {
        GetKeyboardState(&mut saved).unwrap();
    }
    let with_alt = |down: bool| {
        let mut state = saved;
        state[VK_MENU.0 as usize] = if down { 0x80 } else { 0 };
        unsafe { SetKeyboardState(&state).unwrap() };
    };
    with_alt(false);
    let plain = translate_accelerator(hwnd, &key(VK_DOWN.0));
    with_alt(true);
    let down = translate_accelerator(hwnd, &key(VK_DOWN.0));
    select_row(&window, 1);
    let up = translate_accelerator(hwnd, &key(VK_UP.0));
    select_row(&window, 2);
    translate_accelerator(hwnd, &key(VK_UP.0));
    select_row(&window, 1);
    unsafe {
        let _ = SetFocus(Some(search(&window)));
    }
    translate_accelerator(hwnd, &key(VK_UP.0));
    unsafe {
        SetKeyboardState(&saved).unwrap();
    }
    assert!(!plain, "Alt なしの ↓ を変換した");
    assert!(down && up, "Alt+↑・Alt+↓ を変換しなかった");
    assert_eq!(
        recorder.commands.borrow().as_slice(),
        [(folder, RowCommand::Reorder(Direction::Down)), (item, RowCommand::Reorder(Direction::Up))]
    );
}

// --- ピン留めの行のドラッグ ---

/// 一覧の上の落とす先: フォルダの行は上下の 1/4 が行の間で中央が中、項目の行は上半分・下半分で前後の間、
/// 最後の行より下は末尾。ドラッグしている行のすぐ上・すぐ下の間（動かない所）と、自分の中は落とせない。
#[test]
fn list_drop_mark_splits_rows_into_gaps_and_folder_middle() {
    use crate::native::model::FolderCounts;
    let folder = Row { pinned: true, folder: Some(FolderCounts { items: 0, folders: 0 }), ..row("f") };
    let (a, b) = (Row { pinned: true, ..row("a") }, Row { pinned: true, ..row("b") });
    let rows = vec![a.clone(), folder.clone(), b.clone()];
    let at = |dragged: &Row, i: usize, y: i32| list_drop_mark(&rows, dragged.id, Some((i, y, 40)));
    // a をドラッグ: a の上下と、フォルダの行の上の 1/4（a のすぐ下の間）は動かない所
    assert_eq!(at(&a, 0, 5), None);
    assert_eq!(at(&a, 0, 30), None);
    assert_eq!(at(&a, 1, 5), None);
    assert_eq!(at(&a, 1, 20), Some(DropMark::Into(folder.id)));
    assert_eq!(at(&a, 1, 35), Some(DropMark::Before(Some(b.id))));
    assert_eq!(at(&a, 2, 30), Some(DropMark::Before(None)));
    assert_eq!(list_drop_mark(&rows, a.id, None), Some(DropMark::Before(None)));
    assert_eq!(at(&a, 9, 0), None, "無い行を落とす先にした");
    // フォルダ自身: 自分の行は中にせず、前後の間（動かない）。上の行の間へは動く
    assert_eq!(at(&folder, 1, 20), None);
    assert_eq!(at(&folder, 0, 5), Some(DropMark::Before(Some(a.id))));
    // 最後の行: 最後の行より下は動かない
    assert_eq!(list_drop_mark(&rows, b.id, None), None);
    assert_eq!(at(&b, 0, 30), Some(DropMark::Before(Some(folder.id))));

    // ピン留めの行は移動、履歴の行はツリーのピン留めへのピン留めだけ
    let drag =
        RowDrag { target: a.target(), parent: Some(Uuid::nil()), list_folder: Some(Some(Uuid::nil())), mark: None };
    assert_eq!(drag.command(DropMark::Before(None)), Some(RowCommand::Place { to: Some(Uuid::nil()), before: None }));
    assert_eq!(drag.command(DropMark::Into(folder.id)), Some(RowCommand::Place { to: Some(folder.id), before: None }));
    assert_eq!(drag.command(DropMark::Tree(None)), Some(RowCommand::Place { to: None, before: None }));
    // 一覧に落とせないドラッグ（検索中のツリーのフォルダなど）は、一覧の上の落とす先を操作にしない
    let tree_only = RowDrag { list_folder: None, ..drag };
    assert_eq!(tree_only.command(DropMark::Before(None)), None);
    assert_eq!(tree_only.command(DropMark::Into(folder.id)), None);
    assert_eq!(tree_only.command(DropMark::Tree(None)), Some(RowCommand::Place { to: None, before: None }));
    let history = RowDrag { target: row("h").target(), parent: None, list_folder: None, mark: None };
    assert_eq!(history.command(DropMark::Tree(Some(folder.id))), Some(RowCommand::Pin(Some(folder.id))));
    assert_eq!(history.command(DropMark::Tree(None)), Some(RowCommand::Pin(None)));
    assert_eq!(history.command(DropMark::Before(None)), None);
    assert_eq!(history.command(DropMark::Into(folder.id)), None);
}

/// `LVN_BEGINDRAG` をウィンドウへ送る（一覧の `index` の行のドラッグの始まり）。
fn begin_drag(window: &ViewerWindow, index: i32) {
    let mut nm = NMLISTVIEW {
        hdr: NMHDR { hwndFrom: list(window), idFrom: ID_LIST as usize, code: LVN_BEGINDRAG },
        iItem: index,
        ..Default::default()
    };
    unsafe {
        SendMessageW(
            window.hwnd(),
            WM_NOTIFY,
            Some(WPARAM(ID_LIST as usize)),
            Some(LPARAM(&mut nm as *mut _ as isize)),
        );
    }
}

/// ウィンドウのクライアント座標で、一覧の `index` の行の、上端から `fraction`（0〜1）の高さの点。
fn list_row_point(window: &ViewerWindow, index: usize, fraction: f32) -> POINT {
    let list = list(window);
    let mut rc = RECT { left: LVIR_BOUNDS as i32, ..Default::default() };
    unsafe {
        SendMessageW(list, LVM_GETITEMRECT, Some(WPARAM(index)), Some(LPARAM(&mut rc as *mut _ as isize)));
    }
    let mut points =
        [POINT { x: (rc.left + rc.right) / 2, y: rc.top + ((rc.bottom - rc.top) as f32 * fraction) as i32 }];
    unsafe {
        MapWindowPoints(Some(list), Some(window.hwnd()), &mut points);
    }
    points[0]
}

/// ウィンドウのクライアント座標で、ツリーの項目の文字の中央。
fn tree_item_point(window: &ViewerWindow, tree: HWND, item: HTREEITEM) -> POINT {
    let rc = unsafe { tree_item_rect(tree, item) }.expect("項目の矩形が取れない");
    let mut points = [POINT { x: (rc.left + rc.right) / 2, y: (rc.top + rc.bottom) / 2 }];
    unsafe {
        MapWindowPoints(Some(tree), Some(window.hwnd()), &mut points);
    }
    points[0]
}

/// ウィンドウへマウスのメッセージ（`WM_MOUSEMOVE`・`WM_LBUTTONUP`）を送る。
fn mouse(hwnd: HWND, msg: u32, point: POINT) {
    let lparam = ((point.y as u16 as u32) << 16 | (point.x as u16 as u32)) as isize;
    unsafe {
        SendMessageW(hwnd, msg, Some(WPARAM(0)), Some(LPARAM(lparam)));
    }
}

fn drop_mark(hwnd: HWND) -> Option<DropMark> {
    unsafe { ctx_ref(hwnd) }.unwrap().row_drag.get().and_then(|drag| drag.mark)
}

/// ドラッグ中の行の絵の小さいウィンドウ（出ていて見えていること）。
fn shown_drag_image(hwnd: HWND) -> HWND {
    let image = unsafe { ctx_ref(hwnd) }.unwrap().drag_image.get();
    assert_ne!(image, 0, "行の絵を出していない");
    let image = HWND(image as *mut _);
    assert!(unsafe { IsWindowVisible(image) }.as_bool(), "行の絵が見えていない");
    image
}

/// 行の絵が、カーソル（ウィンドウのクライアント座標 `to`）の右下にある。
fn assert_drag_image_at(hwnd: HWND, image: HWND, to: POINT) {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut screen = to;
    let mut rc = RECT::default();
    unsafe {
        let _ = ClientToScreen(hwnd, &mut screen);
        GetWindowRect(image, &mut rc).unwrap();
    }
    let expected = drag_image_origin(hwnd, unsafe { ctx_ref(hwnd) }.unwrap(), screen);
    assert_eq!((rc.left, rc.top), expected, "行の絵がカーソルに付いて動かない");
}

/// 行の絵が消えている（小さいウィンドウを破棄した）。
fn assert_drag_image_gone(hwnd: HWND, image: HWND) {
    assert!(!unsafe { IsWindow(Some(image)) }.as_bool(), "行の絵が残っている");
    assert_eq!(unsafe { ctx_ref(hwnd) }.unwrap().drag_image.get(), 0);
}

/// ピン留めの行のドラッグ: ウィンドウがマウスを捕まえ、動かすと落とす先のマークが変わり、離すとマウスを放して、その位置への
/// 移動を伝える（フォルダの行の中央 → そのフォルダの末尾、フォルダの行の上端 → 一覧のフォルダのその前、
/// ツリーのフォルダ → その末尾）。ツリーの強調は離すと消える。フォルダを自分のツリーの項目へは落とせない。
#[test]
fn dragging_pinned_row_reports_drop_position() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, [folder, item, _]) = window_with_folder_row();
    let hwnd = window.hwnd();
    let tree = unsafe { GetDlgItem(Some(hwnd), ID_TREE).unwrap() };
    let folder_item = unsafe { find_tree_item(ctx_ref(hwnd).unwrap(), tree, Source::Pinned(Some(folder))) }.unwrap();
    let drag_to = |index: i32, to: POINT| {
        begin_drag(&window, index);
        assert_eq!(unsafe { GetCapture() }, hwnd, "マウスを捕まえていない");
        let image = shown_drag_image(hwnd);
        mouse(hwnd, WM_MOUSEMOVE, to);
        assert_drag_image_at(hwnd, image, to);
        let mark = drop_mark(hwnd);
        let hilite = tree_item_at(tree, TVGN_DROPHILITE);
        mouse(hwnd, WM_LBUTTONUP, to);
        assert_drag_image_gone(hwnd, image);
        assert_ne!(unsafe { GetCapture() }, hwnd, "離した後もマウスを捕まえている");
        assert!(unsafe { ctx_ref(hwnd) }.unwrap().row_drag.get().is_none());
        assert_eq!(tree_item_at(tree, TVGN_DROPHILITE).0, 0, "離した後も強調が残っている");
        (mark, hilite)
    };

    assert_eq!(drag_to(1, list_row_point(&window, 0, 0.5)).0, Some(DropMark::Into(folder)));
    assert_eq!(drag_to(1, list_row_point(&window, 0, 0.1)).0, Some(DropMark::Before(Some(folder))));
    assert_eq!(
        drag_to(1, tree_item_point(&window, tree, folder_item)),
        (Some(DropMark::Tree(Some(folder))), folder_item)
    );
    assert_eq!(
        drag_to(0, tree_item_point(&window, tree, folder_item)),
        (None, HTREEITEM(0)),
        "フォルダを自分の中へ落とせる"
    );
    assert_eq!(
        recorder.commands.borrow().as_slice(),
        [
            (item, RowCommand::Place { to: Some(folder), before: None }),
            (item, RowCommand::Place { to: None, before: Some(folder) }),
            (item, RowCommand::Place { to: Some(folder), before: None }),
        ]
    );
}

/// ドラッグの取り消し: Esc（検索欄は消さない）・マウスを失う・隠す・終了の要求（`cancel_modal`）で、マークを消して
/// マウスを放し、移動を伝えない。ハンドラがドラッグできないとした行（検索中のピン留めの行）、名前の編集中は
/// ドラッグを始めない。
#[test]
fn row_drag_is_cancelled_and_not_started_when_not_allowed() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, [folder, ..]) = window_with_folder_row();
    let hwnd = window.hwnd();
    let tree = unsafe { GetDlgItem(Some(hwnd), ID_TREE).unwrap() };
    let folder_item = unsafe { find_tree_item(ctx_ref(hwnd).unwrap(), tree, Source::Pinned(Some(folder))) }.unwrap();
    let over_tree = tree_item_point(&window, tree, folder_item);
    unsafe {
        let _ = SetWindowTextW(search(&window), w!("x"));
    }
    let cancels: [&dyn Fn(); 3] = [
        &|| unsafe {
            SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(0)));
        },
        &|| unsafe {
            let _ = ReleaseCapture();
        },
        &|| cancel_modal(hwnd),
    ];
    for cancel in cancels {
        begin_drag(&window, 1);
        let image = shown_drag_image(hwnd);
        mouse(hwnd, WM_MOUSEMOVE, over_tree);
        assert_eq!(drop_mark(hwnd), Some(DropMark::Tree(Some(folder))));
        cancel();
        assert_drag_image_gone(hwnd, image);
        assert!(unsafe { ctx_ref(hwnd) }.unwrap().row_drag.get().is_none(), "取り消されていない");
        assert_ne!(unsafe { GetCapture() }, hwnd);
        assert_eq!(tree_item_at(tree, TVGN_DROPHILITE).0, 0, "取り消した後も強調が残っている");
        // 取り消した後に離しても落とさない
        mouse(hwnd, WM_LBUTTONUP, over_tree);
    }
    assert_eq!(window_text(search(&window)), "x", "Esc でドラッグと一緒に検索欄を消した");

    let not_started = |index: i32| {
        begin_drag(&window, index);
        let started = unsafe { ctx_ref(hwnd) }.unwrap().row_drag.get().is_some() || unsafe { GetCapture() } == hwnd;
        mouse(hwnd, WM_LBUTTONUP, over_tree);
        !started
    };
    recorder.no_drag.set(true);
    assert!(not_started(1), "動かせない行のドラッグを始めた");
    recorder.no_drag.set(false);
    unsafe { ctx_ref(hwnd) }.unwrap().edit.state.set(EditState::Editing(EditTarget::Rename { id: folder }));
    assert!(not_started(1), "名前の編集中にドラッグを始めた");
    unsafe { ctx_ref(hwnd) }.unwrap().edit.state.set(EditState::None);
    assert!(recorder.commands.borrow().is_empty(), "取り消した・始めていないドラッグで移動を伝えた");
}

/// 履歴の行のドラッグ: ツリーのピン留めのルート・フォルダの上だけが落とす先で（ルートも、ツリーで選んでいる
/// 所に関係なく落とせる）、離すとそこへのピン留め（`RowCommand::Pin`）を伝える。一覧の上と、ツリーの「履歴」の
/// 上には落とせない。
#[test]
fn dragging_history_row_pins_into_tree_folder() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let folder = Uuid::new_v4();
    let (window, recorder, tree, [history_item, pinned_item, folder_item]) = window_with_tree(Source::History, folder);
    let hwnd = window.hwnd();
    let rows = vec![row("h1"), row("h2")];
    let id = rows[0].id;
    set_rows(hwnd, rows, false);
    pump(hwnd, 20);
    let drag_to = |to: POINT| {
        begin_drag(&window, 0);
        assert_eq!(unsafe { GetCapture() }, hwnd, "履歴の行のドラッグを始めない");
        mouse(hwnd, WM_MOUSEMOVE, to);
        let mark = drop_mark(hwnd);
        mouse(hwnd, WM_LBUTTONUP, to);
        assert_ne!(unsafe { GetCapture() }, hwnd);
        assert_eq!(tree_item_at(tree, TVGN_DROPHILITE).0, 0, "離した後も強調が残っている");
        mark
    };
    assert_eq!(drag_to(tree_item_point(&window, tree, folder_item)), Some(DropMark::Tree(Some(folder))));
    assert_eq!(drag_to(tree_item_point(&window, tree, pinned_item)), Some(DropMark::Tree(None)));
    assert_eq!(drag_to(tree_item_point(&window, tree, history_item)), None, "履歴へ落とせる");
    assert_eq!(drag_to(list_row_point(&window, 1, 0.5)), None, "履歴の一覧の中へ落とせる");
    assert_eq!(drag_to(list_row_point(&window, 0, 0.1)), None);
    assert_eq!(
        recorder.commands.borrow().as_slice(),
        [(id, RowCommand::Pin(Some(folder))), (id, RowCommand::Pin(None))]
    );
}

/// ツリー（「履歴」、「ピン留め」の下に f（その下に g）と h）と、ルートの中身の一覧（f の行・項目 p の行・h の行）を
/// 作り、「ピン留め」を選んで表示する。戻り値の ID は f・g・h・p、ツリーの項目は 履歴・ピン留め・f・g・h の順。
fn window_with_folder_tree() -> (ViewerWindow, Rc<Recorder>, HWND, [Uuid; 4], [HTREEITEM; 5]) {
    use crate::native::model::FolderCounts;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;
    let (f, g, h) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let (window, recorder) = create_test_window();
    let hwnd = window.hwnd();
    let folder_node = |id: Uuid, label: &str, children: Vec<TreeNode>| TreeNode {
        label: label.into(),
        source: Source::Pinned(Some(id)),
        children,
    };
    let nodes = vec![
        TreeNode { label: HISTORY_LABEL.into(), source: Source::History, children: vec![] },
        TreeNode {
            label: "ピン留め".into(),
            source: Source::Pinned(None),
            children: vec![folder_node(f, "f", vec![folder_node(g, "g", vec![])]), folder_node(h, "h", vec![])],
        },
    ];
    set_tree(hwnd, &nodes, Source::Pinned(None));
    let tree = unsafe { GetDlgItem(Some(hwnd), ID_TREE).unwrap() };
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    let item = |source| unsafe { find_tree_item(ctx, tree, source) }.unwrap();
    let items = [
        item(Source::History),
        item(Source::Pinned(None)),
        item(Source::Pinned(Some(f))),
        item(Source::Pinned(Some(g))),
        item(Source::Pinned(Some(h))),
    ];
    unsafe {
        SendMessageW(tree, TVM_EXPAND, Some(WPARAM(TVE_EXPAND.0 as usize)), Some(LPARAM(items[2].0)));
    }
    let folder_row = |id: Uuid, label: &str| Row {
        id,
        pinned: true,
        folder: Some(FolderCounts { items: 0, folders: 0 }),
        ..row(label)
    };
    let p = Row { pinned: true, ..row("p") };
    let ids = [f, g, h, p.id];
    set_rows(hwnd, vec![folder_row(f, "f"), p, folder_row(h, "h")], false);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    pump(hwnd, 20);
    (window, recorder, tree, ids, items)
}

/// `TVN_BEGINDRAG` をウィンドウへ送る（ツリーの `item` のドラッグの始まり）。
fn begin_tree_drag_message(hwnd: HWND, tree: HWND, item: HTREEITEM) {
    let mut nm = NMTREEVIEWW {
        hdr: NMHDR { hwndFrom: tree, idFrom: ID_TREE as usize, code: TVN_BEGINDRAGW },
        itemNew: TVITEMW { hItem: item, ..Default::default() },
        ..Default::default()
    };
    unsafe {
        SendMessageW(hwnd, WM_NOTIFY, Some(WPARAM(ID_TREE as usize)), Some(LPARAM(&mut nm as *mut _ as isize)));
    }
}

/// ツリーの `from` をドラッグし、`to`（ウィンドウのクライアント座標）へ動かして離す。動かした後の落とす先を返す。離した
/// 後はマウスを放し、ツリーの強調が消えている。
fn drag_tree_item(window: &ViewerWindow, tree: HWND, from: HTREEITEM, to: POINT) -> Option<DropMark> {
    let hwnd = window.hwnd();
    begin_tree_drag_message(hwnd, tree, from);
    assert_eq!(unsafe { GetCapture() }, hwnd, "ツリーのフォルダのドラッグを始めない");
    let image = shown_drag_image(hwnd);
    mouse(hwnd, WM_MOUSEMOVE, to);
    assert_drag_image_at(hwnd, image, to);
    let mark = drop_mark(hwnd);
    mouse(hwnd, WM_LBUTTONUP, to);
    assert_drag_image_gone(hwnd, image);
    assert_ne!(unsafe { GetCapture() }, hwnd, "離した後もマウスを捕まえている");
    assert_eq!(tree_item_at(tree, TVGN_DROPHILITE).0, 0, "離した後も強調が残っている");
    mark
}

/// ツリーのピン留めのフォルダのドラッグ: ツリーのほかのフォルダ・ルートの上で離すとその末尾へ、一覧の行の間・
/// フォルダの行の上で離すと一覧に出しているフォルダのその位置・そのフォルダの中へ移す。自分・自分の中・今いる
/// フォルダ・「履歴」の上には落とせない。
#[test]
fn dragging_tree_folder_moves_it_into_tree_or_list() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, tree, [f, g, h, p], [history, root, f_item, g_item, h_item]) = window_with_folder_tree();
    let at = |item| tree_item_point(&window, tree, item);
    let drag = |from, to| drag_tree_item(&window, tree, from, to);

    assert_eq!(drag(f_item, at(h_item)), Some(DropMark::Tree(Some(h))));
    assert_eq!(drag(f_item, at(f_item)), None, "自分へ落とせる");
    assert_eq!(drag(f_item, at(g_item)), None, "自分の中へ落とせる");
    assert_eq!(drag(f_item, at(root)), None, "今いるフォルダへ落とせる");
    assert_eq!(drag(f_item, at(history)), None);
    // 一覧（ルート）: h の行の下端は末尾、真ん中は h の中
    assert_eq!(drag(f_item, list_row_point(&window, 2, 0.9)), Some(DropMark::Before(None)));
    assert_eq!(drag(f_item, list_row_point(&window, 2, 0.5)), Some(DropMark::Into(h)));
    // f の中の g: 今いる f へは落とせず、ルートへは落とせる。一覧（ルート）の p の前へも落とせる
    assert_eq!(drag(g_item, at(f_item)), None);
    assert_eq!(drag(g_item, at(root)), Some(DropMark::Tree(None)));
    assert_eq!(drag(g_item, list_row_point(&window, 1, 0.1)), Some(DropMark::Before(Some(p))));
    assert_eq!(
        recorder.commands.borrow().as_slice(),
        [
            (f, RowCommand::Place { to: Some(h), before: None }),
            (f, RowCommand::Place { to: None, before: None }),
            (f, RowCommand::Place { to: Some(h), before: None }),
            (g, RowCommand::Place { to: None, before: None }),
            (g, RowCommand::Place { to: None, before: Some(p) }),
        ]
    );
    assert!(recorder.selected.borrow().is_empty(), "ドラッグでツリーの選択が変わった");
}

/// ツリーのフォルダのドラッグで一覧の上に落とせないのは、一覧にそのフォルダ自身かその中を出しているとき、行を
/// 動かせないとき（検索中）、ピン留めでないものを出しているとき。そのときもツリーの上へは落とせる。ルートの
/// 「ピン留め」と「履歴」はドラッグを始めない。
#[test]
fn tree_folder_drag_drops_on_list_only_when_list_is_outside_it() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, tree, [f, _g, h, _p], [history, root, f_item, g_item, h_item]) = window_with_folder_tree();
    let hwnd = window.hwnd();
    let select = |item: HTREEITEM| unsafe {
        select_tree_item(tree, TVGN_CARET, item);
    };
    let on_list = list_row_point(&window, 2, 0.9);
    let to_h = tree_item_point(&window, tree, h_item);
    let drag = |from, to| drag_tree_item(&window, tree, from, to);

    select(f_item);
    assert_eq!(drag(f_item, on_list), None, "自分を出している一覧へ落とせる");
    select(g_item);
    assert_eq!(drag(f_item, on_list), None, "自分の中を出している一覧へ落とせる");
    assert_eq!(drag(f_item, to_h), Some(DropMark::Tree(Some(h))));
    select(h_item);
    assert_eq!(drag(f_item, on_list), Some(DropMark::Before(None)), "ほかのフォルダを出している一覧へ落とせない");
    select(root);
    recorder.no_drag.set(true);
    assert_eq!(drag(f_item, on_list), None, "検索中の一覧へ落とせる");
    recorder.no_drag.set(false);
    select(history);
    assert_eq!(drag(f_item, on_list), None, "履歴の一覧へ落とせる");

    for item in [root, history] {
        begin_tree_drag_message(hwnd, tree, item);
        assert!(unsafe { ctx_ref(hwnd) }.unwrap().row_drag.get().is_none(), "ルート・履歴のドラッグを始めた");
        assert_ne!(unsafe { GetCapture() }, hwnd);
    }
    assert_eq!(
        recorder.commands.borrow().as_slice(),
        [(f, RowCommand::Place { to: Some(h), before: None }), (f, RowCommand::Place { to: Some(h), before: None })]
    );
}

/// 右ボタンでの取り消し: 押すとドラッグを取り消してマークを消すが、右ボタンを離すまでマウスを捕まえたままにし、
/// その間に左ボタンを離しても落とさない。右ボタンを離すとマウスを放す。待っている間に隠す・終了の要求
/// （`cancel_modal`）が来ても放す。ドラッグしていないときの右ボタンは扱わない。
#[test]
fn right_button_cancels_row_drag_and_holds_capture_until_release() {
    use windows::Win32::UI::WindowsAndMessaging::{WM_RBUTTONDOWN, WM_RBUTTONUP};
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, [folder, ..]) = window_with_folder_row();
    let hwnd = window.hwnd();
    let tree = unsafe { GetDlgItem(Some(hwnd), ID_TREE).unwrap() };
    let folder_item = unsafe { find_tree_item(ctx_ref(hwnd).unwrap(), tree, Source::Pinned(Some(folder))) }.unwrap();
    let over_tree = tree_item_point(&window, tree, folder_item);
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();

    begin_drag(&window, 1);
    let image = shown_drag_image(hwnd);
    mouse(hwnd, WM_MOUSEMOVE, over_tree);
    assert_eq!(drop_mark(hwnd), Some(DropMark::Tree(Some(folder))));
    mouse(hwnd, WM_RBUTTONDOWN, over_tree);
    assert_drag_image_gone(hwnd, image);
    assert!(ctx.row_drag.get().is_none(), "右ボタンで取り消されない");
    assert_eq!(tree_item_at(tree, TVGN_DROPHILITE).0, 0, "取り消した後も強調が残っている");
    assert_eq!(unsafe { GetCapture() }, hwnd, "右ボタンを離す前にマウスを放した");
    mouse(hwnd, WM_LBUTTONUP, over_tree);
    assert_eq!(unsafe { GetCapture() }, hwnd);
    mouse(hwnd, WM_RBUTTONUP, over_tree);
    assert_ne!(unsafe { GetCapture() }, hwnd, "右ボタンを離してもマウスを放さない");
    assert!(!ctx.row_drag_right_up.get());

    begin_drag(&window, 1);
    mouse(hwnd, WM_RBUTTONDOWN, over_tree);
    cancel_modal(hwnd);
    assert_ne!(unsafe { GetCapture() }, hwnd, "右ボタンを待つ間の隠す要求でマウスを放さない");
    assert!(!ctx.row_drag_right_up.get());

    // ドラッグしていなければ扱わない（待つ状態にならない）
    mouse(hwnd, WM_RBUTTONDOWN, over_tree);
    assert!(!ctx.row_drag_right_up.get());
    mouse(hwnd, WM_RBUTTONUP, over_tree);
    assert!(recorder.commands.borrow().is_empty(), "取り消したドラッグで移動を伝えた");
}

/// 行のドラッグ中のキー操作（一覧の Enter・Delete・F2、Alt+↑・Alt+↓、ツリーの F2）は何もしない: 何も伝えず、
/// フォルダを開かず、ダイアログを開かず、名前の編集を始めない。ドラッグは続き、マウスも捕まえたまま。右ボタンでの
/// 取り消しの後、右ボタンを離すのを待つ間も同じ。選んでいる行がフォルダの行でも項目の行でも同じ。
#[test]
fn keys_during_row_drag_do_nothing() {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;
    use windows::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_RBUTTONDOWN, WM_RBUTTONUP};
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, [folder, ..]) = window_with_folder_row();
    let hwnd = window.hwnd();
    let tree = unsafe { GetDlgItem(Some(hwnd), ID_TREE).unwrap() };
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    // ツリーの F2 が名前の編集を始められるよう、ツリーではフォルダを選んでおく
    unsafe {
        let item = find_tree_item(ctx, tree, Source::Pinned(Some(folder))).unwrap();
        select_tree_item(tree, TVGN_CARET, item);
    }
    recorder.selected.borrow_mut().clear();
    let press = |target: HWND, vk: u16| unsafe {
        SendMessageW(target, WM_KEYDOWN, Some(WPARAM(vk as usize)), Some(LPARAM(0)));
    };
    let try_keys = |selected: i32| {
        select_row(&window, selected);
        unsafe {
            let _ = SetFocus(Some(list(&window)));
        }
        // ダイアログが開いてしまったら、予備のタイマーが閉じる（`finish_menu_test` が真になる）
        during_dialog(hwnd, || {});
        press_through_dialog_manager(&window, list(&window), VK_RETURN.0);
        press(list(&window), VK_DELETE.0);
        press(list(&window), VK_F2.0);
        send_command(hwnd, CMD_MOVE_UP);
        send_command(hwnd, CMD_MOVE_DOWN);
        press(tree, VK_F2.0);
        pump(hwnd, 30);
        assert!(!finish_menu_test(), "ドラッグ中のキー操作でダイアログを開いた");
        assert_eq!(ctx.edit.state.get(), EditState::None, "ドラッグ中に名前の編集を始めた");
        assert_eq!(unsafe { GetCapture() }, hwnd, "キー操作でマウスを放した");
    };

    for selected in [0, 1] {
        begin_drag(&window, 1);
        try_keys(selected);
        assert!(ctx.row_drag.get().is_some(), "キー操作でドラッグが終わった");
        unsafe {
            SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(0)));
        }
        assert!(ctx.row_drag.get().is_none());
    }
    // 右ボタンを離すのを待つ間
    begin_drag(&window, 1);
    mouse(hwnd, WM_RBUTTONDOWN, POINT { x: 0, y: 0 });
    assert!(ctx.row_drag_right_up.get());
    try_keys(1);
    mouse(hwnd, WM_RBUTTONUP, POINT { x: 0, y: 0 });
    assert!(!ctx.row_drag_right_up.get());

    assert!(recorder.commands.borrow().is_empty(), "ドラッグ中のキー操作を伝えた");
    assert!(recorder.activated.borrow().is_empty(), "ドラッグ中に行を送った");
    assert!(recorder.deleted.borrow().is_empty(), "ドラッグ中に行を消した");
    assert!(recorder.tree_commands.borrow().is_empty(), "ドラッグ中にフォルダを消した・名前を変えた");
    assert!(recorder.renamed.borrow().is_empty(), "ドラッグ中に名前を変えた");
    assert!(recorder.selected.borrow().is_empty(), "ドラッグ中にフォルダを開いた");
}

/// ドラッグの間にツリーの選択が変わる（一覧が別のフォルダを出す）・検索を始める（ハンドラがドラッグを許さなく
/// なる）と、一覧の上には落とせない（マークを出さず、離しても伝えない）。元に戻れば、また一覧の上に落とせる。
/// 起床による作り直しでも、同じ表示元のままなら落とせ、表示中のフォルダが消えて「履歴」へ切り替わると落とせない。
#[test]
fn row_drag_does_not_drop_on_list_after_list_changes() {
    use crate::native::model::FolderCounts;
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, [folder, item, history]) = window_with_folder_row();
    let hwnd = window.hwnd();
    let tree = unsafe { GetDlgItem(Some(hwnd), ID_TREE).unwrap() };
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    let select_tree = |source: Source| unsafe {
        let item = find_tree_item(ctx, tree, source).unwrap();
        select_tree_item(tree, TVGN_CARET, item);
    };
    // フォルダの行の中央（落とせればそのフォルダの中）
    let on_folder_row = list_row_point(&window, 0, 0.5);
    let mark_over_list = || {
        mouse(hwnd, WM_MOUSEMOVE, on_folder_row);
        drop_mark(hwnd)
    };

    begin_drag(&window, 1);
    assert_eq!(mark_over_list(), Some(DropMark::Into(folder)));
    select_tree(Source::Pinned(Some(folder)));
    assert_eq!(mark_over_list(), None, "ツリーの選択が変わった後も一覧の上に落とせる");
    select_tree(Source::Pinned(None));
    assert_eq!(mark_over_list(), Some(DropMark::Into(folder)), "元の選択に戻っても一覧の上に落とせない");
    recorder.no_drag.set(true);
    assert_eq!(mark_over_list(), None, "検索を始めた後も一覧の上に落とせる");
    recorder.no_drag.set(false);
    assert_eq!(mark_over_list(), Some(DropMark::Into(folder)));

    // 起床による作り直し（`App::rebuild` の `set_tree`・`set_rows` と同じ呼び方）
    let tree_nodes = |children: Vec<TreeNode>| {
        vec![
            TreeNode { label: HISTORY_LABEL.into(), source: Source::History, children: vec![] },
            TreeNode { label: "ピン留め".into(), source: Source::Pinned(None), children },
        ]
    };
    let folder_node = TreeNode { label: "f".into(), source: Source::Pinned(Some(folder)), children: vec![] };
    set_tree(hwnd, &tree_nodes(vec![folder_node]), Source::Pinned(None));
    let rows = vec![
        Row { id: folder, pinned: true, folder: Some(FolderCounts { items: 0, folders: 0 }), ..row("f") },
        Row { id: item, pinned: true, ..row("p") },
        Row { id: history, ..row("h") },
    ];
    set_rows(hwnd, rows, false);
    assert_eq!(mark_over_list(), Some(DropMark::Into(folder)), "同じ表示元で作り直した後に一覧の上に落とせない");
    set_tree(hwnd, &tree_nodes(vec![]), Source::History);
    set_rows(hwnd, vec![Row { id: history, ..row("h") }], false);
    assert_eq!(mark_over_list(), None, "表示中のフォルダが消えて履歴へ切り替わった後も一覧の上に落とせる");

    mouse(hwnd, WM_LBUTTONUP, on_folder_row);
    assert!(ctx.row_drag.get().is_none());
    assert_ne!(unsafe { GetCapture() }, hwnd);
    assert!(recorder.commands.borrow().is_empty(), "一覧が変わった後に一覧の上へ落とした");
}

/// 実際のマウスの入力で、`from` を押して `over` まで動かす（どちらもウィンドウのクライアント座標。`from` の下は子のウィンドウ
/// `press_on` のはず）。押して動かす・離すのは別のスレッドから行い（一覧・ツリーはドラッグを検知するまで押下の
/// 処理から戻らない）、このスレッドはメッセージを処理し続ける。動かし終えたときに、ウィンドウがマウスを捕まえているかと
/// 落とす先のマークを記録して返す。その後、`right_cancel` なら右ボタンを押して離してから、左ボタンを離す（そうで
/// なければ左ボタンを離すだけ）。カーソルは最後に元へ戻す。
fn real_mouse_drag(
    window: &ViewerWindow,
    press_on: HWND,
    from: POINT,
    over: POINT,
    right_cancel: bool,
) -> Option<(bool, Option<DropMark>)> {
    use std::sync::mpsc;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_MOUSE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT, SendInput,
    };
    use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;
    let hwnd = window.hwnd();
    // 位置は決めて置く（CW_USEDEFAULT は作るたびにずらして置くので、ほかのテストの後では行が画面の外に出うる）
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 100, 100, 0, 0, SWP_NOSIZE);
    }
    pump(hwnd, 50);
    let to_screen = |mut p: POINT| {
        let _ = unsafe { ClientToScreen(hwnd, &mut p) };
        (p.x, p.y)
    };
    let from = to_screen(from);
    let over = to_screen(over);
    let under = unsafe { windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(POINT { x: from.0, y: from.1 }) };
    let (mut rect, ex) = (RECT::default(), unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowLongW(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE,
        )
    });
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rect) };
    assert_eq!(
        under,
        press_on,
        "押す位置 {from:?} の下が押すはずのウィンドウではない（ウィンドウ {rect:?}、拡張スタイル {ex:#x}、表示 {}）",
        is_visible(hwnd)
    );
    let mut saved = POINT::default();
    unsafe { GetCursorPos(&mut saved) }.unwrap();
    let (moved_tx, moved) = mpsc::channel();
    let (ack, ack_rx) = mpsc::channel::<()>();
    let input = std::thread::spawn(move || {
        let button = |flags: MOUSE_EVENT_FLAGS| unsafe {
            let event = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } },
            };
            SendInput(&[event], std::mem::size_of::<INPUT>() as i32);
        };
        let pause = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
        unsafe { SetCursorPos(from.0, from.1) }.unwrap();
        pause(100);
        button(MOUSEEVENTF_LEFTDOWN);
        pause(100);
        // ドラッグと判定される幅を超えるよう、少しずつ動かす
        for step in 1..=10 {
            unsafe { SetCursorPos(from.0 + (over.0 - from.0) * step / 10, from.1 + (over.1 - from.1) * step / 10) }
                .unwrap();
            pause(30);
        }
        pause(100);
        moved_tx.send(()).unwrap();
        let _ = ack_rx.recv_timeout(std::time::Duration::from_secs(5));
        if right_cancel {
            button(MOUSEEVENTF_RIGHTDOWN);
            pause(100);
            button(MOUSEEVENTF_RIGHTUP);
            pause(100);
        }
        button(MOUSEEVENTF_LEFTUP);
        pause(100);
        unsafe { SetCursorPos(saved.x, saved.y) }.unwrap();
    });
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut during = None;
    while std::time::Instant::now() < until && !input.is_finished() {
        pump(hwnd, 10);
        if during.is_none() && moved.try_recv().is_ok() {
            during = Some((unsafe { GetCapture() } == hwnd, drop_mark(hwnd)));
            ack.send(()).unwrap();
        }
    }
    input.join().unwrap();
    pump(hwnd, 100);
    during
}

/// 実際のマウスの入力で、ピン留めの行を押して動かすと一覧がドラッグを検知し（`LVN_BEGINDRAG`）、ウィンドウがマウスを
/// 捕まえて、フォルダの行の上で離すとそのフォルダへの移動を伝える。
/// マウスのカーソルを動かす（終わったら戻す）ので、通常の実行では動かさない。
#[test]
#[ignore]
fn real_mouse_drag_moves_row_into_folder() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, [folder, item, _]) = window_with_folder_row();
    let during = real_mouse_drag(
        &window,
        list(&window),
        list_row_point(&window, 1, 0.5),
        list_row_point(&window, 0, 0.5),
        false,
    );
    assert_eq!(during, Some((true, Some(DropMark::Into(folder)))), "ドラッグが始まらない・マークが違う");
    assert_ne!(unsafe { GetCapture() }, window.hwnd());
    assert_eq!(recorder.commands.borrow().as_slice(), [(item, RowCommand::Place { to: Some(folder), before: None })]);
}

/// 実際のマウスの入力で、ツリーのピン留めのフォルダを押して動かすとツリーがドラッグを検知し（`TVN_BEGINDRAG`）、
/// ウィンドウがマウスを捕まえる。押してもツリーの選択（一覧に出しているフォルダ）は変わらないので、一覧の上にも落とせる。
/// ツリーのほかのフォルダの上で離すとその中へ、一覧の最後の行の下端で離すと一覧のフォルダの末尾へ移す。
/// マウスのカーソルを動かす（終わったら戻す）ので、通常の実行では動かさない。
#[test]
#[ignore]
fn real_mouse_tree_folder_drag_moves_into_tree_and_list() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, tree, [f, _g, h, _p], [_history, _root, f_item, _g_item, h_item]) =
        window_with_folder_tree();
    let hwnd = window.hwnd();
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    let during = real_mouse_drag(
        &window,
        tree,
        tree_item_point(&window, tree, f_item),
        tree_item_point(&window, tree, h_item),
        false,
    );
    assert_eq!(during, Some((true, Some(DropMark::Tree(Some(h))))), "ドラッグが始まらない・マークが違う");
    assert_eq!(unsafe { selected_tree_source(ctx, tree) }, Some(Source::Pinned(None)), "押してツリーの選択が変わった");
    let during =
        real_mouse_drag(&window, tree, tree_item_point(&window, tree, f_item), list_row_point(&window, 2, 0.9), false);
    assert_eq!(during, Some((true, Some(DropMark::Before(None)))), "一覧の上に落とせない");
    assert_eq!(unsafe { selected_tree_source(ctx, tree) }, Some(Source::Pinned(None)));
    assert_ne!(unsafe { GetCapture() }, hwnd);
    assert!(recorder.selected.borrow().is_empty(), "ドラッグで表示元の切り替えを伝えた");
    assert_eq!(
        recorder.commands.borrow().as_slice(),
        [(f, RowCommand::Place { to: Some(h), before: None }), (f, RowCommand::Place { to: None, before: None })]
    );
}

/// 実際のマウスの入力で、ドラッグ中に右クリックすると取り消され、その後に左ボタンを離しても移動を伝えない。
/// 右ボタンを離す操作が一覧へ渡って、右クリックのメニューを求めることもない。マウスは最後に放している。
/// マウスのカーソルを動かす（終わったら戻す）ので、通常の実行では動かさない。
#[test]
#[ignore]
fn real_mouse_right_click_cancels_drag_without_menu() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, [folder, ..]) = window_with_folder_row();
    let during =
        real_mouse_drag(&window, list(&window), list_row_point(&window, 1, 0.5), list_row_point(&window, 0, 0.5), true);
    assert_eq!(during, Some((true, Some(DropMark::Into(folder)))), "ドラッグが始まらない・マークが違う");
    let ctx = unsafe { ctx_ref(window.hwnd()) }.unwrap();
    assert!(ctx.row_drag.get().is_none() && !ctx.row_drag_right_up.get());
    assert_ne!(unsafe { GetCapture() }, window.hwnd(), "マウスを放していない");
    assert!(recorder.commands.borrow().is_empty(), "取り消したのに移動を伝えた");
    assert!(recorder.menu_requests.borrow().is_empty(), "右ボタンを離す操作で右クリックのメニューを求めた");
    assert!(recorder.tree_menu_requests.borrow().is_empty());
}

// --- ツリーの名前の編集 ---

fn edit_control(tree: HWND) -> HWND {
    use windows::Win32::UI::Controls::TVM_GETEDITCONTROL;
    HWND(unsafe { SendMessageW(tree, TVM_GETEDITCONTROL, None, None).0 } as *mut _)
}

/// `IsDialogMessageW` が Enter・Esc から作るのと同じ `WM_COMMAND`（code 0・lParam 0）を送り、後始末まで進める。
fn dialog_key(hwnd: HWND, id: i32) {
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(id as usize)), Some(LPARAM(0)));
    }
    pump(hwnd, 30);
}

fn item_label(tree: HWND, item: HTREEITEM) -> String {
    let mut buf = [0u16; 64];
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

/// 子の項目（`parent` の子を順に）。
fn children(tree: HWND, parent: HTREEITEM) -> Vec<HTREEITEM> {
    let next = |flag: u32, from: HTREEITEM| unsafe {
        HTREEITEM(SendMessageW(tree, TVM_GETNEXTITEM, Some(WPARAM(flag as usize)), Some(LPARAM(from.0))).0)
    };
    let mut out = Vec::new();
    let mut item = next(TVGN_CHILD, parent);
    while item.0 != 0 {
        out.push(item);
        item = next(TVGN_NEXT, item);
    }
    out
}

/// メニューから名前の変更を選ぶと編集が始まる。編集欄の通知（id 1 の EN_CHANGE など lParam が 0 でない
/// WM_COMMAND）では確定しない。Enter（IDOK）で確定し、前後の空白を除いた名前で頼む。ツリーの文字は
/// 変えない（保存が済んでから表示する）。選択・表示元は変わらない。
#[test]
fn rename_from_menu_commits_on_enter_and_keeps_label_until_saved() {
    use windows::Win32::UI::WindowsAndMessaging::EN_CHANGE;
    let _gui = crate::tray::lock_gui_resource_tests();
    let folder = Uuid::new_v4();
    let (window, recorder, tree, [history, _pinned, folder_item]) = window_with_tree(Source::History, folder);
    let hwnd = window.hwnd();
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    *recorder.tree_menu.borrow_mut() =
        Some(TreeMenu::PinnedFolder { id: folder, title: "f".into(), items: 0, folders: 0 });

    // 「フォルダの作成」「名前の変更」「（区切り線）」「削除...」の2番目
    choose_in_menu(hwnd, KEY_SECOND, None);
    let at = tree_point(tree, folder_item, false);
    tree_context_menu(hwnd, tree, at.x, at.y);
    assert!(!finish_menu_test(), "メニューで選べなかった");
    assert_eq!(ctx.edit.state.get(), EditState::Editing(EditTarget::Rename { id: folder }));
    let edit = edit_control(tree);
    assert!(!edit.is_invalid(), "編集欄が無い");
    assert!(notice_blocked(hwnd), "編集中に失敗の通知を止めていない");

    unsafe {
        let _ = SetWindowTextW(edit, w!("  新しい名前 "));
        SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(1 | (EN_CHANGE as usize) << 16)), Some(LPARAM(edit.0 as isize)));
    }
    assert!(matches!(ctx.edit.state.get(), EditState::Editing(_)), "編集欄の通知で編集が終わった");
    dialog_key(hwnd, IDOK.0);
    assert_eq!(ctx.edit.state.get(), EditState::None);
    assert_eq!(
        recorder.tree_commands.borrow().as_slice(),
        [TreeCommand::RenameFolder { id: folder, title: "新しい名前".into() }]
    );
    assert_eq!(item_label(tree, folder_item), "f", "保存を待たずに名前を変えた");
    assert_eq!(tree_item_at(tree, TVGN_CARET), history);
    assert!(recorder.selected.borrow().is_empty(), "表示元の切り替えを伝えた");
    assert!(!notice_blocked(hwnd));
}

/// ピン留めの根のメニューから作成を選ぶと、根の子の末尾に仮の項目（TEMP_TOKEN）を出して名前を入れる。
/// Esc（IDCANCEL）・空の名前では何も頼まず、確定なら親と名前で頼む。どの場合も後始末で仮の項目を消す。
#[test]
fn create_from_menu_uses_temporary_item_and_removes_it() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let folder = Uuid::new_v4();
    let (window, recorder, tree, [_history, pinned, _folder_item]) = window_with_tree(Source::History, folder);
    let hwnd = window.hwnd();
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    *recorder.tree_menu.borrow_mut() = Some(TreeMenu::PinnedRoot);
    let start = || {
        choose_in_menu(hwnd, KEY_FIRST, None);
        let at = tree_point(tree, pinned, false);
        tree_context_menu(hwnd, tree, at.x, at.y);
        assert!(!finish_menu_test(), "メニューで選べなかった");
    };

    start();
    assert_eq!(ctx.edit.state.get(), EditState::Editing(EditTarget::Create { parent: None }));
    let kids = children(tree, pinned);
    assert_eq!(kids.len(), 2, "仮の項目が無い");
    assert_eq!(item_label(tree, kids[1]), NEW_FOLDER_LABEL);
    assert_eq!(unsafe { tree_item_source(ctx, tree, kids[1]) }, None, "仮の項目が表示元になっている");
    dialog_key(hwnd, IDCANCEL.0);
    assert_eq!(ctx.edit.state.get(), EditState::None);
    assert_eq!(children(tree, pinned).len(), 1, "取り消しの後に仮の項目が残った");

    start();
    unsafe {
        let _ = SetWindowTextW(edit_control(tree), w!(" \u{3000} "));
    }
    dialog_key(hwnd, IDOK.0);
    assert!(recorder.tree_commands.borrow().is_empty(), "空の名前で頼んだ");

    start();
    unsafe {
        let _ = SetWindowTextW(edit_control(tree), w!("箱"));
    }
    dialog_key(hwnd, IDOK.0);
    assert_eq!(
        recorder.tree_commands.borrow().as_slice(),
        [TreeCommand::CreateFolder { parent: None, title: "箱".into() }]
    );
    assert_eq!(children(tree, pinned).len(), 1, "確定の後に仮の項目が残った");
    assert!(recorder.selected.borrow().is_empty());
}

/// F2 は選んでいるピン留めのフォルダの名前の変更を始める。ほかの項目では始めない。
#[test]
fn f2_starts_rename_only_on_pinned_folder() {
    use windows::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
    let _gui = crate::tray::lock_gui_resource_tests();
    let folder = Uuid::new_v4();
    let (window, _recorder, tree, _items) = window_with_tree(Source::History, folder);
    let hwnd = window.hwnd();
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    let f2 = || unsafe {
        SendMessageW(tree, WM_KEYDOWN, Some(WPARAM(VK_F2.0 as usize)), Some(LPARAM(0)));
    };
    f2();
    assert_eq!(ctx.edit.state.get(), EditState::None, "履歴で名前の変更を始めた");

    let (window, _recorder, tree, _items) = window_with_tree(Source::Pinned(Some(folder)), folder);
    let hwnd = window.hwnd();
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    unsafe {
        SendMessageW(tree, WM_KEYDOWN, Some(WPARAM(VK_F2.0 as usize)), Some(LPARAM(0)));
    }
    assert_eq!(ctx.edit.state.get(), EditState::Editing(EditTarget::Rename { id: folder }));
    dialog_key(hwnd, IDCANCEL.0);
    assert_eq!(ctx.edit.state.get(), EditState::None);
}

fn nodes_without_folder() -> Vec<TreeNode> {
    vec![
        TreeNode { label: HISTORY_LABEL.into(), source: Source::History, children: vec![] },
        TreeNode { label: "ピン留め".into(), source: Source::Pinned(None), children: vec![] },
    ]
}

/// 編集中のツリーの作り直しは保留し、後始末で最後の構成で作り直す。選ぶ表示元は、編集を始めたときの
/// 選択が消えていれば保留の `selected`。アプリの表示元と同じなら伝えない。
#[test]
fn tree_rebuild_during_edit_is_held_and_applied_after() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let folder = Uuid::new_v4();
    let (window, recorder, tree, [_history, pinned, folder_item]) =
        window_with_tree(Source::Pinned(Some(folder)), folder);
    let hwnd = window.hwnd();
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    unsafe { begin_edit(hwnd, ctx, EditTarget::Rename { id: folder }) };
    assert!(matches!(ctx.edit.state.get(), EditState::Editing(_)));

    // 編集中に、フォルダが消えた構成が来て、アプリは表示元を履歴へ戻した
    set_tree(hwnd, &nodes_without_folder(), Source::History);
    assert_eq!(children(tree, pinned), [folder_item], "編集中に作り直した");
    assert!(!edit_control(tree).is_invalid(), "編集欄が消えた");
    dialog_key(hwnd, IDCANCEL.0);
    assert_eq!(ctx.edit.state.get(), EditState::None);
    let pinned_now = tree_item_at(tree, TVGN_CARET);
    assert_eq!(unsafe { tree_item_source(ctx, tree, pinned_now) }, Some(Source::History), "消えた表示元を選んだ");
    let pinned_item = unsafe { find_tree_item(ctx, tree, Source::Pinned(None)) }.unwrap();
    assert!(children(tree, pinned_item).is_empty(), "保留した構成で作り直していない");
    assert!(ctx.edit.pending_tree.borrow().is_none(), "保留を使い切っていない");
    assert!(recorder.selected.borrow().is_empty(), "アプリと同じ表示元なのに伝えた");
}

/// 編集の間にユーザーがマウスで選んだ表示元は、後始末で採り、アプリへ1回伝える。
#[test]
fn user_choice_during_edit_is_adopted_and_reported_once() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let folder = Uuid::new_v4();
    let (window, recorder, tree, [history, _pinned, _folder_item]) =
        window_with_tree(Source::Pinned(Some(folder)), folder);
    let hwnd = window.hwnd();
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    unsafe { begin_edit(hwnd, ctx, EditTarget::Rename { id: folder }) };

    // ツリーの TVN_SELCHANGED（マウスで「履歴」を選んだ）を届ける
    let nm = NMTREEVIEWW {
        hdr: NMHDR { hwndFrom: tree, idFrom: ID_TREE as usize, code: TVN_SELCHANGEDW },
        action: TVC_BYMOUSE,
        itemNew: TVITEMW { hItem: history, lParam: LPARAM(0), ..Default::default() },
        ..Default::default()
    };
    unsafe {
        SendMessageW(hwnd, WM_NOTIFY, Some(WPARAM(ID_TREE as usize)), Some(LPARAM(&nm as *const _ as isize)));
    }
    assert!(recorder.selected.borrow().is_empty(), "編集中に表示元の切り替えを伝えた");
    dialog_key(hwnd, IDCANCEL.0);
    assert_eq!(recorder.selected.borrow().as_slice(), [Source::History]);
    assert_eq!(tree_item_at(tree, TVGN_CARET), history);
}

/// 隠す・終了の要求（`cancel_modal`）は編集を取り消す。始めている途中（フォーカスを移した後・
/// `TVN_BEGINLABELEDIT` の前）に来ても開始を止め、後始末は一度だけで、仮の項目も消える。
#[test]
fn cancel_request_stops_edit_at_every_stage() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let folder = Uuid::new_v4();
    let (window, recorder, tree, [_history, pinned, _folder_item]) = window_with_tree(Source::History, folder);
    let hwnd = window.hwnd();
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();

    unsafe { begin_edit(hwnd, ctx, EditTarget::Rename { id: folder }) };
    assert!(matches!(ctx.edit.state.get(), EditState::Editing(_)));
    cancel_modal(hwnd);
    assert_eq!(ctx.edit.state.get(), EditState::Finishing);
    pump(hwnd, 30);
    assert_eq!(ctx.edit.state.get(), EditState::None);

    for point in ["after_focus", "before_begin"] {
        EDIT_HOOK.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |hwnd, at| {
                if at == point {
                    cancel_modal(hwnd);
                }
            }))
        });
        unsafe { begin_edit(hwnd, ctx, EditTarget::Create { parent: None }) };
        EDIT_HOOK.with(|hook| *hook.borrow_mut() = None);
        assert!(edit_control(tree).is_invalid(), "{point}: 取り消したのに編集が始まった");
        assert_eq!(ctx.edit.state.get(), EditState::Finishing, "{point}");
        pump(hwnd, 30);
        assert_eq!(ctx.edit.state.get(), EditState::None, "{point}");
        assert!(ctx.edit.done.borrow().is_none());
        assert_eq!(children(tree, pinned).len(), 1, "{point}: 仮の項目が残った");
    }
    assert!(recorder.tree_commands.borrow().is_empty());
}

/// 編集中（後始末が済むまで）は、ツリー・一覧の右クリックメニュー、新しい編集、右ボタンの押下の追跡を
/// 止める。
#[test]
fn menus_and_new_edits_are_blocked_while_editing() {
    use windows::Win32::UI::WindowsAndMessaging::WM_RBUTTONDOWN;
    let _gui = crate::tray::lock_gui_resource_tests();
    let folder = Uuid::new_v4();
    let (window, recorder, tree, [history, _pinned, _folder_item]) = window_with_tree(Source::History, folder);
    let hwnd = window.hwnd();
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    *recorder.tree_menu.borrow_mut() = Some(TreeMenu::History);
    *recorder.menu.borrow_mut() = Some(RowMenu::default());
    unsafe { begin_edit(hwnd, ctx, EditTarget::Rename { id: folder }) };

    assert_no_menu(hwnd, || tree_context_menu(hwnd, tree, -1, -1), "編集中にツリーのメニューを出した");
    assert_no_menu(hwnd, || context_menu_at(&window, -1, -1), "編集中に一覧のメニューを出した");
    assert!(recorder.tree_menu_requests.borrow().is_empty());
    let at = tree_point(tree, history, false);
    let mut client = at;
    unsafe {
        let _ = ScreenToClient(tree, &mut client);
        SendMessageW(
            tree,
            WM_RBUTTONDOWN,
            Some(WPARAM(0x0002)),
            Some(LPARAM(((client.y as u16 as u32) << 16 | client.x as u16 as u32) as isize)),
        );
    }
    assert_eq!(ctx.tree_rpress.get(), None, "編集中に右ボタンの押下を追った");
    unsafe { begin_edit(hwnd, ctx, EditTarget::Create { parent: None }) };
    assert_eq!(ctx.edit.state.get(), EditState::Editing(EditTarget::Rename { id: folder }), "編集中に別の編集を始めた");
    dialog_key(hwnd, IDCANCEL.0);
    assert_eq!(ctx.edit.state.get(), EditState::None);
}

/// 名前の編集の後始末を待つ間（`Finishing`）の Enter・Esc は、編集にも一覧・検索欄にも使わない
/// （検索欄を消さない）。
#[test]
fn enter_and_esc_while_finishing_edit_are_swallowed() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let folder = Uuid::new_v4();
    let (window, recorder, tree, _items) = window_with_tree(Source::History, folder);
    let hwnd = window.hwnd();
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    let search = search(&window);
    unsafe {
        let _ = SetWindowTextW(search, w!("abc"));
        begin_edit(hwnd, ctx, EditTarget::Rename { id: folder });
        use windows::Win32::UI::Controls::TVM_ENDEDITLABELNOW as END;
        SendMessageW(tree, END, Some(WPARAM(1)), None);
    }
    assert_eq!(ctx.edit.state.get(), EditState::Finishing);
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(0)));
        SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(IDOK.0 as usize)), Some(LPARAM(0)));
    }
    assert_eq!(window_text(search), "abc", "後始末を待つ間の Esc で検索欄を消した");
    assert!(recorder.activated.borrow().is_empty());
    pump(hwnd, 30);
    assert_eq!(ctx.edit.state.get(), EditState::None);
}

/// Esc の検索欄の消去は `IsDialogMessageW` からの IDCANCEL（lParam 0）だけ。コントロールからの通知
/// （lParam がそのコントロール）では消さない。
#[test]
fn idcancel_from_control_notification_does_not_clear_search() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let hwnd = window.hwnd();
    let search = search(&window);
    unsafe {
        let _ = SetWindowTextW(search, w!("abc"));
        SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(search.0 as isize)));
    }
    assert_eq!(window_text(search), "abc", "コントロールからの通知で検索欄を消した");
    unsafe {
        SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(0)));
    }
    assert_eq!(window_text(search), "");
}

// --- 終了・起動 ---

thread_local! {
    /// やり直しのタイマーが閉じる要求をやり直した回数（テスト用）
    pub(super) static CLOSE_RETRIES: Cell<usize> = const { Cell::new(0) };
}

/// 後片付け中は、送られた `WM_CLOSE`・`WM_ENDSESSION`・`WM_ACTIVATE` や起床でアプリの処理を呼ばず、
/// `WM_CLOSE` でウィンドウを壊さない。そのまま `ViewerWindow` を破棄しても、ウィンドウの破棄の処理は通る。
#[test]
fn teardown_ignores_handlers_but_lets_window_be_destroyed() {
    use windows::Win32::UI::WindowsAndMessaging::WA_ACTIVE;
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    let hwnd = window.hwnd();
    begin_teardown(hwnd);
    unsafe {
        SendMessageW(hwnd, WM_CLOSE, None, None);
        SendMessageW(hwnd, WM_ENDSESSION, Some(WPARAM(1)), None);
        SendMessageW(hwnd, WM_ACTIVATE, Some(WPARAM(WA_ACTIVE as usize)), None);
        let _ = PostMessageW(Some(hwnd), WM_APP_WAKE, WPARAM(0), LPARAM(0));
    }
    pump(hwnd, 30);
    assert_eq!(recorder.closes.get(), 0, "後片付け中に閉じる処理を呼んだ");
    assert_eq!(recorder.end_sessions.get(), 0, "後片付け中にセッションの終了の処理を呼んだ");
    assert_eq!(recorder.wakes.get(), 0, "後片付け中に起床の処理を呼んだ");
    assert!(unsafe { IsWindow(Some(hwnd)) }.as_bool(), "WM_CLOSE でウィンドウが壊れた");
    let handler_refs = Rc::strong_count(&recorder);
    drop(window);
    assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
    assert!(Rc::strong_count(&recorder) < handler_refs, "破棄でハンドラを手放していない");
}

/// 終了の要求の後もメニューが開いていれば、やり直しのタイマーが閉じる要求を出し直して閉じる
/// （ここでは、最初の閉じる要求を出さずにタイマーだけを張り、`EndMenu` が一度で閉じなかった場合に
/// 見立てる。実際に `EndMenu` が失敗する環境で閉じることは確かめられない）。閉じたらタイマーは止まる。
#[test]
fn close_retry_timer_closes_menu_and_dialog_then_stops() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, _ids) = window_with_rows(&["a"], 0);
    *recorder.menu.borrow_mut() = Some(RowMenu::default());
    let hwnd = window.hwnd();

    CLOSE_RETRIES.with(|n| n.set(0));
    during_menu(move || retry_modal_close(hwnd));
    context_menu_at(&window, -1, -1);
    assert!(!finish_menu_test(), "やり直しのタイマーでメニューが閉じなかった");
    assert!(CLOSE_RETRIES.with(Cell::get) >= 1, "閉じる要求をやり直していない");
    assert!(recorder.commands.borrow().is_empty());
    pump(hwnd, CLOSE_RETRY_MS as u64 * 2 + 100);
    let after_close = CLOSE_RETRIES.with(Cell::get);
    pump(hwnd, CLOSE_RETRY_MS as u64 * 2 + 100);
    assert_eq!(CLOSE_RETRIES.with(Cell::get), after_close, "閉じた後もタイマーが動いている");

    // 確認ダイアログも同じ（キャンセルになり、履歴のクリアは伝えない）
    CLOSE_RETRIES.with(|n| n.set(0));
    during_dialog(hwnd, move || retry_modal_close(hwnd));
    send_command(hwnd, CMD_CLEAR_HISTORY);
    assert!(!finish_menu_test(), "やり直しのタイマーで確認が閉じなかった");
    assert!(CLOSE_RETRIES.with(Cell::get) >= 1);
    assert!(recorder.tools.borrow().is_empty(), "キャンセルなのに伝えた");
}

/// 後片付けに入ると、やり直しのタイマーは止まる（閉じる要求を出さない）。
#[test]
fn begin_teardown_stops_close_retry_timer() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder, _ids) = window_with_rows(&["a"], 0);
    *recorder.menu.borrow_mut() = Some(RowMenu::default());
    let hwnd = window.hwnd();
    CLOSE_RETRIES.with(|n| n.set(0));
    during_menu(move || {
        retry_modal_close(hwnd);
        begin_teardown(hwnd);
    });
    context_menu_at(&window, -1, -1);
    // タイマーが止まっているので、予備のタイマーが閉じる
    assert!(finish_menu_test(), "後片付けに入った後もタイマーでメニューを閉じた");
    assert_eq!(CLOSE_RETRIES.with(Cell::get), 0);
}

/// 二重起動の表示要求: ウィンドウが遅れて見つかっても届く。投稿に失敗したら続けてやり直す。上限まで
/// 届けられなければ false。
#[test]
fn show_request_waits_for_window_until_limit() {
    use std::time::Duration;
    let fake = HWND(0x1234 as *mut _);
    let tries = Cell::new(0);
    let found_later = || {
        tries.set(tries.get() + 1);
        (tries.get() >= 3).then_some(fake)
    };
    assert!(deliver_show_request(found_later, |h| h == fake, Duration::from_secs(5), Duration::from_millis(1)));
    assert_eq!(tries.get(), 3);

    let posts = Cell::new(0);
    let post_fails_once = |_h: HWND| {
        posts.set(posts.get() + 1);
        posts.get() >= 2
    };
    assert!(deliver_show_request(|| Some(fake), post_fails_once, Duration::from_secs(5), Duration::from_millis(1)));
    assert_eq!(posts.get(), 2);

    let started = std::time::Instant::now();
    assert!(!deliver_show_request(|| None, |_h| true, Duration::from_millis(50), Duration::from_millis(5)));
    assert!(started.elapsed() >= Duration::from_millis(50));
}

/// Ctrl+F はアクセラレータで検索欄へのコマンドになる（Ctrl を押していなければ変換しない）。
/// ほかのウィンドウ宛てのキー操作は変換しない。Ctrl の状態は、このスレッドのキーの状態を書き換えて作る。
#[test]
fn ctrl_f_is_translated_only_for_viewer() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState, VK_CONTROL};
    use windows::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let (other, _other_recorder) = create_test_window();
    let hwnd = window.hwnd();
    let key = |target: HWND| MSG {
        hwnd: target,
        message: WM_KEYDOWN,
        wParam: WPARAM(b'F' as usize),
        lParam: LPARAM(0x0021_0001),
        ..Default::default()
    };
    let mut saved = [0u8; 256];
    unsafe {
        GetKeyboardState(&mut saved).unwrap();
    }
    let with_ctrl = |down: bool| {
        let mut state = saved;
        state[VK_CONTROL.0 as usize] = if down { 0x80 } else { 0 };
        unsafe { SetKeyboardState(&state).unwrap() };
    };
    with_ctrl(false);
    let plain = translate_accelerator(hwnd, &key(list(&window)));
    with_ctrl(true);
    let ctrl = translate_accelerator(hwnd, &key(list(&window)));
    let foreign = translate_accelerator(hwnd, &key(other.hwnd()));
    unsafe {
        SetKeyboardState(&saved).unwrap();
    }
    assert!(!plain, "Ctrl なしの F を変換した");
    assert!(ctrl, "Ctrl+F を変換しなかった");
    assert!(!foreign, "ほかのウィンドウ宛てのキー操作を変換した");
}

// --- 境目 ---

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT { left, top, right, bottom }
}

/// ドラッグする前は既定の比率の配置（ツリーは幅の 1/4、一覧の下端は高さの 6 割）に、4px の境目を
/// 挟む。境目の上の点は境目、子コントロールの上の点は境目ではない。
#[test]
fn default_layout_keeps_default_ratio_with_splitter_gaps() {
    let l = compute_layout(900, 700, 24, 96, None, None);
    assert_eq!(l.tree, rect(0, 0, 225, 700));
    assert_eq!(l.vertical_bar, rect(225, 0, 229, 700));
    assert_eq!(l.search, rect(229, 0, 900, 24));
    assert_eq!(l.list, rect(229, 24, 900, 420));
    assert_eq!(l.horizontal_bar, rect(229, 420, 900, 424));
    assert_eq!(l.preview, rect(229, 424, 900, 700));
    assert_eq!(splitter_at(&l, 226, 10), Some(Splitter::Vertical));
    assert_eq!(splitter_at(&l, 500, 421), Some(Splitter::Horizontal));
    assert_eq!(splitter_at(&l, 224, 10), None);
    assert_eq!(splitter_at(&l, 500, 419), None);
    // 横の境目はツリーの横まで伸びない（縦の境目が優先）
    assert_eq!(splitter_at(&l, 100, 421), None);
}

/// ドラッグで決めた大きさは 96 DPI 基準で、ウィンドウの DPI で換算する。最小値（ツリーの幅 80・右側 200・
/// 一覧とプレビューの高さ 60）で制限し、ウィンドウが狭すぎるときはツリー・プレビューの最小を優先する。
#[test]
fn dragged_sizes_are_scaled_and_clamped() {
    let l = compute_layout(900, 700, 24, 144, Some(150), Some(180));
    assert_eq!(l.tree.right, 225);
    assert_eq!(l.preview.bottom - l.preview.top, 270);

    let l = compute_layout(900, 700, 24, 96, Some(10), Some(5));
    assert_eq!(l.tree.right, 80);
    assert_eq!(l.preview.bottom - l.preview.top, 60);
    let l = compute_layout(900, 700, 24, 96, Some(10_000), Some(10_000));
    assert_eq!(l.search.right - l.search.left, 200, "右側の最小の幅を残していない");
    assert_eq!(l.list.bottom - l.list.top, 60, "一覧の最小の高さを残していない");

    // ウィンドウの最小（クライアント領域 400×300）でも最小値は収まる
    let l = compute_layout(400, 300, 24, 96, None, None);
    assert!(l.tree.right >= 80 && l.search.right - l.search.left >= 200);
    assert!(l.list.bottom - l.list.top >= 60 && l.preview.bottom - l.preview.top >= 60);
    // それより狭いと、ツリーとプレビューの最小を優先する（大きさが負にならない）
    let l = compute_layout(150, 100, 24, 96, None, None);
    assert_eq!(l.tree.right, 80);
    assert_eq!(l.preview.bottom - l.preview.top, 60);
    assert!(l.list.bottom >= l.list.top && l.search.right >= l.search.left);
}

/// 境目をマウスで押して動かすと、その境目の大きさを覚えて配置し直す。離すとドラッグを終える。
/// 動かしていない境目は比率の配置のまま。
#[test]
fn dragging_splitters_moves_panes() {
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, _recorder) = create_test_window();
    let hwnd = window.hwnd();
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    let ctx = unsafe { ctx_ref(hwnd) }.unwrap();
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let point = |x: i32, y: i32| LPARAM(((y as u16 as u32) << 16 | (x as u16 as u32)) as isize);
    let child_height = |id: i32| {
        let mut rc = RECT::default();
        unsafe {
            let child = GetDlgItem(Some(hwnd), id).unwrap();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(child, &mut rc);
        }
        rc.bottom - rc.top
    };
    let drag = |from: (i32, i32), to: (i32, i32)| unsafe {
        SendMessageW(hwnd, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(point(from.0, from.1)));
        SendMessageW(hwnd, WM_MOUSEMOVE, Some(WPARAM(1)), Some(point(to.0, to.1)));
        SendMessageW(hwnd, WM_LBUTTONUP, Some(WPARAM(0)), Some(point(to.0, to.1)));
    };

    // 覚える値は 96 DPI 基準の整数なので、100% 以外では境目の位置がその丸めの分だけずれる
    let quantized = |px: i32| dpi::scale_for_dpi(unscale(px, dpi) as i32, dpi);
    let before = current_layout(hwnd).unwrap();
    let bar = before.vertical_bar;
    drag((bar.left + 1, 50), (bar.left + 1 + 40, 50));
    let after = current_layout(hwnd).unwrap();
    assert_eq!(after.tree.right, quantized(before.tree.right + 40));
    assert_eq!(ctx.tree_width.get(), Some(unscale(before.tree.right + 40, dpi)));
    assert_eq!(ctx.preview_height.get(), None, "動かしていない境目を覚えた");
    assert!(ctx.drag.get().is_none(), "離してもドラッグが終わっていない");

    let bar = after.horizontal_bar;
    drag((bar.left + 10, bar.top + 1), (bar.left + 10, bar.top + 1 - 30));
    let moved = current_layout(hwnd).unwrap();
    assert_eq!(moved.preview.bottom - moved.preview.top, quantized(after.preview.bottom - after.preview.top + 30));
    // 子コントロールも配置し直されている
    assert_eq!(child_height(ID_PREVIEW), moved.preview.bottom - moved.preview.top);

    // DPI が変わったらドラッグを終える（押した位置のずれが古い DPI の px のため）
    let bar = moved.vertical_bar;
    let mut suggested = RECT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut suggested);
        SendMessageW(hwnd, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(point(bar.left + 1, 50)));
        assert!(ctx.drag.get().is_some());
        let dpi_param = WPARAM((dpi as usize) << 16 | dpi as usize);
        SendMessageW(hwnd, WM_DPICHANGED, Some(dpi_param), Some(LPARAM(&suggested as *const _ as isize)));
    }
    assert!(ctx.drag.get().is_none(), "DPI の変更でドラッグが終わっていない");
}

/// クリップボードのクリア・最前面の切り替えはそのまま伝え、Ctrl+F（CMD_FIND）は伝えない。
#[test]
fn tool_commands_are_reported() {
    let _gui = crate::tray::lock_gui_resource_tests();
    let (window, recorder) = create_test_window();
    send_command(window.hwnd(), CMD_CLEAR_CLIPBOARD);
    send_command(window.hwnd(), CMD_TOPMOST);
    send_command(window.hwnd(), CMD_FIND);
    send_command(window.hwnd(), CMD_CHECK_DATA);
    assert_eq!(
        recorder.tools.borrow().as_slice(),
        [ToolCommand::ClearClipboard, ToolCommand::ToggleTopmost, ToolCommand::CheckData]
    );
    assert!(!unsafe { ctx_ref(window.hwnd()) }.unwrap().accel.is_invalid());
}
