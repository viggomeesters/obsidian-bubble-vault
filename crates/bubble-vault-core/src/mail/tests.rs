use super::*;
use crate::rules::{Entry, check_all};
use crate::writeset::apply_to_snapshot;

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// A synthetic mail: a text body, a base64 PDF and a quoted-printable note.
const MAIL: &str = "Message-ID: <a1.b2@example.test>\r\n\
Date: Mon, 30 Nov 2026 14:05:00 +0100\r\n\
From: Sender <sender@example.test>\r\n\
Subject: =?utf-8?Q?Offerte_dakwerk_=E2=82=AC?=\r\n \
=?utf-8?B?IHZlcnZvbGc=?=\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"outer\"\r\n\
\r\n\
preamble\r\n\
--outer\r\n\
Content-Type: multipart/alternative; boundary=inner\r\n\
\r\n\
--inner\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Hello.\r\n\
--inner--\r\n\
--outer\r\n\
Content-Type: application/pdf; name=\"ignored.pdf\"\r\n\
Content-Disposition: attachment; filename=\"offer.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0xLjQK\r\n\
AAEC\r\n\
--outer\r\n\
Content-Type: text/plain\r\n\
Content-Disposition: attachment;\r\n \
filename*=utf-8''notes%20%C3%A9.txt\r\n\
Content-Transfer-Encoding: quoted-printable\r\n\
\r\n\
line =C3=A9=\r\n\
end\r\n\
--outer\r\n\
Content-Type: application/octet-stream\r\n\
Content-Disposition: attachment; filename=\"../offer.pdf\"\r\n\
\r\n\
x\r\n\
--outer--\r\n";

#[test]
fn parses_metadata_and_attachments() {
    let mail = parse(MAIL.as_bytes()).unwrap();
    assert_eq!(mail.meta.message_id, "<a1.b2@example.test>");
    assert_eq!(mail.meta.date, "2026-11-30T14:05:00+01:00");
    assert_eq!(mail.meta.subject, "Offerte dakwerk € vervolg");
    let names: Vec<&str> = mail.attachments.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["offer.pdf", "notes é.txt", "offer-2.pdf"]);
    let mut pdf = b"%PDF-1.4\n".to_vec();
    pdf.extend([0, 1, 2]);
    assert_eq!(mail.attachments[0].bytes, pdf);
    assert_eq!(mail.attachments[1].bytes, "line éend".as_bytes());
    assert_eq!(mail.attachments[2].bytes, b"x");
}

#[test]
fn recognises_mail_exports() {
    assert!(is_mail_export("Offer.EML", MAIL.as_bytes()));
    assert!(!is_mail_export("offer.txt", MAIL.as_bytes()));
    assert!(!is_mail_export("plain.eml", b"Subject: hi\n\nbody\n"));
    assert!(!is_mail_export("blank.eml", b"Message-ID:  \n\nbody\n"));
}

#[test]
fn refuses_mails_without_id_or_offset() {
    assert_eq!(
        parse(b"Date: Mon, 30 Nov 2026 14:05:00 +0100\n\nx"),
        Err(MailError::NoMessageId)
    );
    assert_eq!(parse(b"Message-ID: <x@y>\n\nx"), Err(MailError::NoDate));
    assert!(matches!(
        parse(b"Message-ID: <x@y>\nDate: 30 Nov 2026 14:05\n\nx"),
        Err(MailError::BadDate(_))
    ));
}

#[test]
fn dates_keep_their_offset() {
    assert_eq!(
        parse_date("Tue, 1 Dec 2026 08:00:09 -0500 (EST)").as_deref(),
        Some("2026-12-01T08:00:09-05:00")
    );
    assert_eq!(
        parse_date("1 Dec 2026 08:00 GMT").as_deref(),
        Some("2026-12-01T08:00:00+00:00")
    );
    assert_eq!(
        parse_date("01 Feb 26 23:59:59 PST").as_deref(),
        Some("2026-02-01T23:59:59-08:00")
    );
    assert_eq!(parse_date("31 Feb 2026 08:00 +0100"), None);
    assert_eq!(parse_date("1 Dec 2026 25:00 +0100"), None);
    assert_eq!(parse_date("1 Dec 2026 08:00 +01"), None);
    assert_eq!(parse_date("1 Dec 2026 08:00"), None);
    assert!(is_offset_date("2026-12-01T08:00:09-05:00"));
    assert!(!is_offset_date("2026-12-01T08:00:09"));
    assert!(!is_offset_date("2026-13-01T08:00:09+01:00"));
}

