//! Quick Bookmark: a URL kept as a new event package whose frontmatter
//! holds the `url` and whose first Activity bubble names it as the source.
//!
//! Nothing here touches the network; the title comes from the caller or is
//! made from the URL's host and path.

use crate::capture::{self, Capture, CaptureError, Extra, Kind};
use crate::date::DateTime;
use crate::frontmatter;
use crate::profile::Profile;
use crate::rules::is_skipped;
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
    /// Not an `http(s)://host…` URL on one line without spaces.
    BadUrl(String),
    Capture(CaptureError),
}

impl std::fmt::Display for BookmarkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadUrl(url) => write!(
                f,
                "not a URL: {url:?} (expected http(s)://…, without spaces)"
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

/// The schemes a bookmark may have; anything else (`file:`, `javascript:`,
/// `data:`, …) is refused.
const SCHEMES: [&str; 2] = ["http", "https"];

/// The parts of a URL that matter here.
struct Parts<'a> {
    scheme: &'a str,
    /// User info (`user:pass@`), if any; never stored.
    userinfo: Option<&'a str>,
    /// Host and port.
    host_port: &'a str,
    /// Path, query and fragment.
    rest: &'a str,
}

impl Parts<'_> {
    /// The host without port; an IPv6 literal keeps its brackets.
    fn host(&self) -> &str {
        let hp = self.host_port;
        if hp.starts_with('[') {
            hp.split_inclusive(']').next().unwrap_or(hp)
        } else {
            hp.split(':').next().unwrap_or(hp)
        }
    }

    /// The port after the host, without `:`; empty when there is none.
    fn port(&self) -> &str {
        let after = &self.host_port[self.host().len()..];
        after.strip_prefix(':').unwrap_or(after)
    }

    /// Path, without query and fragment.
    fn path(&self) -> &str {
        let end = self.rest.find(['?', '#']).unwrap_or(self.rest.len());
        &self.rest[..end]
    }
}

fn parts(url: &str) -> Option<Parts<'_>> {
    let (scheme, after) = url.split_once("://")?;
    let mut chars = scheme.chars();
    let scheme_ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !scheme_ok {
        return None;
    }
    // As in browsers (WHATWG), `\` ends the authority like `/` does.
    let end = after.find(['/', '\\', '?', '#']).unwrap_or(after.len());
    let authority = &after[..end];
    let (userinfo, host_port) = match authority.rsplit_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, authority),
    };
    Some(Parts {
        scheme,
        userinfo,
        host_port,
        rest: &after[end..],
    })
}

/// The URL as it is kept: trimmed and without user info (credentials are
/// never stored). An error when it is no `http(s)://host…` URL on one line.
pub fn normalize(url: &str) -> Result<String, BookmarkError> {
    let url = url.trim();
    let bad = || BookmarkError::BadUrl(url.to_string());
    if url.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad());
    }
    let p = parts(url).ok_or_else(bad)?;
    let scheme_ok = SCHEMES.iter().any(|s| p.scheme.eq_ignore_ascii_case(s));
    if !scheme_ok || p.host().is_empty() {
        return Err(bad());
    }
    Ok(match p.userinfo {
        Some(_) => format!("{}://{}{}", p.scheme, p.host_port, p.rest),
        None => url.to_string(),
    })
}

/// The form two URLs are compared in: scheme and host in lowercase, no user
/// info, no default port (`:80`, `:443`), an empty path the same as `/` and
/// a trailing `/` after a path dropped. Query and fragment count.
fn key(url: &str) -> String {
    let url = url.trim();
    let Some(p) = parts(url) else {
        return url.to_string();
    };
    let scheme = p.scheme.to_ascii_lowercase();
    let port = match (scheme.as_str(), p.port()) {
        ("http", "80") | ("https", "443") | (_, "") => String::new(),
        (_, port) => format!(":{port}"),
    };
    let path = p.path();
    let path = match path.trim_end_matches('/') {
        "" => "/",
        trimmed => trimmed,
    };
    format!(
        "{scheme}://{}{port}{path}{}",
        p.host().to_lowercase(),
        &p.rest[p.path().len()..]
    )
}

/// True when two URLs point to the same thing (see [`key`]).
pub fn same_url(a: &str, b: &str) -> bool {
    key(a) == key(b)
}

