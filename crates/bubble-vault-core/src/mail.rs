//! Mail exports as raw packages. `bvault raw adopt` recognises an `.eml`
//! file with a `Message-ID` and lands it as a raw package holding the
//! original (byte for byte), its attachments and a manifest
//! ([`MANIFEST_SCHEMA`]) that records the message id, the sent date with its
//! offset, the subject and every file with its size and SHA-256.
//!
//! The core stays pure: [`parse`] reads the mail from bytes, [`plan`] plans
//! the package from digests the caller computed, and [`validate`] checks a
//! manifest against digests the caller looks up. Other Rust tools can use
//! [`read_manifest`] and [`validate`] as a library; `bvault check` runs them
//! as the rule `mail-manifest` ([`check`]).

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::date::{Date, DateTime};
use crate::frontmatter::{self, yaml_string};
use crate::links::link_to;
use crate::profile::Profile;
use crate::raw::{self, Origin, Purpose, RawError, Request};
use crate::rules::layers::package_of;
use crate::rules::{EntryKind, Finding, Snapshot, finding, is_skipped, join, split};
use crate::writeset::{Change, WriteSet};

/// The `schema` value of a mail manifest.
pub const MANIFEST_SCHEMA: &str = "bubble-vault.mail-manifest.v1";

/// The rule that validates mail manifests (`bvault check`, report by default).
pub const RULE: &str = "mail-manifest";

/// How deep multipart parts may nest before the mail is refused.
const MAX_DEPTH: usize = 20;

/// The most attachments one mail may have; more is refused as malformed.
pub const MAX_ATTACHMENTS: usize = 1000;

// ---------------------------------------------------------------------------
// Parsing a mail

/// A parsed mail export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mail {
    pub meta: Meta,
    pub attachments: Vec<Attachment>,
}

/// What the manifest and the package note record about a mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    /// The `Message-ID` header as written, such as `<a1@example.test>`.
    pub message_id: String,
    /// The `Date` header as `YYYY-MM-DDTHH:MM:SS+HH:MM`.
    pub date: String,
    /// The decoded subject; empty when the mail has none.
    pub subject: String,
}

/// One attachment, decoded from its transfer encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    /// The file name from the mail, made safe for the vault.
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailError {
    NoMessageId,
    NoDate,
    BadDate(String),
    Malformed(String),
}

impl std::fmt::Display for MailError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoMessageId => write!(f, "the mail has no Message-ID header"),
            Self::NoDate => write!(f, "the mail has no Date header"),
            Self::BadDate(d) => write!(
                f,
                "the mail's Date header has no date with an offset: {d:?}"
            ),
            Self::Malformed(m) => write!(f, "the mail could not be read: {m}"),
        }
    }
}

impl std::error::Error for MailError {}

/// True for a file `raw adopt` treats as a mail export: an `.eml` file whose
/// headers hold a `Message-ID`.
pub fn is_mail_export(name: &str, bytes: &[u8]) -> bool {
    name.to_ascii_lowercase().ends_with(".eml")
        && header(&headers(split_head(strip_bom(bytes)).0), "message-id")
            .is_some_and(|id| !id.trim().is_empty())
}

/// Read a mail export: its metadata and its attachments.
pub fn parse(bytes: &[u8]) -> Result<Mail, MailError> {
    let (head, body) = split_head(strip_bom(bytes));
    let fields = headers(head);
    let message_id = header(&fields, "message-id")
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
        .ok_or(MailError::NoMessageId)?;
    let date = header(&fields, "date").ok_or(MailError::NoDate)?;
    let date = parse_date(date).ok_or_else(|| MailError::BadDate(date.to_string()))?;
    let subject = header(&fields, "subject")
        .map(|s| decode_words(s).trim().to_string())
        .unwrap_or_default();
    let mut attachments = Vec::new();
    walk(&fields, body, &mut attachments, 0)?;
    // Names are unique within the mail.
    let mut names = Namer::default();
    for a in &mut attachments {
        a.name = names.take(&a.name);
    }
    Ok(Mail {
        meta: Meta {
            message_id,
            date,
            subject,
        },
        attachments,
    })
}

fn strip_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)
}

/// Header block and body, split at the first empty line.
fn split_head(bytes: &[u8]) -> (&[u8], &[u8]) {
    let mut start = 0;
    while start < bytes.len() {
        let end = bytes[start..]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |i| start + i + 1);
        let line = &bytes[start..end];
        let bare = line
            .strip_suffix(b"\n")
            .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
            .unwrap_or(line);
        if bare.is_empty() {
            return (&bytes[..start], &bytes[end..]);
        }
        start = end;
    }
    (bytes, &[])
}

