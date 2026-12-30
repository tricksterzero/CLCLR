//! コピーした URL を短くする（設定 `[tools.url]`）。監視（`clipboard.rs`）が、コピーを取り込む前に呼ぶ。
//!
//! 対象のサイトの URL から、リンク先を決めない部分（どこから開いたか・共有したかの記録など）を取り除く。消すのは
//! 下の表に名前を書いた項目だけで、知らない項目は残す（Amazon の商品ページと X の投稿のページは例外で、`?` の後を
//! すべて消す）。残す部分の文字は変えない。通信はしない（短縮 URL も展開しない）。

use crate::config::UrlToolsConfig;

/// 対象のサイト（Amazon は商品ページの形も変えるので `clean_amazon` で扱う）と、URL の `?` の後から消す項目。
struct Site {
    /// ドメイン（小文字）。その名前自体と、そのサブドメインに当てる
    domains: &'static [&'static str],
    /// 対象から外すサブドメイン（同じ名前の項目を別の意味で使うもの）
    excluded_hosts: &'static [&'static str],
    /// 対象から外すパスの始まり
    excluded_paths: &'static [&'static str],
    /// 消す項目の名前（大文字小文字を区別する完全一致）
    names: &'static [&'static str],
    /// 消す項目の名前の始まり
    prefixes: &'static [&'static str],
}

/// 表で省いた欄の値。
const PLAIN: Site = Site { domains: &[], excluded_hosts: &[], excluded_paths: &[], names: &[], prefixes: &[] };

/// どの対象のサイトでも消す項目（広告・アクセス解析が付けるもの）。
const COMMON_NAMES: &[&str] = &["gclid", "fbclid", "yclid"];
const COMMON_PREFIXES: &[&str] = &["utm_"];

/// X（Twitter）のドメイン。
const X_DOMAINS: &[&str] = &["x.com", "twitter.com"];

/// SNS。
static SNS_SITES: &[Site] = &[
    Site {
        domains: X_DOMAINS,
        // メールなどに載る転送用の URL。署名が付くので、項目を消すと開けなくなる
        excluded_paths: &["/i/redirect"],
        names: &["s", "t", "cn", "src", "ref_src", "ref_url", "refsrc", "cxt"],
        ..PLAIN
    },
    Site { domains: &["instagram.com"], names: &["igsh", "igshid", "ig_rid"], ..PLAIN },
    Site { domains: &["threads.com", "threads.net"], names: &["xmt", "igshid"], ..PLAIN },
];

/// 通販（Amazon のほか）。
static SHOPPING_SITES: &[Site] = &[
    Site { domains: &["item.rakuten.co.jp"], names: &["s-id", "l-id", "iasid", "scid", "sc2id", "trflg"], ..PLAIN },
    Site { domains: &["store.shopping.yahoo.co.jp"], names: &["sc_i"], ..PLAIN },
    Site {
        domains: &[
            "ebay.com",
            "ebay.at",
            "ebay.be",
            "ebay.ca",
            "ebay.ch",
            "ebay.co.uk",
            "ebay.com.au",
            "ebay.com.hk",
            "ebay.com.my",
            "ebay.com.sg",
            "ebay.de",
            "ebay.es",
            "ebay.fr",
            "ebay.ie",
            "ebay.it",
            "ebay.nl",
            "ebay.ph",
            "ebay.pl",
        ],
        names: &["_trkparms", "_trksid", "_from", "_skw", "hash", "itmmeta", "itmprp"],
        ..PLAIN
    },
];

