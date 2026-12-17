//! サムネイルの縮小画像のキャッシュ（設定 `general.memory_for_speed` がオンのときに使う）。ポップアップメニューの行と
//! ビューアの一覧の行は、同じサムネイルのファイルを同じ大きさへ縮めて描くので、縮めた画素をここに残して両方で
//! 使い回す（メニューを開くたびにファイルを読み直して縮めない）。
//!
//! キーはサムネイルのファイル名と縮めた長辺（DPI で変わる）。サムネイルの名前は項目の ID を含み、取り込み・
//! ピン留めのたびに新しい ID になるので、同じ名前のファイルの中身は変わらない。名前で消すのは、消えたファイルの
//! 分でメモリを増やし続けないため（`Storage` がファイルを消すときに呼ぶ）。
//!
//! ロックを持つのは引く・入れる・消す間だけで、ファイルの読み込みとデコードはロックの外で行う（`Storage`）。
//! そのため、ほかのスレッドがファイルを消すのと入れ違いに、消えたファイルの分が入ることがある（名前は使い回されない
//! ので、古い画素が出ることはなく、残るのはメモリだけ。設定をオフにすると空になる）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// 縮めたサムネイル。生成した後は変わらない。
/// 不変条件: `width`・`height` は 1 以上、`bgra.len() == width * height * 4`。
#[derive(Debug, PartialEq, Eq)]
pub struct ScaledThumb {
    width: u32,
    height: u32,
    source_width: u32,
    source_height: u32,
    bgra: Vec<u8>,
}

