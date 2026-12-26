//! ポップアップメニューを実際に出すテストの補助（テストのビルドだけで使う。ホットキー・トレイのテストが共用する）。
//!
//! メニューを開く・閉じるのを待つ処理、前面の切り替えとメニューの開閉の記録、別のスレッドでの破棄をまとめる。GUI 用の
//! ロック（`tray::lock_gui_resource_tests`）は、呼び出し側のテストが持つ。

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MENUEND, EVENT_SYSTEM_MENUPOPUPEND, EVENT_SYSTEM_MENUPOPUPSTART,
    EVENT_SYSTEM_MENUSTART, FindWindowExW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, IsWindowVisible,
    MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WINEVENT_OUTOFCONTEXT, WM_QUIT,
};
use windows::core::{PWSTR, w};

use crate::menu_draw::test_support;

/// ウィンドウを作ったスレッドの ID（メニューを待つ関数に渡す。ウィンドウが壊れると 0 になるので、
/// テストの初めに取っておく）。
pub(crate) fn window_thread(hwnd: HWND) -> u32 {
    unsafe { GetWindowThreadProcessId(hwnd, None) }
}

/// `thread` のスレッドのポップアップメニューのウィンドウ（クラス`#32768`）が、表示の有無を問わず無くなるまで待つ
/// （モーダル中の再入テスト用。表示されるのを待つのは `open_test_menu`）。同じプロセスのほかのスレッドのメニューは
/// 数えない。
pub(crate) fn wait_for_menu_window_gone(thread: u32, timeout: Duration) -> bool {
    poll_menu_window(timeout, || menu_windows(thread).is_empty())
}

/// メニューを待つテストが失敗したときに添える状況（`thread` のメニューのウィンドウと、前面のウィンドウの
/// プロセス）。ほかのアプリの操作で前面が移ったのかを、失敗の出力から見分けるため。
pub(crate) fn menu_test_situation(thread: u32) -> String {
    let menus = menu_windows(thread);
    let visible = menus.iter().filter(|&&(_, visible)| visible).count();
    let mut foreground_pid = 0u32;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut foreground_pid)) };
    let own_pid = unsafe { GetCurrentProcessId() };
    let foreground = if foreground_pid == own_pid {
        "このプロセス".to_string()
    } else {
        format!("ほかのプロセス（pid {foreground_pid}）")
    };
    format!("メニューのウィンドウ {} 個（うち表示中 {visible} 個）、前面のウィンドウは{foreground}", menus.len())
}

/// `thread` のスレッドが持つメニューのウィンドウと、それぞれが表示されているか。
fn menu_windows(thread: u32) -> Vec<(HWND, bool)> {
    let mut found = Vec::new();
    let mut prev = HWND::default();
    while let Ok(menu) = unsafe { FindWindowExW(None, Some(prev), w!("#32768"), None) } {
        if thread != 0 && unsafe { GetWindowThreadProcessId(menu, None) } == thread {
            found.push((menu, unsafe { IsWindowVisible(menu) }.as_bool()));
        }
        prev = menu;
    }
    found
}