#[test]
fn encoded_words_decode() {
    assert_eq!(decode_words("=?ISO-8859-1?Q?caf=E9?= ok"), "café ok");
    assert_eq!(
        decode_words("a =?x-unknown?Q?b?= c"),
        "a =?x-unknown?Q?b?= c"
    );
    assert_eq!(decode_words("plain  text"), "plain  text");
}

fn manifest(files: &[(&str, Role, u64, &str)]) -> String {
    Manifest {
        meta: Meta {
            message_id: "<a1@example.test>".into(),
            date: "2026-11-30T14:05:00+01:00".into(),
            subject: "Offer \"roof\"".into(),
        },
        files: files
            .iter()
            .map(|(name, role, size, sha)| ManifestFile {
                name: (*name).into(),
                role: *role,
                digest: Digest {
                    size: *size,
                    sha256: (*sha).into(),
                },
            })
            .collect(),
    }
    .render()
}

fn digests<'a>(found: &'a [(&'a str, u64, &'a str)]) -> impl Fn(&str) -> Option<Digest> + 'a {
    move |name| {
        found
            .iter()
            .find(|(n, _, _)| *n == name)
            .map(|(_, s, h)| Digest {
                size: *s,
                sha256: (*h).into(),
            })
    }
}

#[test]
fn manifests_round_trip_and_validate() {
    let text = manifest(&[
        ("offer.eml", Role::Original, 10, SHA_A),
        ("attachments/offer.pdf", Role::Attachment, 3, SHA_B),
    ]);
    let read = read_manifest(&text).unwrap();
    assert_eq!(read.meta.subject, "Offer \"roof\"");
    assert_eq!(read.original().unwrap().name, "offer.eml");
    let good = [
        ("offer.eml", 10, SHA_A),
        ("attachments/offer.pdf", 3, SHA_B),
    ];
    assert!(validate(&text, digests(&good)).is_empty());

    let tampered = [("offer.eml", 10, SHA_B)];
    assert_eq!(
        validate(&text, digests(&tampered)),
        [
            "offer.eml differs from its SHA-256",
            "attachments/offer.pdf is missing"
        ]
    );
    let resized = [
        ("offer.eml", 11, SHA_A),
        ("attachments/offer.pdf", 3, SHA_B),
    ];
    assert_eq!(
        validate(&text, digests(&resized)),
        ["offer.eml has 11 bytes, the manifest says 10"]
    );
}

#[test]
fn malformed_manifests_list_every_problem() {
    let text = "schema = \"other\"\ndate = \"2026-11-30\"\nextra = 1\n\n\
        [[files]]\nname = \"../x\"\nrole = \"copy\"\nsize = -1\nsha256 = \"ABC\"\n";
    let problems = validate(text, |_| None);
    assert_eq!(
        problems,
        [
            "schema is \"other\", not \"bubble-vault.mail-manifest.v1\"",
            "message_id is missing",
            "date \"2026-11-30\" is not YYYY-MM-DDTHH:MM:SS with an offset such as +01:00",
            "subject is missing",
            "unknown key extra",
            "files #1: name \"../x\" is not a path inside the package",
            "files #1: role Some(\"copy\") is not \"original\" or \"attachment\"",
            "files #1: size is not a number of bytes",
            "files #1: sha256 is not 64 lowercase hex characters",
            "files must hold exactly one original, not 0",
        ]
    );
    assert_eq!(validate("= nope", |_| None).len(), 1);
    let twice = manifest(&[
        ("a.eml", Role::Original, 1, SHA_A),
        ("A.eml", Role::Attachment, 1, SHA_A),
    ]);
    assert_eq!(
        validate(&twice, |_| None)[0],
        "A.eml is listed more than once"
    );
}

