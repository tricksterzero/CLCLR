//! ビューアへの通知: 通知の型（操作の失敗・データのチェックの結果・権限の警告）と、閉じられる通知先（`FailureSink`）。
//! メインスレッドは起床のときに取り出して、設定に従って知らせる（`app.rs`）。
//!
//! 操作スレッド（`actions.rs`）のほか、操作スレッドを通らない出どころもここに置く。操作スレッドを作れなかったときも動く:
//! - `CaptureReporter`: 監視からの取り込みの失敗（監視のワーカーのスレッドから）
//! - `spawn_folder_check`: 起動時の保存先のフォルダの権限の確認（専用のスレッドから）

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use crate::clipboard::TooLarge;
use crate::datacheck::{CleanResult, DataReport};
use crate::folder_security::FolderReport;
use crate::ops::OpError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    Send,
    Transform,
    OpenImage,
    OpenImageLocation,
    Pin,
    MovePinned,
    ReorderPinned,
    CreateFolder,
    RenameFolder,
    RenamePinned,
    Delete,
    ClearHistory,
    ClearClipboard,
    /// 設定の反映（保存した設定の一部をその場で反映できなかった）。操作の失敗の設定
    /// （`notify_action_errors`）に関係なく知らせる
    ApplySettings,
    /// 項目は消したが、履歴のファイル（history.toml）を書き直せなかった（削除・クリア・切り詰めの
    /// `OpError::IndexNotSaved`）。異常終了すると次の起動で項目が戻るので、操作の失敗の設定に関係なく知らせる
    SaveHistory,
    /// データのチェック・その削除（利用者が自分で頼んだ操作なので、失敗は設定に関係なく知らせる）
    CheckData,
    CleanData,
    /// 監視からの取り込みの失敗（`CaptureReporter`）。利用者の操作ではなく、知らせないと誰も気づけないので、
    /// 設定に関係なく知らせ、ビューアを隠していれば出す
    Capture,
    /// 監視からの取り込みのパニック（監視は止めてある。`CaptureReporter`）。`Capture` と同じく知らせる
    CapturePanic,
    /// 監視から取り込んだ項目は履歴に入ったが、履歴のファイル（history.toml）を書けなかった（`CaptureReporter`。
    /// `OpError::CapturedIndexNotSaved`）。`Capture` と同じく知らせる
    CaptureIndex,
}

impl ActionKind {
    /// 操作の失敗の設定（`notify_action_errors`）に関係なく知らせるか。
    pub fn always_notified(self) -> bool {
        matches!(
            self,
            Self::ApplySettings
                | Self::SaveHistory
                | Self::CheckData
                | Self::CleanData
                | Self::Capture
                | Self::CapturePanic
                | Self::CaptureIndex
        )
    }

    /// 監視からの取り込みの通知か（ビューアを隠していれば出す。`App::reveal_for_warnings`）。
    pub fn is_capture(self) -> bool {
        matches!(self, Self::Capture | Self::CapturePanic | Self::CaptureIndex)
    }

    /// 失敗の通知の見出し（「{見出し}: {理由}」の前半。「{操作の名前}に失敗しました」の形にしないのは、
    /// 操作の名前をつなぐと「クリップボードへ送るに失敗しました」のような文になるため）。
    fn failure_headline(self) -> &'static str {
        match self {
            Self::Send => "クリップボードへ送れませんでした",
            Self::Transform => "テキストを変換できませんでした",
            Self::OpenImage => "画像を開けませんでした",
            Self::OpenImageLocation => "画像を書き出してフォルダで表示できませんでした",
            Self::Pin => "ピン留めに追加できませんでした",
            Self::MovePinned => "移動できませんでした",
            Self::ReorderPinned => "並べ替えられませんでした",
            Self::CreateFolder => "フォルダを作成できませんでした",
            Self::RenameFolder | Self::RenamePinned => "名前を変更できませんでした",
            Self::Delete => "削除できませんでした",
            Self::ClearHistory => "履歴をクリアできませんでした",
            Self::ClearClipboard => "クリップボードをクリアできませんでした",
            Self::ApplySettings => "設定の一部を反映できませんでした",
            Self::SaveHistory => "履歴のファイルを保存できませんでした",
            Self::CheckData => "データをチェックできませんでした",
            Self::CleanData => "データを削除できませんでした",
            Self::Capture => "クリップボードの内容を履歴に取り込めませんでした",
            Self::CapturePanic => "クリップボードの取り込み中に予期しないエラーが発生しました",
            Self::CaptureIndex => "取り込んだ項目を履歴のファイルに保存できませんでした",
        }
    }
}

