//! UI スレッド（自分のウィンドウとメッセージループを持つスレッド。ホットキー・トレイ・クリップボードの監視）の
//! 起動と止め方。
//!
//! 起動（`spawn_window_thread`）は、新しいスレッドでウィンドウを作り、作れたかが分かるまで待つ。
//!
//! 止める側（メインスレッド。ビューアのウィンドウの所有者）が `join` でただ待つと、止めようとしている
//! スレッドがメインスレッドのウィンドウへメッセージを送った（`SendMessage` の類）ときに、互いに待って
//! 止まる（ホットキースレッドの前面化は、前面のスレッドへ
//! `AttachThreadInput` して `SetForegroundWindow` を呼ぶので、ビューアが前面ならメインスレッドへ
//! 活性化のメッセージが送られる）。ここでは、送られたメッセージに応じながら、スレッドが終わるまで
//! 待つ。

use std::os::windows::io::AsRawHandle;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::core::{Error as WinError, Result as WinResult};
use windows::Win32::Foundation::{GetLastError, E_FAIL, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MsgWaitForMultipleObjects, PeekMessageW, PostMessageW, TranslateMessage, MSG,
    PM_NOREMOVE, QS_SENDMESSAGE,
};

/// 止める依頼を投げ直す間隔。
pub(crate) const REPOST_INTERVAL: Duration = Duration::from_millis(500);

/// HWND をスレッドの間で受け渡すための包み。HWND はハンドル（不透明な識別子）で、参照外しはしないので、
/// スレッドの間でやり取りしても安全。windows crate の HWND は `*mut c_void` を包むだけで、自動では Send に
/// ならないため、明示的に許可する。
pub(crate) struct SendHwnd(pub(crate) HWND);
unsafe impl Send for SendHwnd {}

/// 新しいスレッドで `create` を呼んでウィンドウを作り、作れたらそのスレッドでメッセージループ
/// （`run_message_loop`）を回す。作れたかが分かるまで待ち、ウィンドウ・`create` が返した値・スレッドを返す。
///
/// `create` の失敗はそのまま返す（そのスレッドはすぐ終わる）。`create` が値を返す前にパニックしたら `E_FAIL`。
/// どちらの場合も、スレッドは join しない。
pub(crate) fn spawn_window_thread<T: Send + 'static>(
    create: impl FnOnce() -> WinResult<(HWND, T)> + Send + 'static,
) -> WinResult<(HWND, T, JoinHandle<()>)> {
    let (created_tx, created_rx) = mpsc::channel::<WinResult<(SendHwnd, T)>>();
    let thread = thread::spawn(move || match create() {
        Ok((hwnd, value)) => {
            let _ = created_tx.send(Ok((SendHwnd(hwnd), value)));
            run_message_loop();
        }
        Err(e) => {
            let _ = created_tx.send(Err(e));
        }
    });
    let (hwnd, value) = created_rx.recv().map_err(|_| WinError::from_hresult(E_FAIL))??;
    Ok((hwnd.0, value, thread))
}