/// Text of bytes: UTF-8 when valid, else Latin-1.
fn text_of(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
    }
}

/// Unfolded header fields with lowercase names.
fn headers(head: &[u8]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text_of(head).split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.starts_with([' ', '\t']) {
            if let Some((_, value)) = out.last_mut() {
                value.push_str(line);
            }
        } else if let Some((name, value)) = line.split_once(':') {
            out.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    out
}

fn header<'a>(fields: &'a [(String, String)], name: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
}

/// Decode RFC 2047 encoded words (`=?utf-8?B?…?=`); whitespace between two
/// encoded words is dropped. Unknown charsets stay as written.
pub fn decode_words(text: &str) -> String {
    let mut out = String::new();
    let mut space = String::new();
    let mut after_word = false;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some((decoded, len)) = encoded_word(rest) {
            if !after_word {
                out.push_str(&space);
            }
            space.clear();
            out.push_str(&decoded);
            after_word = true;
            rest = &rest[len..];
            continue;
        }
        if c.is_whitespace() {
            space.push(c);
        } else {
            out.push_str(&space);
            space.clear();
            out.push(c);
            after_word = false;
        }
        rest = &rest[c.len_utf8()..];
    }
    out.push_str(&space);
    out
}

fn encoded_word(text: &str) -> Option<(String, usize)> {
    let inner = text.strip_prefix("=?")?;
    let q1 = inner.find('?')?;
    let charset = &inner[..q1];
    let after = &inner[q1 + 1..];
    let q2 = after.find('?')?;
    let encoding = &after[..q2];
    let data = &after[q2 + 1..];
    let end = data.find("?=")?;
    let data = &data[..end];
    if charset.is_empty() || charset.contains(char::is_whitespace) || data.contains(' ') {
        return None;
    }
    let bytes = match encoding {
        "B" | "b" => base64(data.as_bytes()).ok()?,
        "Q" | "q" => q_decode(data),
        _ => return None,
    };
    let decoded = decode_charset(charset, &bytes)?;
    Some((decoded, 2 + q1 + 1 + q2 + 1 + end + 2))
}

/// Text in a charset this module knows: UTF-8, ASCII and Latin-1 (also for
/// Windows-1252).
fn decode_charset(charset: &str, bytes: &[u8]) -> Option<String> {
    let charset = charset
        .split('*')
        .next()
        .unwrap_or(charset)
        .to_ascii_lowercase();
    match charset.as_str() {
        "utf-8" | "utf8" | "us-ascii" | "ascii" => Some(String::from_utf8_lossy(bytes).into()),
        "iso-8859-1" | "latin1" | "iso-8859-15" | "windows-1252" | "cp1252" => {
            Some(bytes.iter().map(|b| char::from(*b)).collect())
        }
        _ => None,
    }
}