/// 動画。
static VIDEO_SITES: &[Site] = &[
    Site {
        domains: &["youtube.com", "youtu.be"],
        names: &["si", "is", "pp", "feature", "kw", "ab_channel", "source_ve_path"],
        prefixes: &["embeds_referring_"],
        ..PLAIN
    },
    Site {
        // `from`（再生を始める位置）は残す
        domains: &["nicovideo.jp"],
        names: &[
            "ref",
            "via",
            "rf",
            "rp",
            "ra",
            "rd",
            "transition_id",
            "transition_type",
            "transit_from",
            "cmnhd_ref",
            "news_ref",
            "ss_id",
            "ss_pos",
            "cp_in",
            "cnt_transit",
            "viewing_source",
            "track",
        ],
        ..PLAIN
    },
    Site {
        domains: &["tiktok.com"],
        names: &[
            "_t",
            "_r",
            "_d",
            "u_code",
            "is_from_webapp",
            "sender_device",
            "web_id",
            "sec_uid",
            "sec_user_id",
            "user_id",
            "tt_from",
            "embed_source",
            "refer",
            "referer_url",
            "referer_video_id",
        ],
        prefixes: &["share_"],
        ..PLAIN
    },
    Site {
        domains: &["bilibili.com"],
        excluded_hosts: &["api.bilibili.com", "api.live.bilibili.com", "space.bilibili.com"],
        names: &[
            "spm_id_from",
            "vd_source",
            "from_source",
            "seid",
            "msource",
            "refer_from",
            "unique_k",
            "buvid",
            "is_story_h5",
            "plat_id",
            "up_id",
            "timestamp",
            "mid",
        ],
        prefixes: &["share_"],
        ..PLAIN
    },
    Site { domains: &["twitch.tv"], names: &["tt_medium", "tt_content"], ..PLAIN },
];

/// Amazon のドメイン。この名前自体と、`www.`・`m.` を付けたものだけに当てる（ほかのサブドメインは別のサービス）。
const AMAZON_DOMAINS: &[&str] = &[
    "amazon.com",
    "amazon.ae",
    "amazon.ca",
    "amazon.cn",
    "amazon.co.jp",
    "amazon.co.uk",
    "amazon.co.za",
    "amazon.com.au",
    "amazon.com.be",
    "amazon.com.br",
    "amazon.com.mx",
    "amazon.com.tr",
    "amazon.de",
    "amazon.eg",
    "amazon.es",
    "amazon.fr",
    "amazon.ie",
    "amazon.in",
    "amazon.it",
    "amazon.nl",
    "amazon.pl",
    "amazon.sa",
    "amazon.se",
    "amazon.sg",
];

/// Amazon の商品ページのほか（検索・一覧など）で消す項目。検索語と絞り込みは残す。
const AMAZON_NAMES: &[&str] = &[
    "ref",
    "ref_",
    "qid",
    "sprefix",
    "crid",
    "dib",
    "dib_tag",
    "tag",
    "linkCode",
    "linkId",
    "ascsubtag",
    "camp",
    "creative",
    "creativeASIN",
];
const AMAZON_PREFIXES: &[&str] = &["pd_rd_", "pf_rd_", "__mk_"];

/// `text` の全体（前後の空白は除く）が、`config` でオンにした括り（SNS・通販・動画）のサイトの URL 1つで、短くできるときに、
/// 短くした URL を返す。それ以外（URL の前後に文がある、対象のサイトではない、消すものが無い）は `None`。
pub fn clean(text: &str, config: &UrlToolsConfig) -> Option<String> {
    let text = text.trim();
    let url = Url::parse(text)?;
    let host = url.host.to_ascii_lowercase();
    let cleaned = if config.clean_shopping && is_amazon(&host) {
        clean_amazon(&url)
    } else if config.clean_sns && is_x_post(&host, url.path) {
        // X が付ける項目の名前はコピーのたびに変わるので、名前では選べない
        url.with(url.path, None)
    } else {
        let groups =
            [(config.clean_sns, SNS_SITES), (config.clean_shopping, SHOPPING_SITES), (config.clean_video, VIDEO_SITES)];
        let site = groups
            .into_iter()
            .filter(|(on, _)| *on)
            .flat_map(|(_, sites)| sites)
            .find(|site| site.applies_to(&host, url.path))?;
        url.with(url.path, url.query_without(site.names, site.prefixes))
    };
    (cleaned != text).then_some(cleaned)
}

impl Site {
    /// `host` は小文字。
    fn applies_to(&self, host: &str, path: &str) -> bool {
        is_in_domains(host, self.domains)
            && !self.excluded_hosts.contains(&host)
            && !self.excluded_paths.iter().any(|excluded| path.starts_with(excluded))
    }
}

/// `host` が `domains` のどれかと同じか、そのサブドメインか（どちらも小文字）。
fn is_in_domains(host: &str, domains: &[&str]) -> bool {
    domains.iter().any(|domain| host.strip_suffix(domain).is_some_and(|sub| sub.is_empty() || sub.ends_with('.')))
}

