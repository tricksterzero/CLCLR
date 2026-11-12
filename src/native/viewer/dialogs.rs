//! ビューアのダイアログ（確認・バージョン情報・データのチェックの結果・保存先のフォルダの権限の警告・名前の入力）と、
//! その本文の組み立て。

use super::*;

/// 確認ダイアログ（TaskDialog）の通知。表示中のダイアログのウィンドウを `WindowCtx::dialog` に置く
/// （`lpCallbackData` は `WindowCtx` を指す。ダイアログの表示中はウィンドウを破棄しないので有効）。開きかけの間に
/// 閉じる要求が来ていれば（`dialog_cancel`）、ウィンドウができた時点でキャンセルで閉じる。
pub(super) unsafe extern "system" fn confirm_callback(
    dialog: HWND,
    msg: TASKDIALOG_NOTIFICATIONS,
    _wparam: WPARAM,
    _lparam: LPARAM,
    data: isize,
) -> HRESULT {
    let ctx = unsafe { &*(data as *const WindowCtx) };
    match msg {
        TDN_CREATED => {
            ctx.dialog.set(dialog.0 as isize);
            ctx.dialog_opening.set(false);
            if ctx.dialog_cancel.replace(false) {
                unsafe {
                    SendMessageW(dialog, TDM_CLICK_BUTTON.0 as u32, Some(WPARAM(IDCANCEL.0 as usize)), Some(LPARAM(0)));
                }
            }
        }
        TDN_DESTROYED => ctx.dialog.set(0),
        _ => {}
    }
    S_OK
}

/// 確認ダイアログ・バージョン情報を開いてよいか（メニュー・ほかのダイアログの表示中、ツリーの名前の編集中は開かない。
/// 編集中に開くと、ダイアログの中で編集の後始末が進む）。
pub(super) fn can_open_dialog(ctx: &WindowCtx) -> bool {
    !ctx.menu_open.get() && !dialog_active(ctx) && ctx.edit.get() == EditState::None
}

/// TaskDialog を出す（`pfCallback`・`lpCallbackData` はここで入れる）。呼んでから `TDN_CREATED` までを開きかけとして
/// 追跡し（`dialog_opening`。その間の閉じる要求は `dialog_cancel` に残り、ウィンドウができたら閉じる）、閉じた後に追跡を解いて
/// 自分を起こす（表示中に保留した処理を行わせる）。
pub(super) fn run_task_dialog(hwnd: HWND, ctx: &WindowCtx, mut config: TASKDIALOGCONFIG, pressed: Option<&mut i32>) -> WinResult<()> {
    config.pfCallback = Some(confirm_callback);
    config.lpCallbackData = ctx as *const WindowCtx as isize;
    ctx.dialog_kind.set(DialogKind::Task);
    ctx.dialog_cancel.set(false);
    ctx.dialog_opening.set(true);
    let result = unsafe { TaskDialogIndirect(&config, pressed.map(|p| p as *mut i32), None, None) };
    ctx.dialog_opening.set(false);
    ctx.dialog_cancel.set(false);
    ctx.dialog.set(0);
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_APP_WAKE, WPARAM(0), LPARAM(0));
    }
    result
}

/// 履歴のクリアの確認（「削除」「キャンセル」。既定はキャンセル）。「削除」を
/// 選んだときだけ true。表示中に隠す・終了の要求が来たら `cancel_modal` がキャンセルで閉じる。
/// メニュー・ほかのダイアログの表示中は出さない（false）。
pub(super) fn confirm_clear_history(hwnd: HWND, ctx: &WindowCtx) -> bool {
    confirm_delete(hwnd, ctx, "履歴のクリア", "すべての履歴を削除します。よろしいですか？")
}

