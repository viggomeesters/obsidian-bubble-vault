//! Quick Bookmark: a URL kept as a new event package whose frontmatter
//! holds the `url` and whose first Activity bubble names it as the source.
//!
//! Nothing here touches the network; the title comes from the caller or is
//! made from the URL's host and path.

use crate::capture::{self, Capture, CaptureError, Extra, Kind};
use crate::date::DateTime;
use crate::frontmatter;
use crate::profile::Profile;
use crate::writeset::Change;

/// The frontmatter key that holds a bookmark's URL.
pub const URL_FIELD: &str = "url";
/// The slug when neither the title nor the URL gives one.
const FALLBACK_SLUG: &str = "bookmark";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark<'a> {
    pub url: &'a str,
    /// The title; `None` (or blank) makes one from the host and path.
    pub title: Option<&'a str>,
    pub at: DateTime,
    pub author: &'a str,
    /// The vault's folder on disk, for the Finder button; `None` when unknown.
    pub base: Option<&'a str>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BookmarkError {
    /// Not an absolute URL (`scheme://…`) on one line without spaces.
    BadUrl(String),
    Capture(CaptureError),
}

impl std::fmt::Display for BookmarkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadUrl(url) => write!(
                f,
                "not a URL: {url:?} (expected scheme://…, without spaces)"
            ),
            Self::Capture(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for BookmarkError {}

/// What planning a bookmark gives: a new note, or the note that already
/// holds the same URL.
#[derive(Debug, PartialEq, Eq)]
pub enum Planned {
    New(Change),
    Existing(String),
}

/// The parts of a URL that matter here.
struct Parts<'a> {
    scheme: &'a str,
    /// User info, host and port.
    authority: &'a str,
    /// Path, query and fragment.
    rest: &'a str,
}

fn parts(url: &str) -> Option<Parts<'_>> {
    let (scheme, after) = url.split_once("://")?;
    let mut chars = scheme.chars();
    let scheme_ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !scheme_ok {
        return None;
    }
    let end = after.find(['/', '?', '#']).unwrap_or(after.len());
    Some(Parts {
        scheme,
        authority: &after[..end],
        rest: &after[end..],
    })
}

/// The URL trimmed, or an error when it is no absolute URL on one line.
pub fn normalize(url: &str) -> Result<&str, BookmarkError> {
    let url = url.trim();
    let bad = || BookmarkError::BadUrl(url.to_string());
    if url.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad());
    }
    let p = parts(url).ok_or_else(bad)?;
    if p.authority.is_empty() && p.rest.trim_matches('/').is_empty() {
        return Err(bad());
    }
    Ok(url)
}

/// The form two URLs are compared in: scheme and host in lowercase, and an
/// empty path the same as `/`. Query and fragment count.
fn key(url: &str) -> String {
    let url = url.trim();
    match parts(url) {
        Some(p) => {
            let rest = if p.rest.is_empty() || p.rest.starts_with(['?', '#']) {
                format!("/{}", p.rest)
            } else {
                p.rest.to_string()
            };
            format!(
                "{}://{}{rest}",
                p.scheme.to_ascii_lowercase(),
                p.authority.to_lowercase()
            )
        }
        None => url.to_string(),
    }
}

/// True when two URLs point to the same thing (see [`key`]).
pub fn same_url(a: &str, b: &str) -> bool {
    key(a) == key(b)
}

/// Decode `%XX` escapes; invalid UTF-8 becomes U+FFFD.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((hi * 16 + lo) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The title made from a URL: its host (without user info, port or a
/// leading `www.`) and decoded path, without query or fragment.
/// `https://www.example.com/blog/post-1/?a=1#top` gives
/// `example.com/blog/post-1`.
pub fn title_from_url(url: &str) -> String {
    let Some(p) = parts(url.trim()) else {
        return String::new();
    };
    let host = p.authority.rsplit('@').next().unwrap_or("");
    let host = if host.starts_with('[') {
        // An IPv6 literal keeps its brackets; only a port after them goes.
        host.split_inclusive(']').next().unwrap_or(host)
    } else {
        host.split(':').next().unwrap_or(host)
    };
    let host = host.strip_prefix("www.").unwrap_or(host).to_lowercase();
    let path_end = p.rest.find(['?', '#']).unwrap_or(p.rest.len());
    let path = percent_decode(&p.rest[..path_end]);
    let path = path.trim_matches('/');
    match (host.is_empty(), path.is_empty()) {
        (_, true) => host,
        (true, false) => path.to_string(),
        (false, false) => format!("{host}/{path}"),
    }
}