/// 操作スレッドからビューアへの通知（失敗と、データのチェックの結果）。届いた順に1つのキューに並べ、その順に
/// 出す。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Failure(ActionFailure),
    CheckReport(DataReport),
    CleanResult(CleanResult),
    /// 起動時の保存先のフォルダの権限の確認で、安全と確かめられなかった（`spawn_folder_check`）
    FolderReport(FolderReport),
}

impl fmt::Display for Notice {
    /// ログに書く文（出せなかったとき）。
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failure(failure) => write!(f, "{failure}"),
            Self::CheckReport(r) => write!(
                f,
                "データのチェックの結果: 参照されないファイル {} 件、データが欠けた項目 {} 件、一時ファイル {} 件、対象外 {} 件",
                r.orphans.len(),
                r.missing.len(),
                r.temps.len(),
                r.ignored.len()
            ),
            Self::CleanResult(r) => write!(
                f,
                "データの削除の結果: ファイル {} 件（{} バイト）、項目 {} 件、消せなかったもの {} 件{}",
                r.files_removed,
                r.bytes_removed,
                r.items_removed,
                r.failures.len(),
                if r.interrupted { "、途中でやめた" } else { "" }
            ),
            Self::FolderReport(r) => write!(f, "{r}"),
        }
    }
}

/// 操作の失敗（メインスレッドが設定に従って知らせる）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionFailure {
    pub kind: ActionKind,
    pub message: String,
}

impl fmt::Display for ActionFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.failure_headline(), self.message)
    }
}

/// 失敗の通知先。操作スレッド・Shell スレッドが積み、メインスレッドが取り出す。閉じた後
/// （終了の要求の後）に届いた失敗はログに書くだけで、ビューアを起こさない。
///
/// 積むことと起床の投稿（`notify`）を、閉じることと同じロックの中で行う。閉じるのはビューアのウィンドウを
/// 破棄する前なので、破棄したウィンドウへ起床を投稿しない。ロックの区間は短く、Shell の呼び出しや
/// 通知の表示の間は持たない。
#[derive(Clone)]
pub struct FailureSink {
    state: Arc<Mutex<SinkState>>,
    notify: Arc<dyn Fn() + Send + Sync>,
}

struct SinkState {
    open: bool,
    queue: Vec<Notice>,
}

impl FailureSink {
    pub fn new(notify: impl Fn() + Send + Sync + 'static) -> Self {
        Self { state: Arc::new(Mutex::new(SinkState { open: true, queue: Vec::new() })), notify: Arc::new(notify) }
    }

    /// 状態のロックを取る（ほかのスレッドのパニックで poison していても取る）。
    fn state(&self) -> MutexGuard<'_, SinkState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn report(&self, failure: ActionFailure) {
        self.post(Notice::Failure(failure));
    }

    /// 通知を積んでビューアを起こす（閉じた後はログに書くだけ）。
    pub fn post(&self, notice: Notice) {
        let mut state = self.state();
        if state.open {
            state.queue.push(notice);
            (self.notify)();
        } else {
            eprintln!("{notice}");
        }
    }

    /// 積まれた通知を届いた順に取り出す（メインスレッドの起床で呼ぶ）。
    pub fn drain(&self) -> Vec<Notice> {
        std::mem::take(&mut self.state().queue)
    }

    /// ビューアを起こすだけ（ピン留め・削除が成功したとき、一覧を作り直させる）。閉じた後は
    /// 何もしない（破棄したウィンドウへ起床を投稿しない。`report` と同じロックの中で判定する）。
    pub fn wake(&self) {
        let state = self.state();
        if state.open {
            (self.notify)();
        }
    }

    /// 閉じる。まだ取り出されていない通知を返す（呼び出し側がログに書く）。
    pub fn close(&self) -> Vec<Notice> {
        let mut state = self.state();
        state.open = false;
        std::mem::take(&mut state.queue)
    }
}