/// 削除の確認（「削除」「キャンセル」。既定はキャンセル）。「削除」を選んだときだけ true。表示中の
/// 扱いは `confirm_clear_history` と同じ（ツリーのフォルダの削除も使う）。
pub(super) fn confirm_delete(hwnd: HWND, ctx: &WindowCtx, title: &str, content: &str) -> bool {
    if !can_open_dialog(ctx) {
        return false;
    }
    let title = HSTRING::from(title);
    let content = HSTRING::from(content);
    let buttons = [TASKDIALOG_BUTTON { nButtonID: CONFIRM_DELETE, pszButtonText: w!("削除") }];
    let config = TASKDIALOGCONFIG {
        cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: hwnd,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
        dwCommonButtons: TDCBF_CANCEL_BUTTON,
        pszWindowTitle: PCWSTR(title.as_ptr()),
        Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: TD_WARNING_ICON },
        pszContent: PCWSTR(content.as_ptr()),
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        nDefaultButton: IDCANCEL.0,
        ..Default::default()
    };
    let mut pressed = 0i32;
    let result = run_task_dialog(hwnd, ctx, config, Some(&mut pressed));
    if let Err(e) = &result {
        eprintln!("{title}の確認を出せませんでした: {e}");
    }
    result.is_ok() && pressed == CONFIRM_DELETE
}

/// バージョン情報。「閉じる」・×・Esc で閉じる。
/// 表示中の扱い（`dialog` の追跡、隠す・終了の要求での `cancel_modal`）は確認ダイアログと同じ。
/// メニュー・ほかのダイアログの表示中は出さない。
pub(super) fn show_about(hwnd: HWND, ctx: &WindowCtx) {
    if !can_open_dialog(ctx) {
        return;
    }
    let name = HSTRING::from(crate::APP_DISPLAY_NAME);
    let content = HSTRING::from(about_content());
    let config = TASKDIALOGCONFIG {
        cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: hwnd,
        // アイコンは exe のリソースのアプリのアイコン（`res/app.rc` の ID 1）を、TaskDialog が DPI に合わせて読む
        hInstance: unsafe { GetModuleHandleW(None) }.map(Into::into).unwrap_or_default(),
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
        dwCommonButtons: TDCBF_CLOSE_BUTTON,
        pszWindowTitle: w!("バージョン情報"),
        Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: PCWSTR(1 as *const u16) },
        pszMainInstruction: PCWSTR(name.as_ptr()),
        pszContent: PCWSTR(content.as_ptr()),
        // 1行では TaskDialog の幅に入らず途中で折り返すので、区切りのよいところで2行に分ける（実機で確認）
        pszFooter: w!("アイコン: Material Symbols (Sharp)\nCopyright Google LLC (Apache License 2.0)"),
        ..Default::default()
    };
    let result = run_task_dialog(hwnd, ctx, config, None);
    if let Err(e) = &result {
        eprintln!("バージョン情報を出せませんでした: {e}");
    }
}

/// データのチェックの結果。見つかったものがあれば「削除」「キャンセル」（既定はキャンセル）で聞き、
/// 「削除」を選んだときだけ true。何も無ければ知らせるだけ。表示中の扱いは確認ダイアログと同じ（`dialog` の追跡、
/// 隠す・終了の要求での `cancel_modal`）。出せないとき（メニュー・ほかのダイアログの表示中など）は false。
pub fn show_data_report(hwnd: HWND, report: &DataReport) -> bool {
    let Some(ctx) = (unsafe { ctx_ref(hwnd) }) else {
        return false;
    };
    if !can_open_dialog(ctx) {
        eprintln!("データのチェックの結果を出せませんでした（ほかの表示中）");
        return false;
    }
    let (content, details) = data_report_text(report);
    let content = HSTRING::from(content);
    let details = HSTRING::from(details);
    let buttons = [TASKDIALOG_BUTTON { nButtonID: CONFIRM_DELETE, pszButtonText: w!("削除") }];
    let clean = report.is_clean();
    let config = TASKDIALOGCONFIG {
        cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: hwnd,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
        dwCommonButtons: if clean { TDCBF_CLOSE_BUTTON } else { TDCBF_CANCEL_BUTTON },
        pszWindowTitle: w!("データのチェック"),
        Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: if clean { TD_INFORMATION_ICON } else { TD_WARNING_ICON } },
        pszContent: PCWSTR(content.as_ptr()),
        pszExpandedInformation: if details.is_empty() { PCWSTR::null() } else { PCWSTR(details.as_ptr()) },
        cButtons: if clean { 0 } else { buttons.len() as u32 },
        pButtons: if clean { std::ptr::null() } else { buttons.as_ptr() },
        nDefaultButton: if clean { IDCLOSE.0 } else { IDCANCEL.0 },
        ..Default::default()
    };
    let mut pressed = 0i32;
    let result = run_task_dialog(hwnd, ctx, config, Some(&mut pressed));
    if let Err(e) = &result {
        eprintln!("データのチェックの結果を出せませんでした: {e}");
    }
    !clean && result.is_ok() && pressed == CONFIRM_DELETE
}