#[test]
fn existing_tells_same_from_conflict() {
    let one = manifest(&[("offer.eml", Role::Original, 10, SHA_A)]);
    let same = digest(10, SHA_A);
    let other = digest(10, SHA_B);
    let list = [("p/raw/x/manifest.toml", one.as_str()), ("bad", "= nope")];
    assert_eq!(
        existing(list, "<a1@example.test>", &same),
        Existing::Same("p/raw/x/manifest.toml".into())
    );
    assert_eq!(
        existing(list, "<a1@example.test>", &other),
        Existing::Conflict("p/raw/x/manifest.toml".into())
    );
    assert_eq!(existing(list, "<zz@example.test>", &same), Existing::New);
}

fn layered(extra: &str) -> Profile {
    Profile::from_toml(&format!(
        "[layers]\nraw = \"raw\"\nwiki = \"wiki\"\nadopt_bubble = true\n{extra}"
    ))
    .unwrap()
}

fn snap(paths: &[&str], notes: &[(&str, &str)]) -> Snapshot {
    Snapshot {
        entries: paths
            .iter()
            .map(|p| match p.strip_suffix('/') {
                Some(folder) => Entry {
                    path: folder.into(),
                    kind: EntryKind::Folder,
                },
                None => Entry {
                    path: (*p).into(),
                    kind: EntryKind::File,
                },
            })
            .collect(),
        notes: notes
            .iter()
            .map(|(p, t)| (p.to_string(), t.to_string()))
            .collect(),
        today: crate::rules::folders::test_day(),
        base: None,
        time: None,
        snippets: Default::default(),
        bases: Default::default(),
        peers: Default::default(),
    }
}

const PROJECT: &str = "---\ncode: HOUSE\n---\n\n# House\n";

fn vault() -> Snapshot {
    snap(
        &[
            "dossiers/",
            "dossiers/house/",
            "dossiers/house/house.md",
            "inbox/",
        ],
        &[("dossiers/house/house.md", PROJECT)],
    )
}

fn meta() -> Meta {
    Meta {
        message_id: "<a1@example.test>".into(),
        date: "2026-11-30T14:05:00+01:00".into(),
        subject: "Roof offer".into(),
    }
}

fn digest(size: u64, sha: &str) -> Digest {
    Digest {
        size,
        sha256: sha.into(),
    }
}

fn request<'a>(
    topic: &'a str,
    meta: &'a Meta,
    original: &'a Digest,
    parts: &'a [Part<'a>],
) -> MailRequest<'a> {
    MailRequest {
        topic,
        original: Part {
            origin: Origin::External {
                name: "Roof offer.eml",
                from: "/staging/Roof offer.eml",
                size: original.size,
                sha256: &original.sha256,
            },
            digest: original,
        },
        meta,
        attachments: parts,
        source: "/staging/Roof offer.eml",
        at: crate::date::DateTime::parse("2026-12-02T09:30").unwrap(),
        author: "Tester",
    }
}