fn poll_menu_window(timeout: Duration, done: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// メニューのテストの間、前面のウィンドウの切り替え（すべてのプロセス）と、`thread` のスレッドのメニューの
/// 開始・終わりを、起きた順に記録する。テストが失敗したときに、前面が移ってからメニューが閉じたのか、閉じて
/// から移ったのかを見分けるため。通知（`SetWinEventHook` のプロセス外の通知）は、それを登録したスレッドが
/// メッセージを処理しているときに届くので、専用のスレッドで受ける。GUI 用のロックは呼び出し側のテストが持つ
/// （このスレッドでは取り直さない）。止めるのは `Drop`。
pub(crate) struct MenuEventRecorder {
    menu_thread: u32,
    recorder_thread: u32,
    log: Arc<Mutex<Vec<RecordedEvent>>>,
    handle: Option<JoinHandle<()>>,
}

struct RecorderState {
    menu_thread: u32,
    started: Instant,
    /// 最初の通知の発生時刻（`dwmsEventTime`）。各通知の発生時刻をこれからの差で出す
    first_event_time: Option<u32>,
    log: Arc<Mutex<Vec<RecordedEvent>>>,
}

/// 記録の1件。`foreground_pid` は前面の切り替えのときだけ、前面になったウィンドウのプロセス ID。`menu_end` は
/// メニューを出すスレッドのメニューの終わりの通知のとき真。
struct RecordedEvent {
    text: String,
    foreground_pid: Option<u32>,
    menu_end: bool,
}

thread_local! {
    static RECORDER: RefCell<Option<RecorderState>> = const { RefCell::new(None) };
}

impl MenuEventRecorder {
    /// 記録を始める。`menu_thread` はメニューを出すスレッド（`window_thread` で取る）。
    pub(crate) fn start(menu_thread: u32) -> Self {
        let log = Arc::new(Mutex::new(Vec::new()));
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread_log = Arc::clone(&log);
        let handle = thread::spawn(move || unsafe {
            // PostThreadMessageW で止められるよう、先にメッセージキューを作る
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            RECORDER.with(|r| {
                *r.borrow_mut() = Some(RecorderState {
                    menu_thread,
                    started: Instant::now(),
                    first_event_time: None,
                    log: thread_log,
                })
            });
            // EVENT_SYSTEM_FOREGROUND（3）から EVENT_SYSTEM_MENUPOPUPEND（7）まで: 前面の切り替え、メニューの
            // 開始・終わり、ポップアップの開始・終わり
            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_MENUPOPUPEND,
                None,
                Some(on_win_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            let _ = ready_tx.send((GetCurrentThreadId(), !hook.is_invalid()));
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
            if !hook.is_invalid() {
                let _ = UnhookWinEvent(hook);
            }
        });
        let (recorder_thread, hooked) = ready_rx.recv().expect("記録のスレッドが始まらなかった");
        let recorder = Self { menu_thread, recorder_thread, log, handle: Some(handle) };
        if !hooked {
            recorder.note("（通知を登録できなかった）");
        }
        recorder
    }

    /// これまでの記録（起きた順）。
    pub(crate) fn events(&self) -> String {
        let log = self.log.lock().unwrap();
        if log.is_empty() {
            "記録なし".to_string()
        } else {
            log.iter().map(|e| e.text.as_str()).collect::<Vec<_>>().join(" / ")
        }
    }

    /// テストの側の出来事（再試行など）を記録に足す。
    pub(crate) fn note(&self, text: &str) {
        self.log.lock().unwrap().push(RecordedEvent { text: text.to_string(), foreground_pid: None, menu_end: false });
    }

    /// `mark` の位置より後に、メニューを出すスレッドのメニューの終わりの記録があるか。
    pub(crate) fn menu_ended_since(&self, mark: usize) -> bool {
        self.log.lock().unwrap().iter().skip(mark).any(|e| e.menu_end)
    }

    /// 今の記録の位置（`foreground_lost_since` に渡す）。
    pub(crate) fn mark(&self) -> usize {
        self.log.lock().unwrap().len()
    }

    /// `mark` の位置より後に、前面がこのプロセス以外へ移った記録があれば、移った先の説明（最後のもの）。
    pub(crate) fn foreground_lost_since(&self, mark: usize) -> Option<String> {
        let own_pid = unsafe { GetCurrentProcessId() };
        let log = self.log.lock().unwrap();
        log.iter()
            .skip(mark)
            .filter_map(|e| e.foreground_pid.filter(|&pid| pid != own_pid))
            .next_back()
            .map(|pid| format!("pid {pid} {}", process_name(pid)))
    }

    /// 失敗の文に添える状況（今のメニューのウィンドウと前面のウィンドウ、これまでの記録）。
    pub(crate) fn situation(&self) -> String {
        format!("{}。記録: {}", menu_test_situation(self.menu_thread), self.events())
    }
}

impl Drop for MenuEventRecorder {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.recorder_thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// `SetWinEventHook` の通知（記録のスレッドで呼ばれる）。前面の切り替えはすべて、メニューの通知はメニューを
/// 出すスレッドのものだけを記録する。
unsafe extern "system" fn on_win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    event_thread: u32,
    event_time: u32,
) {
    RECORDER.with(|r| {
        let mut state = r.borrow_mut();
        let Some(state) = state.as_mut() else { return };
        let name = match event {
            EVENT_SYSTEM_FOREGROUND => "前面",
            EVENT_SYSTEM_MENUSTART => "メニューの開始",
            EVENT_SYSTEM_MENUEND => "メニューの終わり",
            EVENT_SYSTEM_MENUPOPUPSTART => "ポップアップの表示",
            EVENT_SYSTEM_MENUPOPUPEND => "ポップアップの終わり",
            _ => return,
        };
        if event != EVENT_SYSTEM_FOREGROUND && event_thread != state.menu_thread {
            return;
        }
        let first = *state.first_event_time.get_or_insert(event_time);
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        let arrived = state.started.elapsed().as_millis();
        state.log.lock().unwrap().push(RecordedEvent {
            text: format!(
                "+{}ms（届いたのは +{arrived}ms）{name}: pid {pid} {}",
                event_time.wrapping_sub(first),
                process_name(pid)
            ),
            foreground_pid: (event == EVENT_SYSTEM_FOREGROUND).then_some(pid),
            menu_end: event == EVENT_SYSTEM_MENUEND,
        });
    });
}

/// テストのメニューを開き、表示されて自前描画の項目を `items` 個以上測り・描いたことを確かめる（hotkey・tray の
/// メニューのテスト用）。`show` はメニューを出す依頼。メニューが開けなかったときでも、その試みの間に前面がこの
/// プロセス以外へ移っていて（`recorder` の記録）、メニューのウィンドウが無くなっていれば、ほかのアプリが前面を
/// 取ったことによる競争として、出し直す（試みは最大3回）。それ以外の失敗と、3回とも開けなかったときは、状況と
/// 記録を添えて失敗にする。戻り値は試みの回数。
///
/// 出し直すのはメニューを開くところまで。開いた後にほかのアプリが前面を取ってメニューが閉じた場合は出し直さ
/// ないので、その後の「閉じた」の確かめが、保留の処理を通らずに通ることがある。
pub(crate) fn open_test_menu(show: impl Fn(), menu_thread: u32, recorder: &MenuEventRecorder, items: usize) -> u32 {
    const ATTEMPTS: u32 = 3;
    for attempt in 1..=ATTEMPTS {
        let mark = recorder.mark();
        let (measured, drawn) = test_support::counts();
        show();
        // 表示されるのを待つ。メニューが一瞬で閉じると表示中のウィンドウを見つけられないので、記録にメニューの
        // 終わりが現れたら、その時点で待つのをやめる
        let saw_visible = Cell::new(false);
        poll_menu_window(Duration::from_secs(3), || {
            if menu_windows(menu_thread).iter().any(|&(_, visible)| visible) {
                saw_visible.set(true);
                return true;
            }
            recorder.menu_ended_since(mark)
        });
        let shown = saw_visible.get();
        let (measured_after, drawn_after) = if shown {
            // メニューのウィンドウが無くなったら、もう描かれないので待つのをやめる（前面を取られて閉じたときに、
            // 3秒待ち切らずに出し直せる）
            test_support::wait_for_counts(measured + items, drawn + items, Duration::from_secs(3), || {
                menu_windows(menu_thread).is_empty()
            })
        } else {
            (measured, drawn)
        };
        let still_open = menu_windows(menu_thread).iter().any(|&(_, visible)| visible);
        let opened = shown && measured_after >= measured + items && drawn_after >= drawn + items && still_open;
        if opened {
            return attempt;
        }
        // メニューのウィンドウが消えきるのを待ってから記録を見る。前面の切り替えの通知は少し遅れて届くので、
        // 記録に現れるまで少し待つ
        let gone = wait_for_menu_window_gone(menu_thread, Duration::from_secs(3));
        if gone && attempt < ATTEMPTS {
            let deadline = Instant::now() + Duration::from_millis(500);
            let mut taken_by = recorder.foreground_lost_since(mark);
            while taken_by.is_none() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20));
                taken_by = recorder.foreground_lost_since(mark);
            }
            if let Some(taken_by) = taken_by {
                let note = format!("再試行: {attempt}回目は前面が {taken_by} へ移り、メニューが開けなかった");
                eprintln!("{note}");
                recorder.note(&note);
                continue;
            }
        }
        assert!(
            shown,
            "メニューが表示されなかった（デスクトップが使えない環境では検証できない）: {}",
            recorder.situation()
        );
        assert!(
            measured_after >= measured + items,
            "項目を測っていない: {measured} → {measured_after}（{}）",
            recorder.situation()
        );
        assert!(
            drawn_after >= drawn + items,
            "項目を描いていない: {drawn} → {drawn_after}（{}）",
            recorder.situation()
        );
        panic!("メニューが開いた後すぐに閉じた: {}", recorder.situation());
    }
    unreachable!("試みの回数の上限で必ず戻るか失敗する")
}