/// データの削除の結果。表示中の扱いは `show_data_report` と同じ。
pub fn show_clean_result(hwnd: HWND, result: &CleanResult) {
    let Some(ctx) = (unsafe { ctx_ref(hwnd) }) else {
        return;
    };
    if !can_open_dialog(ctx) {
        eprintln!("データの削除の結果を出せませんでした（ほかの表示中）");
        return;
    }
    let (content, details) = clean_result_text(result);
    let content = HSTRING::from(content);
    let details = HSTRING::from(details);
    let warn = result.interrupted || result.index_error.is_some() || !result.failures.is_empty();
    let config = TASKDIALOGCONFIG {
        cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: hwnd,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
        dwCommonButtons: TDCBF_CLOSE_BUTTON,
        pszWindowTitle: w!("データのチェック"),
        Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: if warn { TD_WARNING_ICON } else { TD_INFORMATION_ICON } },
        pszContent: PCWSTR(content.as_ptr()),
        pszExpandedInformation: if details.is_empty() { PCWSTR::null() } else { PCWSTR(details.as_ptr()) },
        ..Default::default()
    };
    if let Err(e) = run_task_dialog(hwnd, ctx, config, None) {
        eprintln!("データの削除の結果を出せませんでした: {e}");
    }
}

/// 保存先のフォルダの権限の警告で選ばれたこと。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderChoice {
    /// 「このまま使う」・×・Esc・隠す・終了の要求で閉じた（次の起動でまた確かめる）
    Continue,
    /// 「今後は確かめない」
    StopChecking,
    /// 出せなかった（メニュー・ほかのダイアログの表示中など。呼び出し側は後で出し直す）
    NotShown,
    /// TaskDialog を作れなかった（呼び出し側はメッセージボックスで代わりに知らせる。出し直すと繰り返すため）
    Failed,
}

/// 保存先のフォルダの権限の警告（起動時の確認で安全と確かめられなかったとき）。既定は「このまま使う」で、×・Esc・
/// 隠す・終了の要求（`cancel_modal`）で閉じたときも同じ。表示中の扱いは確認ダイアログと同じ（`dialog` の追跡）。
pub fn show_folder_report(hwnd: HWND, report: &FolderReport) -> FolderChoice {
    let Some(ctx) = (unsafe { ctx_ref(hwnd) }) else {
        return FolderChoice::NotShown;
    };
    if !can_open_dialog(ctx) {
        eprintln!("保存先のフォルダの権限の警告を出せませんでした（ほかの表示中）");
        return FolderChoice::NotShown;
    }
    let (content, details) = folder_report_text(report);
    let content = HSTRING::from(content);
    let details = HSTRING::from(details);
    let buttons = [
        TASKDIALOG_BUTTON { nButtonID: FOLDER_CONTINUE, pszButtonText: w!("このまま使う") },
        TASKDIALOG_BUTTON { nButtonID: FOLDER_STOP_CHECKING, pszButtonText: w!("今後は確かめない") },
    ];
    let config = TASKDIALOGCONFIG {
        cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: hwnd,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
        pszWindowTitle: w!("保存先のフォルダの権限"),
        Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: TD_WARNING_ICON },
        pszMainInstruction: w!("保存先のフォルダの権限を見直してください"),
        pszContent: PCWSTR(content.as_ptr()),
        pszExpandedInformation: if details.is_empty() { PCWSTR::null() } else { PCWSTR(details.as_ptr()) },
        pszFooter: w!("拒否の設定を含めた実際のアクセスまでは確かめていません。この確認は「設定」の「全般」で止められます。"),
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        nDefaultButton: FOLDER_CONTINUE,
        ..Default::default()
    };
    let mut pressed = 0i32;
    match run_task_dialog(hwnd, ctx, config, Some(&mut pressed)) {
        Ok(()) if pressed == FOLDER_STOP_CHECKING => FolderChoice::StopChecking,
        Ok(()) => FolderChoice::Continue,
        Err(e) => {
            eprintln!("保存先のフォルダの権限の警告を出せませんでした: {e}");
            FolderChoice::Failed
        }
    }
}