/// 監視からの取り込みの失敗を知らせる（監視のワーカーのスレッドから呼ぶ。`main` が監視へ渡す）。release の
/// ビルドには標準エラーの出力先が無いので、ログに書くだけでは誰も気づけない。
///
/// - パニック（`panicked`）: 毎回知らせる。監視はワーカーが止めてあるので、利用者が戻すまで繰り返さない
/// - 合計の上限を超えたコピー（`too_large`）: 毎回知らせる（利用者がコピーした直後のことで、そのたびに取り込まれ
///   なかったと分かる必要がある）
/// - `Core::capture` の失敗（`failed`）: 種類（`OpError::Poisoned`、取り込んだが履歴のファイルを書けなかった
///   `OpError::CapturedIndexNotSaved`、それ以外）ごとに、1回の起動で最初の1回だけ知らせ、2回目からはログに書くだけ
///   （ディスクが満杯などでコピーのたびに失敗しても、通知を積み続けない）。終了処理の後の締め切り
///   （`OpError::Closing`）は失敗ではないので知らせない
pub struct CaptureReporter {
    sink: FailureSink,
    poisoned_sent: AtomicBool,
    index_sent: AtomicBool,
    failed_sent: AtomicBool,
}

impl CaptureReporter {
    pub fn new(sink: FailureSink) -> Self {
        Self {
            sink,
            poisoned_sent: AtomicBool::new(false),
            index_sent: AtomicBool::new(false),
            failed_sent: AtomicBool::new(false),
        }
    }

    /// 取り込みがパニックし、監視を止めた（`stopped` は止めた結果）。
    pub fn panicked(&self, stopped: &windows::core::Result<()>) {
        let log = crate::storage::base_dir().join("panic.log");
        self.sink
            .report(ActionFailure { kind: ActionKind::CapturePanic, message: capture_panic_message(stopped, &log) });
    }

    /// 取り込む形式の大きさの合計が上限を超えたので、何も取り込まなかった。
    pub fn too_large(&self, too_large: TooLarge) {
        self.sink.report(ActionFailure { kind: ActionKind::Capture, message: too_large_message(too_large) });
    }

    pub fn failed(&self, error: &OpError) {
        let (sent, failure) = match error {
            OpError::Closing => return,
            OpError::Poisoned => {
                (&self.poisoned_sent, ActionFailure { kind: ActionKind::Capture, message: error.to_string() })
            }
            OpError::CapturedIndexNotSaved(e) => (
                &self.index_sent,
                ActionFailure {
                    kind: ActionKind::CaptureIndex,
                    message: format!("項目は履歴に入っています。後で保存し直します（{e}）"),
                },
            ),
            _ => (&self.failed_sent, ActionFailure { kind: ActionKind::Capture, message: error.to_string() }),
        };
        if sent.swap(true, Ordering::SeqCst) {
            eprintln!("{failure}");
        } else {
            self.sink.report(failure);
        }
    }
}

/// 合計の上限を超えたコピーの通知の本文（見出しの後ろ）。
fn too_large_message(TooLarge { total, limit }: TooLarge) -> String {
    use crate::native::model::readable_bytes;
    format!(
        "コピーした内容の大きさの合計（{}、{total} バイト）が上限（{}）を超えたため、取り込みませんでした。\n\
         上限は、設定画面の「形式フィルタ」の「コピーの合計の上限」で変更できます。",
        readable_bytes(total),
        readable_bytes(limit)
    )
}

/// 取り込みのパニックの通知の本文（見出しの後ろ）。
fn capture_panic_message(stopped: &windows::core::Result<()>, log: &Path) -> String {
    let watch = match stopped {
        Ok(()) => "クリップボードの監視を停止しました。トレイのメニューか設定画面の「OK」でオンに戻せます（次の起動では設定どおりに監視します）。"
            .to_string(),
        Err(e) => format!("クリップボードの監視を停止できませんでした（{e}）。"),
    };
    format!("{watch}\n詳しい記録: {}", log.display())
}