fn hex_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// The `Q` encoding of encoded words: `_` is a space, `=XX` a byte.
fn q_decode(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'_' => out.push(b' '),
            b'=' if i + 2 < bytes.len() => {
                match (hex_value(bytes[i + 1]), hex_value(bytes[i + 2])) {
                    (Some(h), Some(l)) => {
                        out.push(h * 16 + l);
                        i += 2;
                    }
                    _ => out.push(b'='),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    out
}

/// Quoted-printable body text: soft line breaks removed, `=XX` decoded.
fn quoted_printable(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'=' {
            if bytes[i + 1..].starts_with(b"\r\n") {
                i += 3;
                continue;
            }
            if bytes[i + 1..].starts_with(b"\n") {
                i += 2;
                continue;
            }
            if i + 2 < bytes.len()
                && let (Some(h), Some(l)) = (hex_value(bytes[i + 1]), hex_value(bytes[i + 2]))
            {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// Standard base64; whitespace is skipped, padding is optional.
fn base64(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0;
    let mut padded = false;
    for &b in bytes {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                padded = true;
                continue;
            }
            b' ' | b'\t' | b'\r' | b'\n' => continue,
            other => return Err(format!("invalid base64 byte 0x{other:02x}")),
        };
        if padded {
            return Err("base64 data after padding".into());
        }
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

/// A structured header value: the lowercase main value and its parameters
/// (lowercase names, quotes removed, RFC 2231 values and continuations
/// joined and decoded).
fn structured(value: &str) -> (String, BTreeMap<String, String>) {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for c in value.chars() {
        if escaped {
            current.push(c);
            escaped = false;
        } else if quoted && c == '\\' {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
        } else if c == ';' && !quoted {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    parts.push(current);
    let main = parts[0].trim().to_ascii_lowercase();
    // name → (section, extended, value)
    let mut raw: BTreeMap<String, Vec<(u32, bool, String)>> = BTreeMap::new();
    for part in &parts[1..] {
        let Some((name, value)) = part.split_once('=') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim().to_string();
        let (name, extended) = match name.strip_suffix('*') {
            Some(n) => (n.to_string(), true),
            None => (name, false),
        };
        let (base, section) = match name.rsplit_once('*') {
            Some((b, n)) if n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty() => {
                (b.to_string(), n.parse().unwrap_or(0))
            }
            _ => (name, 0),
        };
        raw.entry(base)
            .or_default()
            .push((section, extended, value));
    }
    let mut params = BTreeMap::new();
    for (name, mut sections) in raw {
        sections.sort_by_key(|(n, extended, _)| (*n, !*extended));
        sections.dedup_by_key(|(n, _, _)| *n);
        let mut charset = None;
        let mut bytes = Vec::new();
        for (i, (_, extended, value)) in sections.iter().enumerate() {
            if *extended {
                let mut value = value.as_str();
                if i == 0 {
                    let mut fields = value.splitn(3, '\'');
                    if let (Some(cs), Some(_lang), Some(rest)) =
                        (fields.next(), fields.next(), fields.next())
                    {
                        charset = Some(cs.to_string());
                        value = rest;
                    }
                }
                bytes.extend(percent_decode(value));
            } else {
                bytes.extend(value.as_bytes());
            }
        }
        let text = match &charset {
            Some(cs) if !cs.is_empty() => {
                decode_charset(cs, &bytes).unwrap_or_else(|| String::from_utf8_lossy(&bytes).into())
            }
            _ => String::from_utf8_lossy(&bytes).into(),
        };
        params.insert(name, text);
    }
    (main, params)
}

fn percent_decode(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_value(bytes[i + 1]), hex_value(bytes[i + 2]))
        {
            out.push(h * 16 + l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// Collect the attachments of one MIME entity.
fn walk(
    fields: &[(String, String)],
    body: &[u8],
    out: &mut Vec<Attachment>,
    depth: usize,
) -> Result<(), MailError> {
    if depth > MAX_DEPTH {
        return Err(MailError::Malformed("parts nest too deep".into()));
    }
    let (kind, type_params) = structured(header(fields, "content-type").unwrap_or("text/plain"));
    if kind.starts_with("multipart/") {
        let boundary = type_params
            .get("boundary")
            .filter(|b| !b.is_empty())
            .ok_or_else(|| MailError::Malformed(format!("{kind} without a boundary")))?;
        for part in multipart(body, boundary) {
            let (head, part_body) = split_head(part);
            walk(&headers(head), part_body, out, depth + 1)?;
        }
        return Ok(());
    }
    let (disposition, disp_params) =
        structured(header(fields, "content-disposition").unwrap_or(""));
    let name = disp_params
        .get("filename")
        .or_else(|| type_params.get("name"))
        .map(|n| decode_words(n));
    let attached = disposition == "attachment" || name.is_some();
    if !attached {
        return Ok(());
    }
    if out.len() >= MAX_ATTACHMENTS {
        return Err(MailError::Malformed(format!(
            "more than {MAX_ATTACHMENTS} attachments"
        )));
    }
    let encoding = header(fields, "content-transfer-encoding")
        .unwrap_or("7bit")
        .trim()
        .to_ascii_lowercase();
    let bytes = match encoding.as_str() {
        "base64" => base64(body).map_err(MailError::Malformed)?,
        "quoted-printable" => quoted_printable(body),
        _ => body.to_vec(),
    };
    let fallback = if kind == "message/rfc822" {
        format!("message-{}.eml", out.len() + 1)
    } else {
        format!("attachment-{}", out.len() + 1)
    };
    out.push(Attachment {
        name: safe_name(name.as_deref().unwrap_or(""), &fallback),
        bytes,
    });
    Ok(())
}

/// The parts of a multipart body, without the line break before each
/// delimiter.
fn multipart<'a>(body: &'a [u8], boundary: &str) -> Vec<&'a [u8]> {
    let delimiter = format!("--{boundary}");
    let mut parts = Vec::new();
    let mut start: Option<usize> = None;
    let mut pos = 0;
    while pos < body.len() {
        let end = body[pos..]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(body.len(), |i| pos + i + 1);
        let line = &body[pos..end];
        let trimmed = text_of(line);
        let trimmed = trimmed.trim_end();
        let close = trimmed == format!("{delimiter}--");
        if trimmed == delimiter || close {
            if let Some(s) = start {
                let mut part = &body[s..pos];
                part = part.strip_suffix(b"\n").unwrap_or(part);
                part = part.strip_suffix(b"\r").unwrap_or(part);
                parts.push(part);
            }
            if close {
                return parts;
            }
            start = Some(end);
        }
        pos = end;
    }
    // A body without the closing delimiter keeps its last part.
    if let Some(s) = start {
        parts.push(&body[s..]);
    }
    parts
}

/// A file name safe in the vault: the last path part, without control or
/// format characters (such as U+202E), without characters other systems or
/// wiki links refuse, not hidden, without trailing dots or spaces, and not a
/// reserved Windows device name. A Markdown attachment gets an extra `.txt`
/// (see [`inert_name`]).
fn safe_name(name: &str, fallback: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = last
        .chars()
        .filter(|c| !is_format_char(*c))
        .map(|c| {
            if c.is_control()
                || matches!(
                    c,
                    ':' | '*' | '?' | '"' | '<' | '>' | '|' | '[' | ']' | '#' | '^'
                )
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' '])
        .trim()
        .to_string();
    if clean.is_empty() {
        return inert_name(fallback);
    }
    let stem = clean.split('.').next().unwrap_or("").trim_end();
    let reserved = matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
    ) || (stem.len() == 4
        && ["COM", "LPT"]
            .iter()
            .any(|p| stem.get(..3).is_some_and(|s| s.eq_ignore_ascii_case(p)))
        && matches!(stem.as_bytes().get(3), Some(b'1'..=b'9')));
    let clean = if reserved { format!("_{clean}") } else { clean };
    inert_name(&clean)
}

/// Unicode format characters (general category Cf): invisible marks such as
/// the bidi overrides that can disguise a file name.
fn is_format_char(c: char) -> bool {
    matches!(
        c as u32,
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    )
}

/// A Markdown attachment (`.md`, `.markdown`) with an extra `.txt`, so it
/// is kept as a file and does not become a note with the sender's
/// frontmatter.
pub fn inert_name(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower.ends_with(".md") || lower.ends_with(".markdown") {
        format!("{name}.txt")
    } else {
        name.to_string()
    }
}

/// Hands out names that are unique without regard to case: `name`, or
/// `name-2.ext`, `name-3.ext` … Each name keeps its own counter, so many
/// equal names stay linear.
#[derive(Default)]
struct Namer {
    taken: HashSet<String>,
    next: HashMap<String, u32>,
}

impl Namer {
    /// Mark `name` as used without handing it out.
    fn reserve(&mut self, name: &str) {
        self.taken.insert(name.to_lowercase());
    }

    fn take(&mut self, name: &str) -> String {
        let lower = name.to_lowercase();
        if self.taken.insert(lower.clone()) {
            return name.to_string();
        }
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
            _ => (name, String::new()),
        };
        let n = self.next.entry(lower).or_insert(2);
        loop {
            let candidate = format!("{stem}-{n}{ext}");
            *n += 1;
            if self.taken.insert(candidate.to_lowercase()) {
                return candidate;
            }
        }
    }
}

/// An RFC 5322 date (`Mon, 30 Nov 2026 14:05:00 +0100`) as
/// `2026-11-30T14:05:00+01:00`. `None` without a valid date, time or offset.
pub fn parse_date(text: &str) -> Option<String> {
    // Drop comments such as `(CET)`.
    let mut plain = String::new();
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            c if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    let mut tokens: Vec<&str> = plain
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .collect();
    if tokens
        .first()
        .is_some_and(|t| t.chars().all(char::is_alphabetic))
    {
        tokens.remove(0);
    }
    let [day, month, year, time, zone, ..] = tokens.as_slice() else {
        return None;
    };
    let day: u32 = day.parse().ok()?;
    let month = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ]
    .iter()
    .position(|m| month.to_ascii_lowercase().starts_with(m))? as u32
        + 1;
    let year: i32 = match year.parse::<i32>().ok()? {
        y if year.len() == 2 && y < 50 => 2000 + y,
        y if year.len() <= 3 => 1900 + y,
        y => y,
    };
    Date::new(year, month, day).ok()?;
    let mut clock = time.split(':');
    let hour: u32 = clock.next()?.parse().ok()?;
    let minute: u32 = clock.next()?.parse().ok()?;
    let second: u32 = clock.next().map_or(Some(0), |s| s.parse().ok())?;
    if clock.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let offset = match *zone {
        z if (z.starts_with('+') || z.starts_with('-'))
            && z.len() == 5
            && z[1..].chars().all(|c| c.is_ascii_digit()) =>
        {
            let hours: u32 = z[1..3].parse().ok()?;
            let minutes: u32 = z[3..5].parse().ok()?;
            if hours > 23 || minutes > 59 {
                return None;
            }
            format!("{}{hours:02}:{minutes:02}", &z[..1])
        }
        z => match z.to_ascii_uppercase().as_str() {
            "UT" | "UTC" | "GMT" | "Z" => "+00:00".into(),
            "EST" => "-05:00".into(),
            "EDT" => "-04:00".into(),
            "CST" => "-06:00".into(),
            "CDT" => "-05:00".into(),
            "MST" => "-07:00".into(),
            "MDT" => "-06:00".into(),
            "PST" => "-08:00".into(),
            "PDT" => "-07:00".into(),
            _ => return None,
        },
    };
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}{offset}"
    ))
}

/// True for `YYYY-MM-DDTHH:MM:SS±HH:MM` with a valid date and time.
pub fn is_offset_date(text: &str) -> bool {
    let b = text.as_bytes();
    if b.len() != 25 {
        return false;
    }
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    let shape = digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && b[10] == b'T'
        && digits(11..13)
        && b[13] == b':'
        && digits(14..16)
        && b[16] == b':'
        && digits(17..19)
        && matches!(b[19], b'+' | b'-')
        && digits(20..22)
        && b[22] == b':'
        && digits(23..25);
    let num = |r: std::ops::Range<usize>| text[r].parse::<u32>().unwrap_or(99);
    shape
        && Date::parse(&text[..10]).is_ok()
        && num(11..13) < 24
        && num(14..16) < 60
        && num(17..19) <= 60
        && num(20..22) < 24
        && num(23..25) < 60
}

// ---------------------------------------------------------------------------
// The manifest

/// The size and SHA-256 (lowercase hex) of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Digest {
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The mail export itself.
    Original,
    Attachment,
}

impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Attachment => "attachment",
        }
    }
}

/// One file of the package, by its path inside the package folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestFile {
    pub name: String,
    pub role: Role,
    pub digest: Digest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub meta: Meta,
    pub files: Vec<ManifestFile>,
}

impl Manifest {
    /// The original mail's entry.
    pub fn original(&self) -> Option<&ManifestFile> {
        self.files.iter().find(|f| f.role == Role::Original)
    }

    /// The manifest as TOML, the way [`read_manifest`] reads it back.
    pub fn render(&self) -> String {
        let s = |text: &str| toml::Value::String(text.to_string()).to_string();
        let mut out = format!(
            "schema = {}\nmessage_id = {}\ndate = {}\nsubject = {}\n",
            s(MANIFEST_SCHEMA),
            s(&self.meta.message_id),
            s(&self.meta.date),
            s(&self.meta.subject)
        );
        for f in &self.files {
            out.push_str(&format!(
                "\n[[files]]\nname = {}\nrole = {}\nsize = {}\nsha256 = {}\n",
                s(&f.name),
                s(f.role.as_str()),
                f.digest.size,
                s(&f.digest.sha256)
            ));
        }
        out
    }
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

/// A path inside the package: `/`-separated, no empty, `.`, `..` or hidden
/// parts.
fn is_package_path(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('\\')
        && name
            .split('/')
            .all(|p| !p.is_empty() && !p.starts_with('.') && p.trim() == p)
}

/// Read a manifest. Every problem with its shape is listed; the files are
/// not looked at (see [`validate`]).
pub fn read_manifest(text: &str) -> Result<Manifest, Vec<String>> {
    let table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| vec![format!("not TOML: {}", e.message())])?;
    let mut problems = Vec::new();
    let string = |key: &str, problems: &mut Vec<String>| -> String {
        match table.get(key) {
            Some(toml::Value::String(s)) => s.clone(),
            Some(_) => {
                problems.push(format!("{key} must be a string"));
                String::new()
            }
            None => {
                problems.push(format!("{key} is missing"));
                String::new()
            }
        }
    };
    let schema = string("schema", &mut problems);
    if !schema.is_empty() && schema != MANIFEST_SCHEMA {
        problems.push(format!("schema is {schema:?}, not {MANIFEST_SCHEMA:?}"));
    }
    let message_id = string("message_id", &mut problems);
    if table.contains_key("message_id") && message_id.trim().is_empty() {
        problems.push("message_id is empty".into());
    }
    let date = string("date", &mut problems);
    if table.contains_key("date") && !is_offset_date(&date) {
        problems.push(format!(
            "date {date:?} is not YYYY-MM-DDTHH:MM:SS with an offset such as +01:00"
        ));
    }
    let subject = string("subject", &mut problems);
    for key in table.keys() {
        if !["schema", "message_id", "date", "subject", "files"].contains(&key.as_str()) {
            problems.push(format!("unknown key {key}"));
        }
    }
    let mut files = Vec::new();
    match table.get("files") {
        Some(toml::Value::Array(items)) => {
            for (i, item) in items.iter().enumerate() {
                let n = i + 1;
                let Some(entry) = item.as_table() else {
                    problems.push(format!("files #{n} is not a table"));
                    continue;
                };
                for key in entry.keys() {
                    if !["name", "role", "size", "sha256"].contains(&key.as_str()) {
                        problems.push(format!("files #{n}: unknown key {key}"));
                    }
                }
                let name = entry.get("name").and_then(|v| v.as_str()).unwrap_or("");
                if !is_package_path(name) {
                    problems.push(format!(
                        "files #{n}: name {name:?} is not a path inside the package"
                    ));
                }
                let role = match entry.get("role").and_then(|v| v.as_str()) {
                    Some("original") => Role::Original,
                    Some("attachment") => Role::Attachment,
                    other => {
                        problems.push(format!(
                            "files #{n}: role {other:?} is not \"original\" or \"attachment\""
                        ));
                        Role::Attachment
                    }
                };
                let size = match entry.get("size").and_then(|v| v.as_integer()) {
                    Some(s) if s >= 0 => s as u64,
                    _ => {
                        problems.push(format!("files #{n}: size is not a number of bytes"));
                        0
                    }
                };
                let sha256 = entry.get("sha256").and_then(|v| v.as_str()).unwrap_or("");
                if !is_sha256(sha256) {
                    problems.push(format!(
                        "files #{n}: sha256 is not 64 lowercase hex characters"
                    ));
                }
                files.push(ManifestFile {
                    name: name.to_string(),
                    role,
                    digest: Digest {
                        size,
                        sha256: sha256.to_string(),
                    },
                });
            }
        }
        Some(_) => problems.push("files must be a list of [[files]] tables".into()),
        None => problems.push("files is missing".into()),
    }
    let originals = files.iter().filter(|f| f.role == Role::Original).count();
    if table.contains_key("files") && originals != 1 {
        problems.push(format!(
            "files must hold exactly one original, not {originals}"
        ));
    }
    let mut seen = HashSet::new();
    for f in &files {
        if !f.name.is_empty() && !seen.insert(f.name.to_lowercase()) {
            problems.push(format!("{} is listed more than once", f.name));
        }
    }
    if problems.is_empty() {
        Ok(Manifest {
            meta: Meta {
                message_id,
                date,
                subject,
            },
            files,
        })
    } else {
        Err(problems)
    }
}