/// 保存先のフォルダとその中の項目（親のフォルダでないもの）で見つかったことから、ほかのアカウントができること（本文に
/// 並べる句。決まった順で重複なし）。見つかった種類の分だけを書く（読めるだけなら「書き換え」とは書かない）。
pub(super) fn folder_finding_effects(report: &FolderReport) -> Vec<&'static str> {
    const READ: &str = "履歴を読む";
    const WRITE: &str = "履歴を書き換え・削除する";
    const EXE: &str = "CLCLR.exe を差し替える";
    // 引き継がれる許可は読み取りだけのことも、書き込みだけのこともある（Concern::Inherit は両方をまとめる）
    const INHERIT: &str = "中に新しく作られるファイルを読むか書き換える";
    const PERMISSIONS: &str = "権限を変える";
    let mut found = Vec::new();
    for f in report.findings.iter().filter(|f| !f.ancestor) {
        // 保存先のフォルダの直下の .exe は、確かめた CLCLR.exe だけ（ほかの .exe は確かめない）
        let in_dir = f.path.parent() == Some(report.dir.as_path());
        let is_exe = in_dir && f.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
        let is_dir = f.path == report.dir;
        let is_folder = is_dir || (in_dir && f.path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("blobs")));
        let effects: &[&str] = match f.concern {
            Concern::Read => &[READ],
            // 保存先のフォルダへの書き込みは、中のファイルの追加・削除（CLCLR.exe の差し替えを含む）
            Concern::Write if is_exe => &[EXE],
            Concern::Write if is_dir => &[WRITE, EXE],
            Concern::Write => &[WRITE],
            Concern::Inherit => &[INHERIT],
            Concern::Permissions | Concern::Owner => &[PERMISSIONS],
            Concern::NullDacl if is_exe => &[EXE, PERMISSIONS],
            Concern::NullDacl if is_dir => &[WRITE, EXE, PERMISSIONS],
            Concern::NullDacl if is_folder => &[WRITE, PERMISSIONS],
            Concern::NullDacl => &[READ, WRITE, PERMISSIONS],
            // 親のフォルダだけの種類（ここには来ない）
            Concern::Replace => &[],
        };
        found.extend_from_slice(effects);
    }
    [READ, WRITE, EXE, INHERIT, PERMISSIONS].into_iter().filter(|e| found.contains(e)).collect()
}

/// 保存先のフォルダの権限の警告の本文と「詳細」。
pub(crate) fn folder_report_text(report: &FolderReport) -> (String, String) {
    let mut content = format!(
        "CLCLR は、コピーした内容の履歴を、暗号化せずに次のフォルダへ保存しています。\n{}\n",
        report.dir.display()
    );
    let can = folder_finding_effects(report);
    if !can.is_empty() {
        content.push_str(&format!("\nほかのアカウントが、{}ことのできる設定になっています。", can.join("、")));
    }
    if report.findings.iter().any(|f| f.ancestor) {
        content.push_str(
            "\n親のフォルダが、ほかのアカウントから削除・改名か権限の変更をできる設定になっています（フォルダごと差し替えられるおそれがあります。できることは「詳細」にあります）。",
        );
    }
    if !report.unverified.is_empty() {
        content.push_str("\n権限を確かめられないところがあります。");
    }
    content.push_str(
        "\n\nCLCLR を終了してから、自分のユーザーフォルダの中（例: %LOCALAPPDATA%\\Programs\\CLCLR）へフォルダごと移すことをお勧めします。\
         手順は README の「置き場所と権限」を見てください。",
    );

    let names = |sids: &[String]| sids.iter().map(|s| report.name(s).to_string()).collect::<Vec<_>>().join("、");
    let findings = report.findings.iter().map(|f| {
        let what = match f.concern {
            Concern::Read => format!("{} が中身を読めます", names(&f.sids)),
            Concern::Write => format!("{} が書き換え・削除をできます", names(&f.sids)),
            Concern::Inherit => format!("中に作るファイル・フォルダで、{} に読み取りか書き込みが許可されます", names(&f.sids)),
            Concern::Replace => format!("{} が、このフォルダかその中の項目を削除・改名できます", names(&f.sids)),
            Concern::Permissions => format!("{} が権限・所有者を変えられます", names(&f.sids)),
            Concern::Owner => format!("所有者が {} です（所有者は権限を変えられます）", names(&f.sids)),
            Concern::NullDacl => "権限の設定が無く、誰でもすべての操作ができます".to_string(),
        };
        format!("{}: {what}", f.path.display())
    });
    let unverified = report.unverified.iter().map(|u| match u {
        Unverified::Remote => "ネットワーク上のフォルダなので、権限を確かめられません".to_string(),
        Unverified::NoAcl => "このドライブ（FAT・exFAT など）は権限を設定できないため、誰でも読み書きできます".to_string(),
        Unverified::OtherPath(actual) => {
            format!("実際のパス（{}）が、起動したパスと違います（リンク・別名のドライブを経由しています）", actual.display())
        }
        Unverified::Link(path) => format!("{}: リンク（ジャンクション・シンボリックリンクなど）なので、確かめていません", path.display()),
        Unverified::Unreadable { path, error } => format!("{}: 権限を読めません（{error}）", path.display()),
        Unverified::UnknownAce(path) => format!("{}: 解釈できない種類の権限の設定があります", path.display()),
    });
    let mut details = Vec::new();
    if !report.findings.is_empty() {
        details.push(list_names("見つかったこと", findings));
    }
    if !report.unverified.is_empty() {
        details.push(list_names("確かめられなかったこと", unverified));
    }
    (content, details.join("\n"))
}