/// 保存先のフォルダ（`exe` のフォルダ）の権限を確かめるスレッドを起こす（起動時）。安全と確かめられなければ
/// `Notice::FolderReport` を積んでビューアを起こす。exe の場所が分からない・スレッドを作れないときも、確かめられない
/// こととして知らせる。読むだけ（何も変えない）なので、受け付けには登録せず、join もしない（`blobs` の全部を見るので、
/// 操作スレッドに載せると送るなどの操作を待たせる）。
pub fn spawn_folder_check(sink: FailureSink, exe: std::io::Result<PathBuf>) {
    use crate::folder_security::Unverified;
    let unverified = |dir: PathBuf, error: String| {
        Notice::FolderReport(FolderReport {
            unverified: vec![Unverified::Unreadable { path: dir.clone(), error }],
            dir,
            ..FolderReport::default()
        })
    };
    let (dir, exe_name) = match exe.as_ref().map(|exe| (exe.parent(), exe.file_name())) {
        Ok((Some(dir), Some(name))) => (dir.to_path_buf(), name.to_os_string()),
        Ok(_) => {
            sink.post(unverified(PathBuf::new(), "CLCLR.exe の場所が分かりません".to_string()));
            return;
        }
        Err(e) => {
            sink.post(unverified(PathBuf::new(), format!("CLCLR.exe の場所が分かりません（{e}）")));
            return;
        }
    };
    let thread_sink = sink.clone();
    let thread_dir = dir.clone();
    let spawned = thread::Builder::new().name("clclr-folder-check".to_string()).spawn(move || {
        let report = crate::folder_security::check(&thread_dir, &exe_name);
        if !report.is_clean() {
            thread_sink.post(Notice::FolderReport(report));
        }
    });
    if let Err(e) = spawned {
        sink.post(unverified(dir, format!("確認用のスレッドを作成できません（{e}）")));
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::{ActionFailure, Notice};

    /// 通知がすべて失敗であることを確かめて、失敗を届いた順に取り出す（ほかの通知があれば panic する）。
    pub(crate) fn failures_of(notices: impl IntoIterator<Item = Notice>) -> Vec<ActionFailure> {
        notices
            .into_iter()
            .map(|n| match n {
                Notice::Failure(f) => f,
                other => panic!("失敗ではない通知: {other:?}"),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::failures_of;
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    /// 監視からの取り込みの失敗: 締め切りは知らせず、`Poisoned` とそれ以外は種類ごとに最初の1回だけ知らせる。
    /// パニックは毎回知らせ、監視を止めた結果と記録の場所を書く。合計の上限を超えたコピーは毎回知らせ、大きさと
    /// 上限と変える場所を書く。
    #[test]
    fn capture_reporter_notifies_each_kind_once_and_every_panic() {
        let sink = FailureSink::new(|| {});
        let reporter = CaptureReporter::new(sink.clone());
        reporter.failed(&OpError::Closing);
        reporter.failed(&OpError::Poisoned);
        reporter.failed(&OpError::NotFound);
        reporter.failed(&OpError::Poisoned);
        reporter.failed(&OpError::Empty);
        reporter.panicked(&Ok(()));
        reporter.panicked(&Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_ACCESSDENIED)));
        let too_large = TooLarge { total: 400 * 1024 * 1024, limit: 320 * 1024 * 1024 };
        reporter.too_large(too_large);
        reporter.too_large(too_large);
        let index =
            || OpError::CapturedIndexNotSaved(crate::storage::StorageError::Io(std::io::Error::other("書けない")));
        reporter.failed(&index());
        reporter.failed(&index());
        let failures = failures_of(sink.drain());
        let kinds: Vec<ActionKind> = failures.iter().map(|f| f.kind).collect();
        assert_eq!(
            kinds,
            [
                ActionKind::Capture,
                ActionKind::Capture,
                ActionKind::CapturePanic,
                ActionKind::CapturePanic,
                ActionKind::Capture,
                ActionKind::Capture,
                ActionKind::CaptureIndex
            ],
            "{failures:?}"
        );
        assert!(
            failures[6].message.contains("項目は履歴に入っています") && failures[6].message.contains("書けない"),
            "{}",
            failures[6].message
        );
        assert!(ActionKind::CaptureIndex.always_notified() && ActionKind::CaptureIndex.is_capture());
        assert_eq!(failures[4], failures[5], "上限を超えたコピーは毎回知らせる");
        let message = &failures[4].message;
        assert!(
            message.contains("400.0 MB、419430400 バイト")
                && message.contains("上限（320.0 MB）")
                && message.contains("「コピーの合計の上限」"),
            "{message}"
        );
        assert_eq!(failures[0].message, OpError::Poisoned.to_string());
        assert_eq!(failures[1].message, OpError::NotFound.to_string());
        let log = crate::storage::base_dir().join("panic.log").display().to_string();
        assert!(
            failures[2].message.contains("監視を停止しました") && failures[2].message.contains(&log),
            "{}",
            failures[2].message
        );
        assert!(
            failures[3].message.contains("監視を停止できませんでした") && failures[3].message.contains(&log),
            "{}",
            failures[3].message
        );
        assert!([ActionKind::Capture, ActionKind::CapturePanic].iter().all(|k| k.always_notified() && k.is_capture()));
    }

    /// 保存先のフォルダの権限の確認: exe の場所が分からないときも、確かめられないこととして知らせる（黙って
    /// 確かめずに終わらない）。
    #[test]
    fn folder_check_reports_unknown_exe_location() {
        use crate::folder_security::Unverified;
        let sink = FailureSink::new(|| {});
        spawn_folder_check(sink.clone(), Err(std::io::Error::other("テスト")));
        spawn_folder_check(sink.clone(), Ok(PathBuf::from(r"C:\")));
        let notices = sink.drain();
        assert_eq!(notices.len(), 2, "{notices:?}");
        for notice in notices {
            let Notice::FolderReport(report) = notice else { panic!("{notice:?}") };
            assert!(!report.is_clean());
            assert!(
                matches!(&report.unverified[..], [Unverified::Unreadable { error, .. }] if error.starts_with("CLCLR.exe の場所が分かりません")),
                "{report:?}"
            );
        }
    }

    #[test]
    fn sink_after_close_logs_instead_of_waking() {
        let wakes = Arc::new(Mutex::new(0));
        let sink = {
            let wakes = Arc::clone(&wakes);
            FailureSink::new(move || *wakes.lock().unwrap() += 1)
        };
        let failure = ActionFailure { kind: ActionKind::Send, message: "x".to_string() };
        sink.report(failure.clone());
        assert_eq!(*wakes.lock().unwrap(), 1);
        assert_eq!(sink.close(), vec![Notice::Failure(failure.clone())], "取り出されていない失敗を返していない");
        sink.report(failure);
        assert_eq!(*wakes.lock().unwrap(), 1, "閉じた後に起こした");
        assert!(sink.drain().is_empty());
    }

    /// 起床の投稿の途中で閉じようとしても、閉じるのは投稿が終わるまで待ち、積まれた失敗は
    /// 閉じるときに返る（取りこぼさない）。閉じた後は投稿しない。
    #[test]
    fn sink_close_waits_for_wake_in_progress() {
        let (entered_tx, entered) = mpsc::channel();
        let (release, release_rx) = mpsc::channel::<()>();
        let release_rx = Mutex::new(release_rx);
        let wakes = Arc::new(Mutex::new(0));
        let sink = {
            let wakes = Arc::clone(&wakes);
            FailureSink::new(move || {
                let _ = entered_tx.send(());
                let _ = release_rx.lock().unwrap().recv_timeout(Duration::from_secs(10));
                *wakes.lock().unwrap() += 1;
            })
        };
        let reporter = {
            let sink = sink.clone();
            thread::spawn(move || sink.report(ActionFailure { kind: ActionKind::OpenImage, message: "y".to_string() }))
        };
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        let closer = {
            let sink = sink.clone();
            thread::spawn(move || sink.close())
        };
        thread::sleep(Duration::from_millis(50));
        assert!(!closer.is_finished(), "投稿の途中で閉じた");
        release.send(()).unwrap();
        reporter.join().unwrap();
        assert_eq!(closer.join().unwrap().len(), 1);
        assert_eq!(*wakes.lock().unwrap(), 1);
    }
}