#[test]
fn plans_a_package_with_manifest_and_attachments() {
    let profile = layered("[mail]\nattachments = \"files\"\nsubject_field = \"onderwerp\"\n");
    let snapshot = vault();
    let meta = meta();
    let original = digest(100, SHA_A);
    let pdf = digest(3, SHA_B);
    let txt = digest(5, SHA_A);
    let parts = [
        Part {
            origin: Origin::External {
                name: "offer.pdf",
                from: "/staging/1/offer.pdf",
                size: 3,
                sha256: SHA_B,
            },
            digest: &pdf,
        },
        Part {
            origin: Origin::Copied {
                name: "notes.md",
                content: "hello",
            },
            digest: &txt,
        },
    ];
    let planned = plan(
        &profile,
        &snapshot,
        &[],
        &request("dossiers/house", &meta, &original, &parts),
    )
    .unwrap();
    let pkg = "dossiers/house/raw/roof-offer";
    assert_eq!(planned.raw.id, "HOUSE-R01");
    assert_eq!(planned.raw.file, format!("{pkg}/Roof offer.eml"));
    assert_eq!(planned.manifest, format!("{pkg}/manifest.toml"));
    assert_eq!(
        planned.attachments,
        [
            format!("{pkg}/files/offer.pdf"),
            format!("{pkg}/files/notes.md.txt")
        ]
    );
    let Change::Create { content: note, .. } = &planned.raw.plan.changes[0] else {
        panic!("folder note first");
    };
    assert!(note.contains("message_id: \"<a1@example.test>\""), "{note}");
    assert!(
        note.contains("mail_date: \"2026-11-30T14:05:00+01:00\""),
        "{note}"
    );
    assert!(note.contains("onderwerp: \"Roof offer\""), "{note}");
    assert!(note.contains("- [[offer.pdf]]"), "{note}");
    assert!(note.contains("- [[manifest.toml]]"), "{note}");
    let manifest_text = planned
        .raw
        .plan
        .changes
        .iter()
        .find_map(|c| match c {
            Change::Create { path, content } if *path == planned.manifest => Some(content),
            _ => None,
        })
        .unwrap();
    let m = read_manifest(manifest_text).unwrap();
    assert_eq!(m.meta, meta);
    let names: Vec<&str> = m.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        ["Roof offer.eml", "files/offer.pdf", "files/notes.md.txt"]
    );
    // The planned vault passes the rules, and the bubble lands on the topic.
    let after = apply_to_snapshot(&profile, &snapshot, &planned.raw.plan).unwrap();
    let new: Vec<_> = check_all(&profile, &after)
        .into_iter()
        .filter(|f| f.path.starts_with(pkg))
        .collect();
    assert!(new.is_empty(), "{new:?}");
    assert!(
        planned.raw.plan.changes.iter().any(
            |c| matches!(c, Change::Replace { path, .. } if path == "dossiers/house/house.md")
        )
    );
}

#[test]
fn plans_into_the_inbox_with_the_inbox_code() {
    let profile = layered("");
    let meta = meta();
    let original = digest(100, SHA_A);
    let planned = plan(
        &profile,
        &vault(),
        &["INBOX-R04".to_string()],
        &request("inbox", &meta, &original, &[]),
    )
    .unwrap();
    assert_eq!(planned.raw.id, "INBOX-R05");
    assert_eq!(planned.manifest, "inbox/raw/roof-offer/manifest.toml");
    // No inbox note, so no bubble.
    assert!(
        !planned
            .raw
            .plan
            .changes
            .iter()
            .any(|c| matches!(c, Change::Replace { .. }))
    );
}

#[test]
fn attachment_names_give_way_to_the_package_files() {
    let profile = layered("");
    let meta = meta();
    let original = digest(100, SHA_A);
    let d = digest(1, SHA_B);
    let parts = [
        Part {
            origin: Origin::Copied {
                name: "manifest.toml",
                content: "x",
            },
            digest: &d,
        },
        Part {
            origin: Origin::Copied {
                name: "Roof offer.eml",
                content: "x",
            },
            digest: &d,
        },
    ];
    let planned = plan(
        &profile,
        &vault(),
        &[],
        &request("dossiers/house", &meta, &original, &parts),
    )
    .unwrap();
    let pkg = "dossiers/house/raw/roof-offer";
    assert_eq!(
        planned.attachments,
        [
            format!("{pkg}/manifest-2.toml"),
            format!("{pkg}/Roof offer-2.eml")
        ]
    );
}