/// 結果の「詳細」に並べる名前の数（種類ごと）。
pub(super) const REPORT_LIST_MAX: usize = 20;

/// 大きさの表示（1024 未満はバイト、以上は KB・MB）。
pub(super) fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    match bytes {
        0..1024 => format!("{bytes} バイト"),
        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / KB),
        _ => format!("{:.1} MB", bytes as f64 / (KB * KB)),
    }
}

/// 名前の一覧（先頭 `REPORT_LIST_MAX` 件と、残りの数）。名前は出す分だけ作る（`names` は遅延の写像で渡す。
/// 件数が多くてもメインスレッドで全件の文字列を作らない）。
pub(super) fn list_names(title: &str, names: impl ExactSizeIterator<Item = String>) -> String {
    let total = names.len();
    let mut text = format!("{title}:\n");
    for name in names.take(REPORT_LIST_MAX) {
        text.push_str(&format!("  {name}\n"));
    }
    if total > REPORT_LIST_MAX {
        text.push_str(&format!("  ほか {} 件\n", total - REPORT_LIST_MAX));
    }
    text
}

/// 大きさの合計（上限で止める。極端な値でも debug でパニックしない）。
pub(super) fn total_size(sizes: impl Iterator<Item = u64>) -> u64 {
    sizes.fold(0, u64::saturating_add)
}

/// チェックの結果の本文と「詳細」（名前の一覧）。
pub(super) fn data_report_text(report: &DataReport) -> (String, String) {
    let ignored = if report.ignored.is_empty() {
        String::new()
    } else {
        format!("\n対象外のファイル: {} 件（CLCLR のファイルの形でないため、消しません）", report.ignored.len())
    };
    let mut details = Vec::new();
    if report.is_clean() {
        if !report.ignored.is_empty() {
            details.push(list_names("対象外のファイル", report.ignored.iter().cloned()));
        }
        let content = format!(
            "ファイルの有無と参照を調べ、問題は見つかりませんでした（ファイルの中身の破損は調べていません）。{ignored}"
        );
        return (content, details.join("\n"));
    }
    let size = |sizes: &mut dyn Iterator<Item = u64>| format_size(total_size(sizes));
    let history = report.missing.iter().filter(|m| !m.pinned).count();
    let content = format!(
        "次のものが見つかりました。削除しますか？\n\n\
         参照されないファイル: {} 件（{}）\n\
         データが欠けた項目: 履歴 {} 件・ピン留め {} 件（一覧から消します）\n\
         書き込みの途中で残った一時ファイル: {} 件（{}）{ignored}\n\n\
         （ファイルの有無と参照だけを調べました。ファイルの中身の破損は調べていません）",
        report.orphans.len(),
        size(&mut report.orphans.iter().map(|f| f.size)),
        history,
        report.missing.len() - history,
        report.temps.len(),
        size(&mut report.temps.iter().map(|t| t.size)),
    );
    if !report.orphans.is_empty() {
        details.push(list_names("参照されないファイル", report.orphans.iter().map(|f| format!("blobs\\{}", f.name))));
    }
    if !report.missing.is_empty() {
        let names = report.missing.iter().map(|m| format!("{}: {}", if m.pinned { "ピン留め" } else { "履歴" }, m.label));
        details.push(list_names("データが欠けた項目", names));
    }
    if !report.temps.is_empty() {
        let names = report.temps.iter().map(|t| match t.place {
            TempPlace::Blobs => format!("blobs\\{}", t.name),
            TempPlace::DataDir => t.name.clone(),
        });
        details.push(list_names("一時ファイル", names));
    }
    if !report.ignored.is_empty() {
        details.push(list_names("対象外のファイル", report.ignored.iter().cloned()));
    }
    (content, details.join("\n"))
}