/// このスレッドのメッセージループ。`GetMessageW` が `WM_QUIT`（0）かエラー（-1）を返したら抜ける。
pub(crate) fn run_message_loop() {
    let mut msg = MSG::default();
    loop {
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// `hwnd` へ `shutdown_msg` を投げ、`thread` が終わるまで待って join する（上限なし）。
///
/// 待つ間、このスレッドのウィンドウへ送られたメッセージとシステムの内部の事象は処理する
/// （`PeekMessage(PM_NOREMOVE)`。投稿されたメッセージは取り除かず、配送もしない。Microsoft Learn の
/// PeekMessageW・MsgWaitForMultipleObjects）。ビューアのウィンドウは呼ぶ前に後片付け中にしておく
/// （`viewer::begin_teardown`。送られたメッセージでアプリの処理を呼ばない）。
///
/// `repost_interval` ごとに `shutdown_msg` を投げ直す。止めようとしているスレッドがメニューの
/// モーダルループの中なら、そのたびに `EndMenu` をやり直すことになる（できれば、の扱い。`EndMenu` の
/// 失敗からの回復は保証しない）。投げ直しの失敗（ウィンドウがもう無い）は無視して待ち続ける。
///
/// 待つ処理そのものが失敗したら（`WAIT_FAILED`）、ログを書いて `join` で待つ。この経路では送られた
/// メッセージに応じられないので、待たれるスレッドがこのスレッドのウィンドウへ `SendMessage` すると、互いに待って
/// 止まる（失敗のときだけの縮退）。
pub(crate) fn stop_ui_thread(hwnd: HWND, shutdown_msg: u32, thread: JoinHandle<()>, repost_interval: Duration) {
    let post = || unsafe {
        let _ = PostMessageW(Some(hwnd), shutdown_msg, WPARAM(0), LPARAM(0));
    };
    post();
    join_answering_sent_messages(thread, repost_interval, post);
}

/// `thread` が終わるまで、このスレッドのウィンドウへ送られたメッセージに応じながら待って join する（上限なし）。
/// `interval` ごとに `on_interval` を呼ぶ。ウィンドウを持たないスレッド（監視のワーカー）の終わりを待つときも使う: 待たれる
/// スレッドが、待つ側のウィンドウ（ビューア）のタイトルを `GetWindowText` で読むと、自分のプロセスのウィンドウなので `WM_GETTEXT` が
/// 送られる（Microsoft Learn の GetWindowTextW）。ただ join で待つと互いに待って止まる。応じ方と縮退は
/// `stop_ui_thread` と同じ。
pub(crate) fn join_answering_sent_messages(thread: JoinHandle<()>, interval: Duration, mut on_interval: impl FnMut()) {
    let handle = HANDLE(thread.as_raw_handle());
    let wait_ms = u32::try_from(interval.as_millis()).unwrap_or(u32::MAX);
    loop {
        let result = unsafe { MsgWaitForMultipleObjects(Some(&[handle]), false, wait_ms, QS_SENDMESSAGE) };
        if result == WAIT_OBJECT_0 {
            break;
        } else if result.0 == WAIT_OBJECT_0.0 + 1 {
            // 送られたメッセージ・システムの事象。1回処理して待ち直す（確かめた後の入力は「古い」扱いに
            // なり、新しい入力が来るまで待ちは起きない）
            let mut msg = MSG::default();
            unsafe {
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            }
        } else if result == WAIT_TIMEOUT {
            on_interval();
        } else {
            let error = unsafe { GetLastError() };
            eprintln!(
                "スレッドの終わりを待てませんでした（{result:?}、{error:?}）。送られたメッセージに応じずに待ちます"
            );
            break;
        }
    }
    let _ = thread.join();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::sync::Arc;
    use std::time::Instant;
    use windows::core::w;
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostQuitMessage,
        RegisterClassW, SendMessageW, HWND_MESSAGE, PM_REMOVE, WINDOW_EX_STYLE, WM_APP, WM_USER, WNDCLASSW,
        WS_OVERLAPPED,
    };

    const WM_TEST_SHUTDOWN: u32 = WM_USER + 50;
    const WM_TEST_PING: u32 = WM_APP + 50;
    const WM_TEST_POSTED: u32 = WM_APP + 51;

    thread_local! {
        /// このスレッドのウィンドウが受けた WM_TEST_PING・WM_TEST_POSTED の数
        static PINGS: Cell<usize> = const { Cell::new(0) };
        static POSTED: Cell<usize> = const { Cell::new(0) };
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_TEST_PING => {
                PINGS.with(|p| p.set(p.get() + 1));
                LRESULT(1)
            }
            WM_TEST_POSTED => {
                POSTED.with(|p| p.set(p.get() + 1));
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn register() {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: unsafe { GetModuleHandleW(None) }.unwrap().into(),
            lpszClassName: w!("CLCLR_UiThreadTest"),
            ..Default::default()
        };
        unsafe { RegisterClassW(&wc) };
    }

    /// このスレッドのウィンドウ（メッセージ専用）。
    fn own_window() -> HWND {
        register();
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("CLCLR_UiThreadTest"),
                None,
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
            .unwrap()
        }
    }

    struct SendHwnd(isize);
    unsafe impl Send for SendHwnd {}

    /// 止める依頼（WM_TEST_SHUTDOWN）を受けたら `on_shutdown` を行い、`quit_after` 回目で抜ける UI スレッド。
    /// ウィンドウと、受けた止める依頼の数を返す。
    fn spawn_ui(
        quit_after: usize,
        on_shutdown: impl Fn(usize) + Send + 'static,
    ) -> (HWND, JoinHandle<()>, Arc<AtomicUsize>) {
        let (tx, rx) = mpsc::channel();
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        let thread = std::thread::spawn(move || {
            let hwnd = own_window();
            tx.send(SendHwnd(hwnd.0 as isize)).unwrap();
            let mut msg = MSG::default();
            while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
                if msg.message == WM_TEST_SHUTDOWN {
                    let n = seen.fetch_add(1, Ordering::SeqCst) + 1;
                    on_shutdown(n);
                    if n >= quit_after {
                        unsafe {
                            let _ = DestroyWindow(hwnd);
                            PostQuitMessage(0);
                        }
                    }
                    continue;
                }
                unsafe { DispatchMessageW(&msg) };
            }
        });
        let hwnd = HWND(rx.recv().unwrap().0 as *mut _);
        (hwnd, thread, count)
    }

    /// 止める依頼を受けたらすぐ終わるスレッドは、そのまま止まる。
    #[test]
    fn stops_thread_that_quits_on_request() {
        let _gui = crate::tray::lock_gui_resource_tests();
        let (hwnd, thread, count) = spawn_ui(1, |_| {});
        stop_ui_thread(hwnd, WM_TEST_SHUTDOWN, thread, Duration::from_millis(500));
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    /// 止める依頼を受けたスレッドが、終わる前に止める側のウィンドウへ `SendMessage` しても、止める側がそれに
    /// 応じるので止まらない（ただ join で待つと、互いに待って止まる）。止める側のウィンドウへ
    /// 投稿されたメッセージは、待つ間は配送されずに列に残る。止まったことを検出する別のスレッドで、止まったときに
    /// テストを失敗させる。
    #[test]
    fn answers_sent_messages_while_waiting_and_leaves_posted_ones() {
        let _gui = crate::tray::lock_gui_resource_tests();
        PINGS.with(|p| p.set(0));
        POSTED.with(|p| p.set(0));
        let waiter = own_window();
        let waiter_raw = waiter.0 as isize;
        unsafe {
            let _ = PostMessageW(Some(waiter), WM_TEST_POSTED, WPARAM(0), LPARAM(0));
        }
        let (hwnd, thread, _count) = spawn_ui(1, move |_| unsafe {
            SendMessageW(HWND(waiter_raw as *mut _), WM_TEST_PING, None, None);
        });
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let watchdog = std::thread::spawn(move || done_rx.recv_timeout(Duration::from_secs(10)).is_ok());
        let started = Instant::now();
        stop_ui_thread(hwnd, WM_TEST_SHUTDOWN, thread, Duration::from_millis(500));
        let _ = done_tx.send(());
        assert!(watchdog.join().unwrap(), "止める側が送られたメッセージに応じず、互いに待った");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(PINGS.with(Cell::get), 1, "送られたメッセージに応じていない");
        assert_eq!(POSTED.with(Cell::get), 0, "待つ間に投稿されたメッセージを配送した");
        // 列に残っている
        let mut msg = MSG::default();
        let left = unsafe { PeekMessageW(&mut msg, Some(waiter), WM_TEST_POSTED, WM_TEST_POSTED, PM_REMOVE) };
        assert!(left.as_bool(), "投稿されたメッセージが列から消えた");
        unsafe {
            let _ = DestroyWindow(waiter);
        }
    }

    /// すぐには終わらないスレッドへは、止める依頼を投げ直し、終わったら戻る。
    #[test]
    fn reposts_shutdown_until_thread_ends() {
        let _gui = crate::tray::lock_gui_resource_tests();
        let (hwnd, thread, count) = spawn_ui(3, |_| {});
        let started = Instant::now();
        stop_ui_thread(hwnd, WM_TEST_SHUTDOWN, thread, Duration::from_millis(100));
        assert_eq!(count.load(Ordering::SeqCst), 3, "投げ直していない");
        assert!(started.elapsed() >= Duration::from_millis(150));
    }
}
