//! テスト用の一時フォルダ（テストのビルドだけで使う）。

use std::ops::Deref;
use std::path::{Path, PathBuf};

/// テスト用の一時フォルダのパス（`%TEMP%` の下の `<prefix>-<UUID>`）。パスを決めるだけで、フォルダは作らない
/// （作るのは使う側）。破棄のときに、フォルダがあれば中身ごと消す（テストが失敗してパニックしたときも消える。
/// 消せなかったときは何もしない）。
pub(crate) struct TempDir(PathBuf);

impl TempDir {
    /// まだ使われていないパスを決める。`prefix` が空なら panic する。
    pub(crate) fn unique(prefix: &str) -> Self {
        assert!(!prefix.is_empty(), "一時フォルダの名前の頭が空");
        Self(std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4())))
    }
}

impl Deref for TempDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::TempDir;

    /// パスは `%TEMP%` の下の `<prefix>-…` で、毎回違い、作られていない。
    #[test]
    fn unique_decides_new_path_without_creating_it() {
        let (a, b) = (TempDir::unique("clclr-tempdir-test"), TempDir::unique("clclr-tempdir-test"));
        assert_eq!(a.parent(), Some(std::env::temp_dir().as_path()));
        assert!(a.file_name().unwrap().to_str().unwrap().starts_with("clclr-tempdir-test-"));
        assert_ne!(*a, *b);
        assert!(!a.exists());
    }

    /// 破棄すると、作ったフォルダは中身ごと消える。作っていなければ何もしない（パニックしない）。
    #[test]
    fn drop_removes_created_folder_with_contents() {
        let dir = TempDir::unique("clclr-tempdir-test");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("a.txt"), b"x").unwrap();
        let path = dir.to_path_buf();
        drop(dir);
        assert!(!path.exists());
        drop(TempDir::unique("clclr-tempdir-test"));
    }

    /// テストがパニックしても、巻き戻しの破棄でフォルダが消える。
    #[test]
    fn folder_is_removed_when_test_panics() {
        let dir = TempDir::unique("clclr-tempdir-test");
        let path = dir.to_path_buf();
        let result = std::panic::catch_unwind(move || {
            std::fs::create_dir_all(&*dir).unwrap();
            panic!("テストの失敗の代わり");
        });
        assert!(result.is_err());
        assert!(!path.exists());
    }

    /// 名前の頭が空なら作らずに止める（事前条件）。
    #[test]
    #[should_panic(expected = "一時フォルダの名前の頭が空")]
    fn unique_rejects_empty_prefix() {
        TempDir::unique("");
    }
}