/// 削除の結果の本文と「詳細」（消せなかったもの）。
pub(super) fn clean_result_text(result: &CleanResult) -> (String, String) {
    let mut content = format!(
        "削除しました。\n\nファイル: {} 件（{}）\n一覧から消した項目: {} 件",
        result.files_removed,
        format_size(result.bytes_removed),
        result.items_removed
    );
    if result.interrupted {
        content.push_str("\n\n終了するため、途中でやめました。");
    }
    if let Some(e) = &result.index_error {
        content.push_str(&format!("\n\n履歴のファイルを書き直せませんでした（あとで書き直します）: {e}"));
    }
    if !result.failures.is_empty() {
        content.push_str(&format!("\n\n消せなかったものが {} 件あります（詳細）。", result.failures.len()));
    }
    let details =
        if result.failures.is_empty() { String::new() } else { list_names("消せなかったもの", result.failures.iter().cloned()) };
    (content, details)
}

/// ダイアログの `DWLP_USER`（`DWLP_MSGRESULT`・`DWLP_DLGPROC` の後。どちらもポインタの大きさ。設定画面と同じ）。
pub(super) const DWLP_USER: WINDOW_LONG_PTR_INDEX = WINDOW_LONG_PTR_INDEX((2 * std::mem::size_of::<isize>()) as i32);

/// 名前の変更の入力の上限（UTF-16 の単位。打ち込み・貼り付けの上限で、初めに入れた今の名前は縮めない）。
/// メニューに出すのは先頭の 50 文字まで。
pub(super) const NAME_MAX_LEN: usize = 256;

/// 名前の変更のダイアログの状態（`DialogBoxParamW` の `dwInitParam` で渡し、`DWLP_USER` に置く。モーダルの
/// 呼び出しが戻るまで生きている）。
pub(super) struct NameDialog<'a> {
    ctx: &'a WindowCtx,
    initial: &'a str,
    /// 「OK」で閉じたときの入力
    result: Option<String>,
}

/// ピン留めの行の名前の変更: 今の名前を入れたダイアログを出し、「OK」なら入力をハンドラへ伝える。
/// 履歴の行・メニューやほかのダイアログの表示中・ツリーの名前の編集中・行のドラッグ中は何もしない。今の名前は
/// 出す直前に取り直し、アイテムが無くなっていれば出さない。フォルダの行は、フォルダの名前を聞き、前後の空白を
/// 除いて空でなければ `on_tree_command` で伝える（空なら何もしない。ツリーの名前の編集と同じ）。
pub(super) fn rename_pinned_row(hwnd: HWND, ctx: &WindowCtx, target: RowTarget) {
    if !target.pinned || !can_open_dialog(ctx) || row_drag_active(ctx) {
        return;
    }
    let handler = Rc::clone(&ctx.handler);
    if target.folder {
        let Some(TreeMenu::PinnedFolder { title, .. }) = handler.tree_menu(Source::Pinned(Some(target.id))) else {
            return;
        };
        if let Some(name) = ask_name(hwnd, ctx, &title) {
            let title = name.trim().to_string();
            if !title.is_empty() {
                handler.on_tree_command(hwnd, TreeCommand::RenameFolder { id: target.id, title });
            }
        }
        return;
    }
    let Some(current) = handler.pinned_title(target.id) else {
        return;
    };
    if let Some(name) = ask_name(hwnd, ctx, current.as_deref().unwrap_or("")) {
        handler.on_rename_pinned(hwnd, target.id, name);
    }
}