/// Every problem with a manifest: its shape, and each listed file that is
/// missing or whose size or SHA-256 differs. `digest` looks a file up by
/// its path inside the package; `None` means it does not exist.
pub fn validate(text: &str, digest: impl Fn(&str) -> Option<Digest>) -> Vec<String> {
    let manifest = match read_manifest(text) {
        Ok(m) => m,
        Err(problems) => return problems,
    };
    let mut problems = Vec::new();
    for f in &manifest.files {
        match digest(&f.name) {
            None => problems.push(format!("{} is missing", f.name)),
            Some(found) if found.size != f.digest.size => problems.push(format!(
                "{} has {} bytes, the manifest says {}",
                f.name, found.size, f.digest.size
            )),
            Some(found) if found.sha256 != f.digest.sha256 => {
                problems.push(format!("{} differs from its SHA-256", f.name))
            }
            Some(_) => {}
        }
    }
    problems
}

/// Whether a mail is already in the vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Existing {
    New,
    /// A manifest with this message id and the same original bytes.
    Same(String),
    /// A manifest with this message id but other bytes.
    Conflict(String),
}

/// Look `message_id` up in `manifests` (vault path, text). Manifests that
/// cannot be read are skipped; the rule reports them.
pub fn existing<'a>(
    manifests: impl IntoIterator<Item = (&'a str, &'a str)>,
    message_id: &str,
    original: &Digest,
) -> Existing {
    let mut conflict = None;
    for (path, text) in manifests {
        let Ok(m) = read_manifest(text) else {
            continue;
        };
        if m.meta.message_id != message_id {
            continue;
        }
        match m.original() {
            Some(f) if f.digest == *original => return Existing::Same(path.to_string()),
            _ => conflict = conflict.or(Some(path.to_string())),
        }
    }
    conflict.map_or(Existing::New, Existing::Conflict)
}