#[test]
fn the_rule_reports_broken_manifests_only() {
    let profile = layered("");
    let good = manifest(&[("a.eml", Role::Original, 1, SHA_A)]);
    let mut manifests = BTreeMap::new();
    manifests.insert("d/x/raw/p/manifest.toml".to_string(), good.clone());
    manifests.insert("d/x/raw/q/manifest.toml".to_string(), good);
    let findings = check(&profile, &snap(&[], &[]), &manifests, |path| {
        (path == "d/x/raw/p/a.eml").then(|| digest(1, SHA_A))
    });
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "d/x/raw/q/manifest.toml");
    assert_eq!(findings[0].rule, RULE);
    assert_eq!(findings[0].message, "mail manifest: a.eml is missing");
    assert!(findings[0].fix.is_none());

    let off = layered("[rules]\nmail-manifest = \"off\"\n");
    assert!(check(&off, &snap(&[], &[]), &manifests, |_| None).is_empty());
}

#[test]
fn manifest_paths_are_inside_raw_packages() {
    let profile = layered("");
    let s = snap(
        &[
            "d/x/raw/p/manifest.toml",
            "d/x/raw/manifest.toml",
            "d/x/manifest.toml",
            "d/x/raw/.hidden/manifest.toml",
        ],
        &[],
    );
    assert_eq!(manifest_paths(&profile, &s), ["d/x/raw/p/manifest.toml"]);
}

#[test]
fn offsets_past_23_hours_are_no_date() {
    assert_eq!(parse_date("Mon, 30 Nov 2026 14:05:00 +2500"), None);
    assert_eq!(parse_date("Mon, 30 Nov 2026 14:05:00 -2400"), None);
    assert_eq!(
        parse_date("Mon, 30 Nov 2026 14:05:00 +2359").as_deref(),
        Some("2026-11-30T14:05:00+23:59")
    );
    assert!(matches!(
        parse(b"Message-ID: <x@example.test>\nDate: Mon, 30 Nov 2026 14:05:00 +2500\n\nx"),
        Err(MailError::BadDate(_))
    ));
}

/// A mail with `n` attachments, all named `a.pdf`.
fn many_attachments(n: usize) -> Vec<u8> {
    let mut mail = String::from(
        "Message-ID: <many@example.test>\r\nDate: Mon, 30 Nov 2026 14:05:00 +0100\r\n\
         Content-Type: multipart/mixed; boundary=b\r\n\r\n",
    );
    for _ in 0..n {
        mail.push_str("--b\r\nContent-Disposition: attachment; filename=\"a.pdf\"\r\n\r\nx\r\n");
    }
    mail.push_str("--b--\r\n");
    mail.into_bytes()
}

#[test]
fn equal_names_stay_linear_and_attachments_are_capped() {
    let mut names = Namer::default();
    let taken: Vec<String> = (0..20_000).map(|_| names.take("a.pdf")).collect();
    assert_eq!(taken[0], "a.pdf");
    assert_eq!(taken[1], "a-2.pdf");
    assert_eq!(taken[19_999], "a-20000.pdf");
    // A name already handed out explicitly is skipped.
    let mut names = Namer::default();
    names.reserve("B-2.txt");
    assert_eq!(names.take("b.txt"), "b.txt");
    assert_eq!(names.take("b.txt"), "b-3.txt");

    let mail = parse(&many_attachments(MAX_ATTACHMENTS)).unwrap();
    assert_eq!(mail.attachments.len(), MAX_ATTACHMENTS);
    assert_eq!(mail.attachments[MAX_ATTACHMENTS - 1].name, "a-1000.pdf");
    assert!(matches!(
        parse(&many_attachments(MAX_ATTACHMENTS + 1)),
        Err(MailError::Malformed(_))
    ));
}