/// Decode `%XX` escapes; invalid UTF-8 becomes U+FFFD. Control characters
/// are not decoded (`%0A` stays as it is).
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
            && let byte = (hi * 16 + lo) as u8
            && !byte.is_ascii_control()
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// True for characters that are invisible or steer the text: controls and
/// the usual format characters (zero widths, bidi marks and overrides, BOM,
/// soft hyphen).
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{061C}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
        )
}

/// A title on one line: hidden characters (see [`hidden`]) dropped, line
/// breaks and runs of white space as one space, trimmed.
pub fn clean_title(title: &str) -> String {
    let kept: String = title
        .chars()
        .map(|c| {
            if c == '\n' || c == '\r' || c == '\t' {
                ' '
            } else {
                c
            }
        })
        .filter(|c| !hidden(*c))
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The title made from a URL: its host (without user info, port or a
/// leading `www.`) and decoded path, without query or fragment.
/// `https://www.example.com/blog/post-1/?a=1#top` gives
/// `example.com/blog/post-1`. Markdown and HTML markup (`[ ] < > | # ^` and
/// backticks) becomes a space, so the title is plain text.
pub fn title_from_url(url: &str) -> String {
    let Some(p) = parts(url.trim()) else {
        return String::new();
    };
    let host = p.host();
    let host = host.strip_prefix("www.").unwrap_or(host).to_lowercase();
    // An IPv6 literal keeps its brackets; any other markup goes.
    let ipv6 = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .is_some_and(|h| {
            h.chars()
                .all(|c| c.is_ascii_hexdigit() || matches!(c, ':' | '.'))
        });
    let host = if ipv6 { host } else { plain(&host) };
    let path = plain(&percent_decode(p.path()));
    let path = path.trim_matches(['/', '\\', ' ']);
    let title = match (host.is_empty(), path.is_empty()) {
        (_, true) => host,
        (true, false) => path.to_string(),
        (false, false) => format!("{host}/{path}"),
    };
    clean_title(&title)
}

/// The text with Markdown and HTML markup (`[ ] < > | # ^` and backticks)
/// as spaces.
fn plain(text: &str) -> String {
    text.chars()
        .map(|c| {
            if matches!(c, '[' | ']' | '<' | '>' | '|' | '#' | '^' | '`') {
                ' '
            } else {
                c
            }
        })
        .collect()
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

/// Every note in `notes` with the same URL (see [`same_url`]), in path
/// order, for a search over the whole vault. Ignored and hidden folders and
/// templates are left out.
pub fn find_anywhere<'a>(
    profile: &Profile,
    url: &str,
    notes: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<&'a str> {
    let mut found: Vec<&str> = notes
        .into_iter()
        .filter(|(path, _)| {
            path.ends_with(".md")
                && !is_skipped(path, &profile.folders.ignore)
                && !profile.is_template(path)
        })
        .filter(|(_, text)| frontmatter::get(text, URL_FIELD).is_some_and(|f| same_url(&f, url)))
        .map(|(path, _)| path)
        .collect();
    found.sort_unstable();
    found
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
    let url = url.as_str();
    if let Some(path) = find_existing(url, notes) {
        return Ok(Planned::Existing(path.to_string()));
    }
    let title = match bookmark.title.map(clean_title) {
        Some(given) if !given.is_empty() => given,
        _ => title_from_url(url),
    };
    let title = if title.is_empty() { url } else { &title };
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

    #[test]
    fn find_anywhere_skips_ignored_folders_and_templates() {
        let mut profile = Profile::default();
        profile.folders.ignore = vec!["archive".into()];
        profile.folders.templates = "templates".into();
        let notes = [
            ("templates/t.md", "---\nurl: https://example.org/a\n---\n"),
            (".hidden/h.md", "---\nurl: https://example.org/a\n---\n"),
            ("dossiers/b/b.md", "---\nurl: https://Example.org/a/\n---\n"),
            ("archive/a.md", "---\nurl: https://example.org/a\n---\n"),
            ("inbox/c.md", "---\nurl: https://example.org/other\n---\n"),
            (
                "dossiers/a.md",
                "---\nurl: \"https://example.org/a\"\n---\n",
            ),
        ];
        assert_eq!(
            find_anywhere(&profile, "https://example.org/a", notes),
            ["dossiers/a.md", "dossiers/b/b.md"]
        );
    }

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
        assert!(same_url(
            "https://example.com:443/a/",
            "https://example.com/a"
        ));
        assert!(same_url("http://example.com:80", "HTTP://example.com/"));
        assert!(same_url(
            "https://example.com/a/?q=1",
            "https://example.com/a?q=1"
        ));
        assert!(!same_url(
            "https://example.com:80/a",
            "https://example.com/a"
        ));
        assert!(!same_url("http://example.com/a", "https://example.com/a"));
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
            "file:///tmp/a.pdf",
            "javascript://example.com/%0Aalert(1)",
            "JavaScript://x",
            "data://text/html,x",
            "vbscript://x",
            "ftp://example.com/a",
            "https://user@/x",
        ] {
            assert!(
                matches!(
                    plan(&Profile::default(), &bookmark(bad), "inbox", &[], |_| false),
                    Err(BookmarkError::BadUrl(_))
                ),
                "{bad:?}"
            );
        }
        assert_eq!(normalize(" HTTP://x.example ").unwrap(), "HTTP://x.example");
    }

    #[test]
    fn user_info_is_never_stored() {
        let url = "https://alice:s3cret@example.org/a?b=1";
        assert_eq!(normalize(url).unwrap(), "https://example.org/a?b=1");
        let (path, content) = inbox(&bookmark(url));
        assert!(path.ends_with("/20261202-example-org-a.md"), "{path}");
        assert!(!content.contains("alice"), "{content}");
        assert!(!content.contains("s3cret"), "{content}");
        assert!(
            content.contains("\nurl: \"https://example.org/a?b=1\"\n"),
            "{content}"
        );
        assert!(
            content.contains("> https://example.org/a?b=1\n"),
            "{content}"
        );
        // The same page with or without user info is one bookmark.
        let notes = [(
            "inbox/x/x.md",
            "---\nurl: \"https://example.org/a?b=1\"\n---\n",
        )];
        let planned = plan(&Profile::default(), &bookmark(url), "inbox", &notes, |_| {
            false
        });
        assert_eq!(planned, Ok(Planned::Existing("inbox/x/x.md".into())));
    }

    #[test]
    fn a_backslash_ends_the_host() {
        let url = "https://good.example\\@evil.example/x";
        assert!(title_from_url(url).starts_with("good.example/"));
        assert!(normalize(url).unwrap().starts_with("https://good.example"));
        assert!(!same_url(url, "https://evil.example/x"));
    }

    #[test]
    fn derived_titles_are_plain_text_on_one_line() {
        for (url, title) in [
            (
                "https://example.com/a%0D#%20Injected%0D---",
                "example.com/a%0D",
            ),
            (
                "https://example.com/a%0D%23%20Injected%0D---",
                "example.com/a%0D Injected%0D---",
            ),
            ("https://example.com/x%0Ay", "example.com/x%0Ay"),
            ("https://example.com/x%00y%1B%7F", "example.com/x%00y%1B%7F"),
            (
                "https://example.com/%3Cimg%20src=x%20onerror=alert(1)%3E",
                "example.com/img src=x onerror=alert(1)",
            ),
            (
                "https://example.com/%5B%5BSecret%5D%5D",
                "example.com/Secret",
            ),
            (
                "https://example.com/[[Secret]]|a^b`c`",
                "example.com/Secret a b c",
            ),
            (
                "https://example.com/a%E2%80%AEb%E2%80%8Bc",
                "example.com/abc",
            ),
        ] {
            let made = title_from_url(url);
            assert_eq!(made, title, "{url}");
            assert!(!made.contains(['\n', '\r', '\0', '<', '[']), "{url}");
            let (_, content) = inbox(&bookmark(url));
            assert!(
                content.contains(&format!("\n# {title}\n")),
                "{url}\n{content}"
            );
        }
    }

    #[test]
    fn a_given_title_stays_on_one_line() {
        let mut b = bookmark("https://example.com/x");
        b.title = Some("Line one\r\n# Injected\u{0}\u{1B}[31m\u{202E}evil\n---");
        let (_, content) = inbox(&b);
        assert!(
            content.contains("\n# Line one # Injected[31mevil ---\n"),
            "{content}"
        );
        assert!(!content.contains("\n# Injected"), "{content}");
        b.title = Some("\n\u{0}\r");
        assert!(inbox(&b).0.contains("example-com-x"));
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