/// 名前を聞くダイアログ（`IDD_RENAME`）を出し、「OK」で閉じたら入力を返す。表示中の追跡は TaskDialog と同じ
/// （`run_task_dialog`）: 呼んでから `WM_INITDIALOG` までを開きかけとし、閉じる要求はキャンセルにする
/// （`cancel_modal`）。閉じた後に追跡を解いて自分を起こす。
pub(super) fn ask_name(hwnd: HWND, ctx: &WindowCtx, initial: &str) -> Option<String> {
    let mut state = NameDialog { ctx, initial, result: None };
    ctx.dialog_kind.set(DialogKind::Input);
    ctx.dialog_cancel.set(false);
    ctx.dialog_opening.set(true);
    let pressed = unsafe {
        DialogBoxParamW(
            GetModuleHandleW(None).ok().map(Into::into),
            PCWSTR(crate::native::settings::IDD_RENAME as usize as *const u16),
            Some(hwnd),
            Some(name_dialog_proc),
            LPARAM(&mut state as *mut NameDialog as isize),
        )
    };
    ctx.dialog_opening.set(false);
    ctx.dialog_cancel.set(false);
    ctx.dialog.set(0);
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_APP_WAKE, WPARAM(0), LPARAM(0));
    }
    if pressed <= 0 {
        if pressed == -1 {
            eprintln!("名前の変更のダイアログを出せませんでした: {}", windows::core::Error::from_thread());
        }
        return None;
    }
    // キャンセル（閉じる要求を含む）で閉じたときは入力を使わない
    if pressed == IDOK.0 as isize { state.result } else { None }
}

/// 名前の変更のダイアログのプロシージャ。ウィンドウができたら `WindowCtx::dialog` に置き（開きかけの間に閉じる要求が
/// 来ていれば、すぐキャンセルで閉じる）、破棄で外す。
pub(super) unsafe extern "system" fn name_dialog_proc(dialog: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    unsafe {
        let state = || (GetWindowLongPtrW(dialog, DWLP_USER) as *mut NameDialog).as_mut();
        match msg {
            WM_INITDIALOG => {
                SetWindowLongPtrW(dialog, DWLP_USER, lparam.0);
                let Some(state) = state() else {
                    return 1;
                };
                let ctx = state.ctx;
                ctx.dialog.set(dialog.0 as isize);
                ctx.dialog_opening.set(false);
                if let Ok(edit) = GetDlgItem(Some(dialog), crate::native::settings::IDC_RENAME_NAME) {
                    SendMessageW(edit, EM_LIMITTEXT, Some(WPARAM(NAME_MAX_LEN)), Some(LPARAM(0)));
                    let _ = SetWindowTextW(edit, &HSTRING::from(state.initial));
                    SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                }
                if ctx.dialog_cancel.replace(false) {
                    let _ = EndDialog(dialog, IDCANCEL.0 as isize);
                }
                // 既定のフォーカス（最初のタブ止まり＝入力欄）
                1
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as i32;
                if id == IDOK.0 {
                    if let (Some(state), Ok(edit)) = (state(), GetDlgItem(Some(dialog), crate::native::settings::IDC_RENAME_NAME)) {
                        let mut buf = [0u16; NAME_MAX_LEN + 1];
                        let len = GetWindowTextW(edit, &mut buf).max(0) as usize;
                        state.result = Some(String::from_utf16_lossy(&buf[..len]));
                    }
                    let _ = EndDialog(dialog, IDOK.0 as isize);
                    1
                } else if id == IDCANCEL.0 {
                    let _ = EndDialog(dialog, IDCANCEL.0 as isize);
                    1
                } else {
                    0
                }
            }
            WM_DESTROY => {
                if let Some(state) = state() {
                    state.ctx.dialog.set(0);
                }
                0
            }
            _ => 0,
        }
    }
}

/// バージョン情報の本文（名前は見出しに出す）。
pub(super) fn about_content() -> String {
    format!(
        "バージョン {}\nWindows クリップボード履歴マネージャ\n\nCopyright (c) 2026 tsZ\nMIT License\nBased on CLCL by Ohno Tomoaki (nakkag/CLCL)",
        env!("CARGO_PKG_VERSION")
    )
}