/// The note in `notes` (vault-relative path and text) whose frontmatter
/// `url` is the same URL, if any.
pub fn find_existing<'a>(url: &str, notes: &[(&'a str, &str)]) -> Option<&'a str> {
    notes.iter().find_map(|(path, text)| {
        frontmatter::get(text, URL_FIELD)
            .filter(|found| same_url(found, url))
            .map(|_| *path)
    })
}

/// The folder a bookmark made while `from` is open goes in: its wiki (see
/// [`capture::owner`]), else the inbox.
pub fn folder(profile: &Profile, from: Option<&str>) -> String {
    from.and_then(|f| capture::owner(profile, f))
        .unwrap_or_else(|| profile.folders.inbox.clone())
}

/// Plan a bookmark under `parent` (vault-relative, empty for the root).
/// `notes` are the notes already in that folder, to find the same URL;
/// `taken` says whether a package folder exists (a taken name gets `-2`, …).
pub fn plan(
    profile: &Profile,
    bookmark: &Bookmark<'_>,
    parent: &str,
    notes: &[(&str, &str)],
    taken: impl Fn(&str) -> bool,
) -> Result<Planned, BookmarkError> {
    let url = normalize(bookmark.url)?;
    if let Some(path) = find_existing(url, notes) {
        return Ok(Planned::Existing(path.to_string()));
    }
    let made;
    let title = match bookmark.title.map(str::trim) {
        Some(given) if !given.is_empty() => given,
        _ => {
            made = title_from_url(url);
            made.as_str()
        }
    };
    let title = if title.is_empty() { url } else { title };
    let frontmatter = [format!("{URL_FIELD}: {}", frontmatter::yaml_string(url))];
    let request = Capture {
        kind: Kind::Note,
        text: url,
        at: bookmark.at,
        author: bookmark.author,
        base: bookmark.base,
        title: Some(title),
        owner: None,
    };
    capture::plan_with(
        profile,
        &request,
        parent,
        &profile.capture.bookmark_source,
        &Extra {
            frontmatter: &frontmatter,
            fallback_slug: Some(FALLBACK_SLUG),
        },
        taken,
    )
    .map(Planned::New)
    .map_err(BookmarkError::Capture)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bookmark(url: &str) -> Bookmark<'_> {
        Bookmark {
            url,
            title: None,
            at: DateTime::parse("2026-12-02T14:05").unwrap(),
            author: "Alex",
            base: None,
        }
    }

    fn new(planned: Planned) -> (String, String) {
        match planned {
            Planned::New(Change::Create { path, content }) => (path, content),
            other => panic!("expected a new note, got {other:?}"),
        }
    }

    fn inbox(b: &Bookmark<'_>) -> (String, String) {
        new(plan(&Profile::default(), b, "inbox", &[], |_| false).unwrap())
    }

    #[test]
    fn bookmark_is_an_event_with_url_and_a_source_bubble() {
        let (path, content) = inbox(&bookmark("https://www.example.com/blog/post-1"));
        assert_eq!(
            path,
            "inbox/20261202-example-com-blog-post-1/20261202-example-com-blog-post-1.md"
        );
        assert!(content.contains("\ntype: note\n"), "{content}");
        assert!(
            content.contains("\nurl: \"https://www.example.com/blog/post-1\"\n"),
            "{content}"
        );
        assert!(
            content.contains("\ncaptured: \"2026-12-02T14:05\"\n"),
            "{content}"
        );
        assert!(
            content.contains("\nsource: \"Quick Bookmark\"\n"),
            "{content}"
        );
        assert!(
            content.contains("\n# example.com/blog/post-1\n"),
            "{content}"
        );
        assert!(
            content.ends_with(
                "> https://www.example.com/blog/post-1\n>\n> *14:05 · Alex · Quick Bookmark*\n"
            ),
            "{content}"
        );
    }

    #[test]
    fn new_bookmarks_pass_every_check() {
        let p = Profile::default();
        for base in [None, Some("/vault")] {
            let mut b = bookmark("https://example.com/a?b=1#c");
            b.base = base;
            let (path, content) = new(plan(&p, &b, &p.folders.inbox, &[], |_| false).unwrap());
            let found = crate::rules::findings_for(&p, &[(&path, &content)], base);
            assert!(found.is_empty(), "{base:?}: {found:#?}\n{content}");
        }
    }

    #[test]
    fn query_and_fragment_stay_in_the_url_but_not_in_the_slug() {
        let url = "https://Example.com:8443/docs/Guide.html?lang=nl&x=\"y\"#part-2";
        let (path, content) = inbox(&bookmark(url));
        assert_eq!(
            path,
            "inbox/20261202-example-com-docs-guide-html/20261202-example-com-docs-guide-html.md"
        );
        assert!(
            content.contains(
                "\nurl: \"https://Example.com:8443/docs/Guide.html?lang=nl&x=\\\"y\\\"#part-2\"\n"
            ),
            "{content}"
        );
        assert_eq!(title_from_url("https://user@[::1]:80/a/#x"), "[::1]/a");
        assert_eq!(title_from_url("https://example.com/?q=1"), "example.com");
    }

    #[test]
    fn non_ascii_hosts_and_paths_are_folded_into_the_slug() {
        let (path, content) = inbox(&bookmark("https://bücher.example/caf%C3%A9/Straße?q=ü"));
        assert_eq!(
            path,
            "inbox/20261202-bucher-example-cafe-strasse/20261202-bucher-example-cafe-strasse.md"
        );
        assert!(
            content.contains("\n# bücher.example/café/Straße\n"),
            "{content}"
        );
        // Nothing sluggable at all: the package is called bookmark.
        let (path, content) = inbox(&bookmark("https://пример.рф/статья"));
        assert_eq!(path, "inbox/20261202-bookmark/20261202-bookmark.md");
        assert!(content.contains("\n# пример.рф/статья\n"), "{content}");
    }

    #[test]
    fn a_given_title_names_the_note() {
        let mut b = bookmark("https://example.com/x");
        b.title = Some("  Reading list: Rust  ");
        let (path, content) = inbox(&b);
        assert_eq!(
            path,
            "inbox/20261202-reading-list-rust/20261202-reading-list-rust.md"
        );
        assert!(content.contains("\n# Reading list: Rust\n"), "{content}");
        b.title = Some("   ");
        assert!(inbox(&b).0.contains("example-com-x"));
    }

    #[test]
    fn the_same_url_gives_the_existing_note() {
        let note = "---\ntype: note\nurl: \"https://example.com/a?b=1#c\"\n---\n";
        let other = "---\nurl: \"https://example.com/a?b=2\"\n---\n";
        let notes = [("inbox/o/o.md", other), ("inbox/x/x.md", note)];
        let p = Profile::default();
        let planned = plan(
            &p,
            &bookmark(" HTTPS://EXAMPLE.com/a?b=1#c "),
            "inbox",
            &notes,
            |_| false,
        )
        .unwrap();
        assert_eq!(planned, Planned::Existing("inbox/x/x.md".into()));
        // Another fragment or query is another bookmark.
        let planned = plan(
            &p,
            &bookmark("https://example.com/a?b=1"),
            "inbox",
            &notes,
            |_| false,
        )
        .unwrap();
        assert!(matches!(planned, Planned::New(_)));
        assert!(same_url("https://example.com", "https://EXAMPLE.com/"));
        assert!(same_url("https://example.com?q", "https://example.com/?q"));
        assert!(!same_url("https://example.com/A", "https://example.com/a"));
    }

    #[test]
    fn taken_names_get_a_suffix() {
        let (path, _) = new(plan(
            &Profile::default(),
            &bookmark("https://example.com"),
            "dossiers/house",
            &[],
            |p| p == "dossiers/house/20261202-example-com",
        )
        .unwrap());
        assert_eq!(
            path,
            "dossiers/house/20261202-example-com-2/20261202-example-com-2.md"
        );
    }

    #[test]
    fn refuses_what_is_no_url() {
        for bad in [
            "",
            "   ",
            "example.com",
            "https://exa mple.com",
            "https://a\nb",
            "1http://x",
            "https://",
            "mailto:someone",
        ] {
            assert!(
                matches!(
                    plan(&Profile::default(), &bookmark(bad), "inbox", &[], |_| false),
                    Err(BookmarkError::BadUrl(_))
                ),
                "{bad:?}"
            );
        }
        assert!(normalize("file:///tmp/a.pdf").is_ok());
    }

    #[test]
    fn folder_follows_the_open_wiki() {
        let p = Profile::default();
        assert_eq!(folder(&p, None), "inbox");
        assert_eq!(
            folder(&p, Some("dossiers/house/house.md")),
            "dossiers/house"
        );
        assert_eq!(folder(&p, Some("dossiers/dossiers.md")), "inbox");
    }

    #[test]
    fn source_label_comes_from_the_profile() {
        let p = Profile::from_toml("[capture]\nbookmark_source = \"Link\"").unwrap();
        let (_, content) = new(
            plan(&p, &bookmark("https://example.com"), "inbox", &[], |_| {
                false
            })
            .unwrap(),
        );
        assert!(content.contains("\nsource: \"Link\"\n"), "{content}");
        assert!(content.contains("*14:05 · Alex · Link*"), "{content}");
    }
}