// ---------------------------------------------------------------------------
// The rule

/// The manifest candidates of the vault: files named `mail.manifest`
/// inside a raw package, not hidden, ignored or in the templates folder.
/// [`check`] keeps only the mail manifests among them
/// ([`is_mail_manifest`]).
pub fn manifest_paths(profile: &Profile, snapshot: &Snapshot) -> Vec<String> {
    snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .filter(|e| split(&e.path).1 == profile.mail.manifest)
        .filter(|e| !is_skipped(&e.path, &profile.folders.ignore) && !profile.is_template(&e.path))
        .filter(|e| matches!(package_of(profile, &e.path), Some(Some(_))))
        .map(|e| e.path.clone())
        .collect()
}

/// True when the file at `path` (text `text`) is a mail manifest: it
/// declares [`MANIFEST_SCHEMA`], or the folder note of its package has the
/// profile's message id field. Other `manifest.toml` files in raw packages
/// belong to someone else and are not checked.
pub fn is_mail_manifest(profile: &Profile, snapshot: &Snapshot, path: &str, text: &str) -> bool {
    let declares = text
        .parse::<toml::Table>()
        .ok()
        .and_then(|t| t.get("schema").and_then(|v| v.as_str().map(str::to_string)))
        .is_some_and(|schema| schema == MANIFEST_SCHEMA);
    declares
        || match package_of(profile, path) {
            Some(Some((_, note))) => snapshot.notes.get(&note).is_some_and(|text| {
                frontmatter::get(text, &profile.mail.message_id_field)
                    .is_some_and(|id| !id.trim().is_empty())
            }),
            _ => false,
        }
}