#[test]
fn markdown_attachments_are_kept_as_text_files() {
    let mail = "Message-ID: <md@example.test>\r\nDate: Mon, 30 Nov 2026 14:05:00 +0100\r\n\
        Content-Type: multipart/mixed; boundary=b\r\n\r\n\
        --b\r\nContent-Disposition: attachment; filename=\"notes.md\"\r\n\r\n---\r\nid: HOUSE-R01\r\n---\r\n\
        --b\r\nContent-Disposition: attachment; filename=\"Read Me.MARKDOWN\"\r\n\r\nx\r\n\
        --b--\r\n";
    let mail = parse(mail.as_bytes()).unwrap();
    let names: Vec<&str> = mail.attachments.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["notes.md.txt", "Read Me.MARKDOWN.txt"]);
    assert_eq!(inert_name("a.md.txt"), "a.md.txt");
    assert_eq!(inert_name("a.pdf"), "a.pdf");
}

#[test]
fn safe_names_drop_risky_characters() {
    // Four-byte stems with multibyte characters must not panic the reserved-name check.
    assert_eq!(safe_name("éé.txt", "x"), "éé.txt");
    assert_eq!(safe_name("a€.pdf", "x"), "a€.pdf");
    assert_eq!(safe_name("utÒ", "x"), "utÒ");
    assert_eq!(safe_name("a[1]#x^y|z.pdf", "f"), "a_1__x_y_z.pdf");
    assert_eq!(safe_name("invoice\u{202E}fdp.exe", "f"), "invoicefdp.exe");
    assert_eq!(safe_name("a\u{200B}b.txt", "f"), "ab.txt");
    assert_eq!(safe_name("report. . ", "f"), "report");
    assert_eq!(safe_name("../.hidden", "f"), "hidden");
    assert_eq!(safe_name("CON", "f"), "_CON");
    assert_eq!(safe_name("nul.txt", "f"), "_nul.txt");
    assert_eq!(safe_name("Com1.tar.gz", "f"), "_Com1.tar.gz");
    assert_eq!(safe_name("lpt9", "f"), "_lpt9");
    assert_eq!(safe_name("COM0.txt", "f"), "COM0.txt");
    assert_eq!(safe_name("console.txt", "f"), "console.txt");
    assert_eq!(safe_name("\u{202E}. ", "attachment-1"), "attachment-1");
}

#[test]
fn only_mail_manifests_are_checked() {
    let profile = layered("");
    let broken = "schema = \"other.tool.v1\"\nitems = 3\n".to_string();
    let mail_note = "---\nid: X-R01\nmessage_id: \"<a@example.test>\"\n---\n\n# Q\n";
    let plain_note = "---\nid: X-R02\n---\n\n# P\n";
    let s = snap(
        &[],
        &[
            ("d/x/raw/p/p.md", plain_note),
            ("d/x/raw/q/q.md", mail_note),
        ],
    );
    let mut manifests = BTreeMap::new();
    // Another tool's manifest in a package without a message id: skipped.
    manifests.insert("d/x/raw/p/manifest.toml".to_string(), broken.clone());
    // The same text in a mail package: checked.
    manifests.insert("d/x/raw/q/manifest.toml".to_string(), broken);
    // A mail manifest by its schema, in a package without a folder note.
    let good = manifest(&[("a.eml", Role::Original, 1, SHA_A)]);
    manifests.insert("d/x/raw/r/manifest.toml".to_string(), good);
    let findings = check(&profile, &s, &manifests, |_| None);
    let paths: Vec<&str> = findings.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        ["d/x/raw/q/manifest.toml", "d/x/raw/r/manifest.toml"]
    );
    assert!(!is_mail_manifest(
        &profile,
        &s,
        "d/x/raw/p/manifest.toml",
        "not toml ["
    ));
}

#[test]
fn plan_caps_attachments() {
    let profile = layered("");
    let meta = meta();
    let original = digest(100, SHA_A);
    let d = digest(1, SHA_B);
    let parts: Vec<Part<'_>> = (0..=MAX_ATTACHMENTS)
        .map(|_| Part {
            origin: Origin::External {
                name: "a.pdf",
                from: "/staging/a.pdf",
                size: 1,
                sha256: SHA_B,
            },
            digest: &d,
        })
        .collect();
    assert!(
        plan(
            &profile,
            &vault(),
            &[],
            &request("dossiers/house", &meta, &original, &parts)
        )
        .is_err()
    );
}