impl ScaledThumb {
    /// `bgra` はトップダウンで、アルファを掛けた BGRA（`AlphaBlend` にそのまま渡せる形）。`source_*` は縮める前の
    /// 大きさ。幅・高さが 0 か、`bgra` の長さが幅・高さに合わなければ None。
    pub fn new(width: u32, height: u32, source_width: u32, source_height: u32, bgra: Vec<u8>) -> Option<Self> {
        let expected = u64::from(width) * u64::from(height) * 4;
        (width > 0 && height > 0 && bgra.len() as u64 == expected).then_some(Self {
            width,
            height,
            source_width,
            source_height,
            bgra,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn source_width(&self) -> u32 {
        self.source_width
    }

    pub fn source_height(&self) -> u32 {
        self.source_height
    }

    pub fn bgra(&self) -> &[u8] {
        &self.bgra
    }
}

/// サムネイルのファイル名 →（縮めた長辺, 縮めた画像）の並び。
type Entries = HashMap<String, Vec<(u32, Arc<ScaledThumb>)>>;

/// 名前で引き、名前で全部の大きさを消す。
#[derive(Default)]
pub struct ThumbCache {
    entries: Mutex<Entries>,
}

impl ThumbCache {
    /// 中身は引く・入れる・消すの1回ごとに完結し、途中で止まっても壊れた状態にならないので、ロックが poison して
    /// いてもそのまま使う。
    fn lock(&self) -> MutexGuard<'_, Entries> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `name` を長辺 `edge` に縮めたもの（無ければ None）。
    pub fn get(&self, name: &str, edge: u32) -> Option<Arc<ScaledThumb>> {
        self.lock().get(name)?.iter().find(|(e, _)| *e == edge).map(|(_, thumb)| Arc::clone(thumb))
    }

    /// `name` を長辺 `edge` に縮めたものとして `thumb` を入れる（同じ名前と長辺のものがあれば置き換える）。
    pub fn insert(&self, name: &str, edge: u32, thumb: Arc<ScaledThumb>) {
        let mut entries = self.lock();
        let sizes = entries.entry(name.to_string()).or_default();
        match sizes.iter_mut().find(|(e, _)| *e == edge) {
            Some(slot) => slot.1 = thumb,
            None => sizes.push((edge, thumb)),
        }
    }

    /// `name` のものを、すべての長辺の分だけ消す（無ければ何もしない）。
    pub fn remove(&self, name: &str) {
        self.lock().remove(name);
    }

    /// すべて消し、確保した領域も手放す（`HashMap::clear` は領域を残すので、作り直す）。
    pub fn clear(&self) {
        let mut entries = self.lock();
        if !entries.is_empty() {
            *entries = HashMap::new();
        }
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thumb(width: u32, height: u32, fill: u8) -> Arc<ScaledThumb> {
        Arc::new(
            ScaledThumb::new(width, height, width * 4, height * 4, vec![fill; (width * height * 4) as usize]).unwrap(),
        )
    }

    /// 幅・高さが 0 のもの、画素の長さが幅・高さに合わないものは作れない（境界: 1×1 は作れる）。
    #[test]
    fn scaled_thumb_rejects_empty_size_and_wrong_length() {
        assert!(ScaledThumb::new(1, 1, 1, 1, vec![0; 4]).is_some());
        assert!(ScaledThumb::new(0, 1, 1, 1, vec![]).is_none());
        assert!(ScaledThumb::new(1, 0, 1, 1, vec![]).is_none());
        assert!(ScaledThumb::new(2, 2, 8, 8, vec![0; 15]).is_none());
        assert!(ScaledThumb::new(2, 2, 8, 8, vec![0; 17]).is_none());
        let t = ScaledThumb::new(2, 1, 8, 4, vec![7; 8]).unwrap();
        assert_eq!((t.width(), t.height(), t.source_width(), t.source_height()), (2, 1, 8, 4));
        assert_eq!(t.bgra(), &[7; 8]);
    }

    /// 入れたものは、同じ名前と長辺でだけ引ける。同じ名前と長辺で入れ直すと置き換わる。
    #[test]
    fn get_returns_what_was_inserted_for_the_same_name_and_edge() {
        let cache = ThumbCache::default();
        assert!(cache.get("a.thumb.webp", 32).is_none());
        let first = thumb(32, 16, 1);
        cache.insert("a.thumb.webp", 32, Arc::clone(&first));
        assert!(Arc::ptr_eq(&cache.get("a.thumb.webp", 32).unwrap(), &first));
        assert!(cache.get("a.thumb.webp", 48).is_none(), "長辺が違えば引けない");
        assert!(cache.get("b.thumb.webp", 32).is_none(), "名前が違えば引けない");

        let second = thumb(32, 16, 2);
        cache.insert("a.thumb.webp", 32, Arc::clone(&second));
        assert!(Arc::ptr_eq(&cache.get("a.thumb.webp", 32).unwrap(), &second));
    }

    /// 名前で消すと、その名前のすべての長辺の分が消え、ほかの名前のものは残る。無い名前を消しても何もしない。
    #[test]
    fn remove_drops_every_edge_of_the_name_only() {
        let cache = ThumbCache::default();
        cache.insert("a.thumb.webp", 32, thumb(32, 16, 1));
        cache.insert("a.thumb.webp", 48, thumb(48, 24, 1));
        cache.insert("b.thumb.webp", 32, thumb(32, 32, 2));
        cache.remove("a.thumb.webp");
        assert!(cache.get("a.thumb.webp", 32).is_none());
        assert!(cache.get("a.thumb.webp", 48).is_none());
        assert!(cache.get("b.thumb.webp", 32).is_some());
        cache.remove("missing.thumb.webp");
        assert!(cache.get("b.thumb.webp", 32).is_some());
    }

    /// 空にすると何も引けない。空のまま空にしてもよい。
    #[test]
    fn clear_empties_the_cache() {
        let cache = ThumbCache::default();
        cache.clear();
        assert!(cache.is_empty());
        cache.insert("a.thumb.webp", 32, thumb(32, 16, 1));
        cache.insert("b.thumb.webp", 48, thumb(48, 48, 2));
        cache.clear();
        assert!(cache.is_empty());
        assert!(cache.get("a.thumb.webp", 32).is_none());
    }

    /// ロックが poison していても使える（ほかのスレッドがロックを持ったままパニックした後も、引く・入れる・消す）。
    #[test]
    fn works_after_the_lock_is_poisoned() {
        let cache = Arc::new(ThumbCache::default());
        cache.insert("a.thumb.webp", 32, thumb(32, 16, 1));
        let poisoner = Arc::clone(&cache);
        let _ = std::thread::spawn(move || {
            let _guard = poisoner.entries.lock().unwrap();
            panic!("ロックを poison させる");
        })
        .join();
        assert!(cache.entries.is_poisoned());
        assert!(cache.get("a.thumb.webp", 32).is_some());
        cache.insert("b.thumb.webp", 32, thumb(32, 16, 2));
        cache.remove("a.thumb.webp");
        assert!(cache.get("a.thumb.webp", 32).is_none());
        assert!(cache.get("b.thumb.webp", 32).is_some());
    }
}