/// The rule `mail-manifest`: one finding per mail manifest in `manifests`
/// (vault path, text) with every problem [`validate`] finds. Files that are
/// not mail manifests ([`is_mail_manifest`]) are skipped. `digest` looks a
/// file up by its vault path.
pub fn check(
    profile: &Profile,
    snapshot: &Snapshot,
    manifests: &BTreeMap<String, String>,
    digest: impl Fn(&str) -> Option<Digest>,
) -> Vec<Finding> {
    manifests
        .iter()
        .filter(|(path, text)| is_mail_manifest(profile, snapshot, path, text))
        .filter_map(|(path, text)| {
            let folder = split(path).0;
            let problems = validate(text, |name| digest(&join(folder, name)));
            if problems.is_empty() {
                return None;
            }
            finding(
                profile,
                RULE,
                path.clone(),
                None,
                format!("mail manifest: {}", problems.join("; ")),
                None,
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Planning the package

/// One part to put in the package with its digest for the manifest.
#[derive(Debug, Clone, Copy)]
pub struct Part<'a> {
    /// How the file arrives: [`Origin::Copied`] for text,
    /// [`Origin::External`] for a staged copy outside the vault.
    pub origin: Origin<'a>,
    pub digest: &'a Digest,
}

#[derive(Debug, Clone, Copy)]
pub struct MailRequest<'a> {
    /// The topic folder (or its raw folder), or the inbox.
    pub topic: &'a str,
    /// The original mail export.
    pub original: Part<'a>,
    pub meta: &'a Meta,
    pub attachments: &'a [Part<'a>],
    /// What `source` records: the original path or a URI.
    pub source: &'a str,
    pub at: DateTime,
    pub author: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailPlanned {
    pub raw: raw::Planned,
    /// The manifest's vault path.
    pub manifest: String,
    /// Where each attachment ends up, in the order of the request.
    pub attachments: Vec<String>,
}

fn origin_name<'a>(origin: &Origin<'a>) -> &'a str {
    match *origin {
        Origin::Moved { from } => split(from).1,
        Origin::Copied { name, .. } | Origin::External { name, .. } => name,
    }
}