/// X の投稿のページ（`/ユーザー名/status/番号`・`/i/web/status/番号`。後ろに `/photo/1` などが続くものも）か。`host` は小文字。
fn is_x_post(host: &str, path: &str) -> bool {
    let segments: Vec<&str> = path.split('/').collect();
    let id = match segments.as_slice() {
        ["", "i", "web", "status", id, ..] | ["", _, "status", id, ..] => id,
        _ => return false,
    };
    is_in_domains(host, X_DOMAINS) && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
}

/// `host` は小文字。
fn is_amazon(host: &str) -> bool {
    let domain = host.strip_prefix("www.").or_else(|| host.strip_prefix("m.")).unwrap_or(host);
    AMAZON_DOMAINS.contains(&domain)
}

/// 商品ページは `ホスト/dp/商品番号` だけにする（`http://`・`https://` は元のまま）。ほかのページは、パスの末尾の
/// `/ref=…` と、`AMAZON_NAMES` などの項目を消す。
fn clean_amazon(url: &Url) -> String {
    if let Some(asin) = amazon_product(url.path) {
        return [url.scheme, url.host, "/dp/", asin].concat();
    }
    let mut path = url.path;
    while let Some((parent, last)) = path.rsplit_once('/')
        && is_amazon_ref(last)
    {
        path = if parent.is_empty() { "/" } else { parent };
    }
    url.with(path, url.query_without(AMAZON_NAMES, AMAZON_PREFIXES))
}

/// Amazon の商品ページのパスなら、商品番号（ASIN）を返す。前に付く表示言語（`/-/en`）と商品名は読み飛ばす。
fn amazon_product(path: &str) -> Option<&str> {
    let segments: Vec<&str> = path.strip_prefix('/')?.split('/').collect();
    let segments = match segments.as_slice() {
        ["-", _, rest @ ..] => rest,
        all => all,
    };
    let (asin, rest) = match segments {
        ["dp", asin, rest @ ..]
        | [_, "dp", asin, rest @ ..]
        | ["gp", "product", asin, rest @ ..]
        | ["gp", "aw", "d", asin, rest @ ..] => (*asin, rest),
        _ => return None,
    };
    let is_asin = asin.len() == 10 && asin.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    (is_asin && rest.iter().all(|segment| segment.is_empty() || is_amazon_ref(segment))).then_some(asin)
}

/// パスの1区切りが、どこから開いたかの記録（`ref=…`）か。
fn is_amazon_ref(segment: &str) -> bool {
    segment.starts_with("ref=") && segment.is_ascii()
}

/// 分けた URL（どれも元の文字列の一部）。
struct Url<'a> {
    /// `http://` か `https://`（元の表記のまま）
    scheme: &'a str,
    /// 英数字・`-`・`.` だけ
    host: &'a str,
    /// 空か、`/` で始まる
    path: &'a str,
    /// `?` の後
    query: Option<&'a str>,
    /// `#` の後
    fragment: Option<&'a str>,
}

impl<'a> Url<'a> {
    /// `text` の全体が http・https の URL 1つのときだけ分ける。ユーザー名・ポートの付いたものは対象にしない。
    /// `?` より後に ASCII 以外の文字があるもの（`…?s=20を参照` のように文が続いているもの）も対象にしない（URL と一緒に
    /// 文を消さないため）。
    fn parse(text: &'a str) -> Option<Self> {
        if text.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return None;
        }
        let scheme = ["https://", "http://"]
            .iter()
            .find_map(|scheme| text.get(..scheme.len()).filter(|head| head.eq_ignore_ascii_case(scheme)))?;
        let rest = &text[scheme.len()..];
        let (host, rest) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
        if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.') {
            return None;
        }
        let (rest, fragment) = split_at_mark(rest, '#');
        let (path, query) = split_at_mark(rest, '?');
        let is_ascii = |part: Option<&str>| part.is_none_or(str::is_ascii);
        (is_ascii(query) && is_ascii(fragment)).then_some(Self { scheme, host, path, query, fragment })
    }

    /// `?` の後から、名前が `names`・`prefixes`・共通の項目に当たるものを除いたもの。何も残らなければ `None`。
    fn query_without(&self, names: &[&str], prefixes: &[&str]) -> Option<String> {
        let is_removed = |name: &str| {
            names.contains(&name)
                || COMMON_NAMES.contains(&name)
                || prefixes.iter().chain(COMMON_PREFIXES).any(|prefix| name.starts_with(prefix))
        };
        let kept: Vec<&str> =
            self.query?.split('&').filter(|item| !is_removed(item.split('=').next().unwrap_or(item))).collect();
        Some(kept.join("&")).filter(|query| !query.is_empty())
    }

    /// パスと `?` の後を差し替えた URL。
    fn with(&self, path: &str, query: Option<String>) -> String {
        let mut url = [self.scheme, self.host, path].concat();
        for (mark, part) in [('?', query.as_deref()), ('#', self.fragment)] {
            if let Some(part) = part {
                url.push(mark);
                url.push_str(part);
            }
        }
        url
    }
}