/// プロセスの exe の名前（読めなければ「不明」）。
fn process_name(pid: u32) -> String {
    if pid == 0 {
        return "不明".to_string();
    }
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return "不明".to_string();
        };
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let name = match QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len) {
            Ok(()) => {
                let path = String::from_utf16_lossy(&buffer[..len as usize]);
                path.rsplit('\\').next().unwrap_or(&path).to_string()
            }
            Err(_) => "不明".to_string(),
        };
        let _ = CloseHandle(process);
        name
    }
}

/// `value` を別のスレッドで破棄し、`timeout` までに終わったかを返す（破棄がスレッドの終わりを待つ型で、固まった場合を
/// 検出する）。終わったら、そのスレッドも終わるのを待つ。時間切れ・破棄の中のパニックなら false で、スレッドは待たない。
///
/// # Safety
/// `value` は、別のスレッドで破棄してよいものであること（`Send` でないのが、ハンドルとして持つだけの `HWND` のためである
/// `Hotkeys`・`Tray` など）。
pub(crate) unsafe fn drops_within<T: 'static>(value: T, timeout: Duration) -> bool {
    struct SendToDrop<T>(T);
    unsafe impl<T> Send for SendToDrop<T> {}
    impl<T> SendToDrop<T> {
        fn into_inner(self) -> T {
            self.0
        }
    }

    let wrapped = SendToDrop(value);
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let dropper = thread::spawn(move || {
        drop(wrapped.into_inner());
        let _ = done_tx.send(());
    });
    let dropped = done_rx.recv_timeout(timeout).is_ok();
    if dropped {
        dropper.join().unwrap();
    }
    dropped
}