/// Plan a mail package: the raw package of `raw adopt` (folder note, the
/// original, a bubble with `layers.adopt_bubble`), the message fields in the
/// folder note, the attachments and the manifest.
pub fn plan(
    profile: &Profile,
    snapshot: &Snapshot,
    ids: &[String],
    request: &MailRequest<'_>,
) -> Result<MailPlanned, RawError> {
    let inbox = profile.folders.inbox.trim_matches('/');
    let topic = raw::topic_of(profile, request.topic);
    let in_inbox = topic == inbox;
    let code = in_inbox.then_some(profile.mail.inbox_code.as_str());
    // An inbox without a folder note has nowhere to put the bubble.
    let topic_note = join(&topic, &format!("{}.md", split(&topic).1));
    let mut quiet;
    let raw_profile = if in_inbox && !snapshot.notes.contains_key(&topic_note) {
        quiet = profile.clone();
        quiet.layers.adopt_bubble = false;
        &quiet
    } else {
        profile
    };
    let planned = raw::plan(
        raw_profile,
        snapshot,
        ids,
        &Request {
            topic: request.topic,
            origin: request.original.origin,
            source: request.source,
            purpose: Purpose::Adopt,
            at: request.at,
            author: request.author,
            code,
        },
    )?;
    let package = split(&planned.path).0.to_string();
    let manifest_path = join(&package, &profile.mail.manifest);
    let folder = if profile.mail.attachments.is_empty() {
        package.clone()
    } else {
        join(&package, &profile.mail.attachments)
    };
    let mut names = Namer::default();
    for p in [&planned.path, &planned.file, &manifest_path] {
        names.reserve(split(p).1);
    }
    if folder == package {
        names.reserve(&profile.mail.attachments);
    }
    if request.attachments.len() > MAX_ATTACHMENTS {
        return Err(RawError::Other(format!(
            "more than {MAX_ATTACHMENTS} attachments"
        )));
    }
    let mut changes = planned.plan.changes.clone();
    let mut files = vec![ManifestFile {
        name: split(&planned.file).1.to_string(),
        role: Role::Original,
        digest: request.original.digest.clone(),
    }];
    let mut placed = Vec::new();
    for (i, part) in request.attachments.iter().enumerate() {
        let name = names.take(&safe_name(
            origin_name(&part.origin),
            &format!("attachment-{}", i + 1),
        ));
        let path = join(&folder, &name);
        changes.push(match part.origin {
            Origin::Copied { content, .. } => Change::Create {
                path: path.clone(),
                content: content.to_string(),
            },
            Origin::External {
                from, size, sha256, ..
            } => Change::Copy {
                from: from.to_string(),
                to: path.clone(),
                size,
                sha256: sha256.to_string(),
            },
            Origin::Moved { .. } => {
                return Err(RawError::Other(
                    "an attachment must come from the mail, not from the vault".into(),
                ));
            }
        });
        files.push(ManifestFile {
            name: path[package.len() + 1..].to_string(),
            role: Role::Attachment,
            digest: part.digest.clone(),
        });
        placed.push(path);
    }
    let manifest = Manifest {
        meta: request.meta.clone(),
        files,
    };
    changes.push(Change::Create {
        path: manifest_path.clone(),
        content: manifest.render(),
    });

    // The folder note gets the message fields and a link to every part.
    let Some(Change::Create { content, .. }) = changes.first_mut() else {
        return Err(RawError::Other(
            "the package note is not planned first".into(),
        ));
    };
    let mut text = content.clone();
    let fields = [
        (&profile.mail.message_id_field, &request.meta.message_id),
        (&profile.mail.date_field, &request.meta.date),
        (&profile.mail.subject_field, &request.meta.subject),
    ];
    for (key, value) in fields {
        text = frontmatter::set(&text, key, Some(&yaml_string(value)))
            .map_err(|e| RawError::Other(e.to_string()))?;
    }
    {
        let all: Vec<&str> = snapshot
            .entries
            .iter()
            .map(|e| e.path.as_str())
            .chain(placed.iter().map(String::as_str))
            .chain([
                planned.path.as_str(),
                planned.file.as_str(),
                manifest_path.as_str(),
            ])
            .collect();
        let mut lines: Vec<String> = placed
            .iter()
            .map(|p| format!("- [[{}]]", link_to(&all, p)))
            .collect();
        lines.push(format!("- [[{}]]", link_to(&all, &manifest_path)));
        let block = lines.join("\n");
        // After the embed of the original, before anything the rules added.
        let embed_end = text
            .find(&format!("[[{}]]\n", link_to(&all, &planned.file)))
            .map(|i| i + link_to(&all, &planned.file).len() + 5);
        text = match embed_end {
            Some(end) => format!("{}\n{block}\n{}", &text[..end], &text[end..]),
            None => format!("{}\n{block}\n", text.trim_end_matches('\n')),
        };
    }
    *content = text;
    Ok(MailPlanned {
        raw: raw::Planned {
            plan: WriteSet { changes },
            ..planned
        },
        manifest: manifest_path,
        attachments: placed,
    })
}

#[cfg(test)]
mod tests;