/// 最初の `mark` の前と後に分ける。
fn split_at_mark(text: &str, mark: char) -> (&str, Option<&str>) {
    match text.split_once(mark) {
        Some((before, after)) => (before, Some(after)),
        None => (text, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_ON: UrlToolsConfig = UrlToolsConfig { clean_sns: true, clean_shopping: true, clean_video: true };

    /// 短くなる URL と、その結果。
    const CLEANED: &[(&str, &str)] = &[
        // YouTube: 動画・再生位置・再生リスト・コメントは残す
        ("https://youtu.be/dQw4w9WgXcQ?si=AbCdEf", "https://youtu.be/dQw4w9WgXcQ"),
        ("https://youtu.be/dQw4w9WgXcQ?si=AbCdEf&t=43", "https://youtu.be/dQw4w9WgXcQ?t=43"),
        (
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL1&index=2&pp=iAQB&ab_channel=Name&lc=Ug",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL1&index=2&lc=Ug",
        ),
        (
            "https://www.youtube.com/watch?embeds_referring_euri=https%3A%2F%2Fexample.com%2F&v=dQw4w9WgXcQ",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        ),
        ("https://music.youtube.com/watch?v=dQw4w9WgXcQ&si=a#x", "https://music.youtube.com/watch?v=dQw4w9WgXcQ#x"),
        // X（Twitter）: 検索語と並びは残す
        ("https://x.com/user/status/123?s=20&t=AbC", "https://x.com/user/status/123"),
        ("https://twitter.com/user/status/123?ref_src=twsrc%5Etfw", "https://twitter.com/user/status/123"),
        ("https://x.com/search?q=rust&src=typed_query&f=live", "https://x.com/search?q=rust&f=live"),
        // X の投稿のページは、コピーのたびに名前の変わる項目も消す
        ("https://x.com/user/status/123?LW=0AbCdEfGhIjKlMnOpQr&s=20", "https://x.com/user/status/123"),
        ("https://x.com/user/status/123/photo/1?a=0AbCdEfGhIjKlMnOpQr#x", "https://x.com/user/status/123/photo/1#x"),
        ("https://mobile.twitter.com/i/web/status/123?a=b", "https://mobile.twitter.com/i/web/status/123"),
        // Amazon の商品ページ
        (
            "https://www.amazon.co.jp/%E5%95%86%E5%93%81/dp/B0ABCDEFGH/ref=sr_1_1?crid=X&keywords=a&qid=1&th=1#top",
            "https://www.amazon.co.jp/dp/B0ABCDEFGH",
        ),
        ("https://www.amazon.co.jp/商品/dp/4101010137?tag=x-22", "https://www.amazon.co.jp/dp/4101010137"),
        ("https://www.amazon.co.jp/-/en/Name/dp/B0ABCDEFGH/", "https://www.amazon.co.jp/dp/B0ABCDEFGH"),
        ("https://www.amazon.com/gp/product/B0ABCDEFGH?psc=1", "https://www.amazon.com/dp/B0ABCDEFGH"),
        ("https://m.amazon.de/gp/aw/d/B0ABCDEFGH/ref=a", "https://m.amazon.de/dp/B0ABCDEFGH"),
        ("https://amazon.co.jp/dp/B0ABCDEFGH?ref=a", "https://amazon.co.jp/dp/B0ABCDEFGH"),
        ("http://www.amazon.co.jp/dp/B0ABCDEFGH?th=1", "http://www.amazon.co.jp/dp/B0ABCDEFGH"),
        // Amazon のほかのページ
        (
            "https://www.amazon.co.jp/s/ref=nb_sb_noss?__mk_ja_JP=%E3%82%AB&k=usb&rh=n%3A1&crid=A&sprefix=u%2Caps%2C1",
            "https://www.amazon.co.jp/s?k=usb&rh=n%3A1",
        ),
        ("https://www.amazon.co.jp/ref=nav_logo", "https://www.amazon.co.jp/"),
        ("https://www.amazon.co.jp/a/ref=b/ref=c", "https://www.amazon.co.jp/a"),
        ("https://www.amazon.co.jp/dp/B0ABCDEFGH/other/ref=a", "https://www.amazon.co.jp/dp/B0ABCDEFGH/other"),
        // 類似のサイト
        ("https://www.instagram.com/p/AbC/?igsh=x&img_index=2", "https://www.instagram.com/p/AbC/?img_index=2"),
        ("https://www.threads.com/@user/post/AbC?xmt=x", "https://www.threads.com/@user/post/AbC"),
        (
            "https://www.tiktok.com/@user/video/123?is_from_webapp=1&sender_device=pc&share_item_id=1",
            "https://www.tiktok.com/@user/video/123",
        ),
        ("https://www.nicovideo.jp/watch/sm9?ref=search&from=30", "https://www.nicovideo.jp/watch/sm9?from=30"),
        (
            "https://www.bilibili.com/video/BV1xx/?p=2&spm_id_from=333.1&vd_source=a&share_source=copy_web",
            "https://www.bilibili.com/video/BV1xx/?p=2",
        ),
        ("https://www.twitch.tv/videos/123?tt_medium=a&t=1h2m", "https://www.twitch.tv/videos/123?t=1h2m"),
        (
            "https://item.rakuten.co.jp/shop/item/?s-id=a&variantId=b",
            "https://item.rakuten.co.jp/shop/item/?variantId=b",
        ),
        (
            "https://store.shopping.yahoo.co.jp/shop/item.html?sc_i=a",
            "https://store.shopping.yahoo.co.jp/shop/item.html",
        ),
        (
            "https://www.ebay.co.uk/itm/123?_skw=a&itmmeta=b&hash=item1&itmprp=c&var=5",
            "https://www.ebay.co.uk/itm/123?var=5",
        ),
        // 広告・アクセス解析の項目はどの対象のサイトでも消す
        ("https://www.youtube.com/@name?utm_source=a&utm_medium=b&gclid=c&fbclid=d", "https://www.youtube.com/@name"),
        // ホスト名と http(s) の大文字小文字は区別せず、残す部分の表記は変えない。前後の空白は落とす
        ("HTTPS://YouTu.be/dQw4w9WgXcQ?si=a", "HTTPS://YouTu.be/dQw4w9WgXcQ"),
        (" https://youtu.be/dQw4w9WgXcQ?si=a\r\n", "https://youtu.be/dQw4w9WgXcQ"),
        ("https://x.com/search?q=a%20b+c&&s=1&x", "https://x.com/search?q=a%20b+c&&x"),
    ];

    #[test]
    fn clean_removes_only_listed_parts() {
        for (before, after) in CLEANED {
            assert_eq!(clean(before, &ALL_ON).as_deref(), Some(*after), "{before}");
        }
    }

    /// 短くした結果は、もう短くならない。
    #[test]
    fn clean_is_idempotent() {
        for (_, after) in CLEANED {
            assert_eq!(clean(after, &ALL_ON), None, "{after}");
        }
    }

    #[test]
    fn clean_leaves_other_texts() {
        let texts = [
            "",
            "https://",
            "youtu.be/dQw4w9WgXcQ?si=a",
            "ftp://youtu.be/dQw4w9WgXcQ?si=a",
            // URL だけではない
            "動画 https://youtu.be/dQw4w9WgXcQ?si=a",
            "https://youtu.be/dQw4w9WgXcQ?si=a https://youtu.be/dQw4w9WgXcQ?si=b",
            "https://youtu.be/dQw4w9WgXcQ?si=a\nhttps://youtu.be/dQw4w9WgXcQ?si=b",
            "https://x.com/user/status/123?s=20を参照",
            "https://x.com/user/status/123?s=20#メモ",
            "https://www.amazon.co.jp/dp/B0ABCDEFGH/ref=aを参照",
            // 消すものが無い（前後の空白だけでは書き換えない）
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=43",
            " https://youtu.be/dQw4w9WgXcQ ",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&SI=a",
            "https://x.com/user/status/123",
            // X の投稿のページではない
            "https://x.com/user?LW=0AbCdEfGhIjKlMnOpQr",
            "https://x.com/user/status/?LW=0AbCdEfGhIjKlMnOpQr",
            "https://x.com/user/status/abc?LW=0AbCdEfGhIjKlMnOpQr",
            "https://example.com/user/status/123?LW=0AbCdEfGhIjKlMnOpQr",
            // 対象のサイトではない
            "https://example.com/?utm_source=a",
            "https://notyoutube.com/watch?v=a&si=b",
            "https://youtube.com.example.com/watch?v=a&si=b",
            "https://netflix.com/title/1?s=1",
            "https://aws.amazon.com/jp/?ref=a",
            "https://www.amazon.example/dp/B0ABCDEFGH?tag=a",
            // ユーザー名・ポートの付いたもの、ホスト名に使えない文字のあるもの
            "https://user@youtu.be/dQw4w9WgXcQ?si=a",
            "https://youtu.be:443/dQw4w9WgXcQ?si=a",
            r"https://example.com\.youtube.com/watch?si=a",
            // 同じ名前の項目を別の意味で使うもの
            "https://api.bilibili.com/x/space?mid=1",
            "https://api.live.bilibili.com/room/v1/Room/getRoomInfoOld?mid=1",
            "https://x.com/i/redirect?url=a&t=1&cn=b&sig=c",
        ];
        for text in texts {
            assert_eq!(clean(text, &ALL_ON), None, "{text}");
        }
    }

    /// オンにした括りのサイトだけを短くする。
    #[test]
    fn clean_applies_only_to_enabled_groups() {
        let off = UrlToolsConfig::default();
        let sns = UrlToolsConfig { clean_sns: true, ..off };
        let shopping = UrlToolsConfig { clean_shopping: true, ..off };
        let video = UrlToolsConfig { clean_video: true, ..off };
        let groups: [(&UrlToolsConfig, &[&str]); 3] = [
            (
                &sns,
                &[
                    "https://x.com/a?s=1",
                    "https://twitter.com/a?s=1",
                    "https://instagram.com/a?igsh=1",
                    "https://threads.com/a?xmt=1",
                ],
            ),
            (
                &shopping,
                &[
                    "https://www.amazon.co.jp/dp/B0ABCDEFGH?tag=a",
                    "https://www.amazon.co.jp/s?k=a&qid=1",
                    "https://item.rakuten.co.jp/a/b/?s-id=1",
                    "https://store.shopping.yahoo.co.jp/a/b.html?sc_i=1",
                    "https://www.ebay.com/itm/1?hash=1",
                ],
            ),
            (
                &video,
                &[
                    "https://youtu.be/a?si=1",
                    "https://www.nicovideo.jp/watch/sm9?ref=1",
                    "https://www.tiktok.com/@a/video/1?_t=1",
                    "https://www.bilibili.com/video/BV1xx/?vd_source=1",
                    "https://www.twitch.tv/a?tt_medium=1",
                ],
            ),
        ];
        for (owner, urls) in groups {
            for url in urls {
                for config in [&off, &sns, &shopping, &video] {
                    assert_eq!(clean(url, config).is_some(), std::ptr::eq(config, owner), "{url} {config:?}");
                }
            }
        }
    }

    /// 商品番号は、英大文字と数字の10文字。
    #[test]
    fn amazon_product_requires_ten_characters() {
        assert_eq!(amazon_product("/dp/B0ABCDEFGH"), Some("B0ABCDEFGH"));
        for path in ["", "/", "/dp", "/dp/B0ABCDEFG", "/dp/B0ABCDEFGHI", "/dp/b0abcdefgh", "/a/b/dp/B0ABCDEFGH"] {
            assert_eq!(amazon_product(path), None, "{path}");
        }
    }
}
