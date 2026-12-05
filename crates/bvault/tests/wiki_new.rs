//! End-to-end tests for `bvault wiki new`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROFILE: &str = r#"[folders]
contacts = "contacts"

[layout]
navigation = ["contacts/people"]

[[templates.wiki]]
category = "dossier"
type = "wiki"
folder = "dossiers"
frontmatter = "layer: wiki"
blocks = ["events", "tasks"]

[[templates.wiki]]
category = "person"
type = "entity"
folder = "contacts/people"
frontmatter = """
id: {id}
contact_kind: person
name: {title}"""
blocks = ["events", "tasks", "toc"]
"#;

fn vault(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-wiki-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (path, text) in [
        (".bubble-vault/profile.toml", PROFILE),
        ("contacts/people/people.md", "# People\n\n> [!navigation]\n"),
        ("dossiers/dossiers.md", "# Dossiers\n\n> [!navigation]\n"),
        ("contacts/contacts.md", "# Contacts\n\n> [!navigation]\n"),
        ("inbox/inbox.md", "# Inbox\n"),
        (
            "dossiers/house/house.md",
            "---\ncategory: dossier\n---\n\n# House\n",
        ),
    ] {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    dir
}

fn bvault(v: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args(args)
        .args(["--vault", v.to_str().unwrap(), "--at", "2026-12-03T10:00"])
        .output()
        .unwrap()
}

fn read(v: &Path, rel: &str) -> String {
    fs::read_to_string(v.join(rel)).unwrap()
}

fn id_of(text: &str) -> String {
    text.lines()
        .find_map(|l| l.strip_prefix("id: "))
        .expect("an id")
        .to_string()
}

#[test]
fn makes_a_person_card_with_an_id_bases_and_a_tile() {
    let v = vault("person");
    let out = bvault(
        &v,
        &[
            "wiki",
            "new",
            "Ada",
            "Lovelace",
            "--in",
            "contacts/people/",
            "--json",
        ],
    );
    assert!(out.status.success(), "{out:?}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["schema"], "bubble-vault.apply.v1");
    assert_eq!(json["applied"], true);
    assert_eq!(
        json["findings"],
        serde_json::json!([]),
        "a new wiki passes every check"
    );
    let card = read(&v, "contacts/people/ada-lovelace/ada-lovelace.md");
    assert!(
        card.contains("type: entity\ncategory: \"person\"\n"),
        "{card}"
    );
    assert!(
        card.contains("contact_kind: person\nname: \"Ada Lovelace\"\n"),
        "{card}"
    );
    assert!(card.contains("# Ada Lovelace\n"), "{card}");
    let id = id_of(&card);
    assert_eq!(id.len(), 36, "{id}");
    assert!(
        v.join("contacts/people/ada-lovelace/ada-lovelace-events.base")
            .is_file()
    );
    assert!(
        v.join("contacts/people/ada-lovelace/ada-lovelace-taken.base")
            .is_file()
    );
    assert!(
        read(&v, "contacts/people/people.md")
            .contains("> - [[contacts/people/ada-lovelace/ada-lovelace|Ada Lovelace]]\n")
    );

    // The same name again gets -2 and its own id.
    let out = bvault(
        &v,
        &["wiki", "new", "Ada Lovelace", "--in", "contacts/people"],
    );
    assert!(out.status.success(), "{out:?}");
    let second = read(&v, "contacts/people/ada-lovelace-2/ada-lovelace-2.md");
    assert_ne!(id_of(&second), id, "every card has its own id");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn dry_run_writes_nothing_and_a_dossier_uses_its_template() {
    let v = vault("dossier");
    let before = read(&v, "dossiers/dossiers.md");
    let out = bvault(
        &v,
        &["wiki", "new", "Garden", "--in", "dossiers", "--dry-run"],
    );
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("would create dossiers/garden/garden.md"),
        "{text}"
    );
    assert!(text.contains("would edit dossiers/dossiers.md"), "{text}");
    assert!(!v.join("dossiers/garden").exists());
    assert_eq!(read(&v, "dossiers/dossiers.md"), before);

    let out = bvault(&v, &["wiki", "new", "Garden", "--in", "dossiers"]);
    assert!(out.status.success(), "{out:?}");
    let note = read(&v, "dossiers/garden/garden.md");
    assert!(note.contains("category: \"dossier\"\n"), "{note}");
    assert!(
        !note.contains("\nid: "),
        "the dossier template has no id: {note}"
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn refuses_a_folder_without_a_navigation_page() {
    let v = vault("refuse");
    let cases: [(&[&str], &str); 9] = [
        (
            &["--in", "inbox"],
            "no wiki can be made from inbox/inbox.md",
        ),
        (
            &["--in", "dossiers/house"],
            "no wiki can be made from dossiers/house/house.md",
        ),
        (&["--in", "missing"], "missing/missing.md is missing"),
        (&["--in", "../elsewhere"], "inside the vault"),
        (&["--in", "/dossiers"], "relative to the vault"),
        (&["--in", "missing/deep"], "missing/deep/deep.md is missing"),
        (
            &["--in", "contacts"],
            "would be made in dossiers, not in contacts",
        ),
        (&["--in", "./"], "--in needs a folder"),
        (&[], "--in"),
    ];
    for (extra, message) in cases {
        let mut args = vec!["wiki", "new", "Someone"];
        args.extend_from_slice(extra);
        let out = bvault(&v, &args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(message), "{args:?}: {err}");
    }
    let out = bvault(&v, &["wiki", "new", "--in", "dossiers"]);
    assert_eq!(out.status.code(), Some(2), "a title is required: {out:?}");
    assert!(!v.join("dossiers/someone").exists());

    // ./ and doubled slashes are the same folder.
    let out = bvault(
        &v,
        &["wiki", "new", "Someone", "--in", "./contacts//people"],
    );
    assert!(out.status.success(), "{out:?}");
    assert!(v.join("contacts/people/someone/someone.md").is_file());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn assign_new_refuses_a_nested_dossiers_folder_that_is_no_navigation_page() {
    let dir = std::env::temp_dir().join(format!("bvault-wiki-{}-assign", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (path, text) in [
        (
            ".bubble-vault/profile.toml",
            "[folders]\ndossiers = \"areas/dossiers\"\n",
        ),
        ("areas/areas.md", "# Areas\n\n> [!navigation]\n"),
        ("areas/dossiers/dossiers.md", "# Dossiers\n"),
        ("inbox/inbox.md", "# Inbox\n"),
        (
            "inbox/20261201-roof/20261201-roof.md",
            "---\ntype: event\n---\n\n# Roof\n",
        ),
    ] {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let out = bvault(
        &dir,
        &[
            "assign",
            "inbox/20261201-roof/20261201-roof.md",
            "areas/dossiers/garden",
            "--new",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("no wiki can be made from areas/dossiers/dossiers.md"),
        "{err}"
    );
    assert!(!dir.join("areas/dossiers/garden").exists());
    assert!(dir.join("inbox/20261201-roof/20261201-roof.md").is_file());
    fs::remove_dir_all(&dir).unwrap();
}

const EVENT: &str = "inbox/20261201-call/20261201-call.md";

fn with_event(name: &str) -> PathBuf {
    let v = vault(name);
    fs::create_dir_all(v.join("inbox/20261201-call")).unwrap();
    fs::write(v.join(EVENT), "---\ntype: event\n---\n\n# Call\n").unwrap();
    v
}

#[test]
fn assign_new_with_a_path_makes_the_wiki_at_that_path() {
    let v = with_event("assign-path");
    let out = bvault(
        &v,
        &["assign", EVENT, "contacts/people/ada-lovelace", "--new"],
    );
    assert!(out.status.success(), "{out:?}");
    let card = read(&v, "contacts/people/ada-lovelace/ada-lovelace.md");
    assert!(card.contains("category: \"person\"\n"), "{card}");
    assert!(card.contains("contact_kind: person\n"), "{card}");
    assert_eq!(id_of(&card).len(), 36, "{card}");
    assert!(
        read(&v, "contacts/people/people.md")
            .contains("[[contacts/people/ada-lovelace/ada-lovelace|"),
        "the tile is on the people page"
    );
    let moved = "contacts/people/ada-lovelace/20261201-call/20261201-call.md";
    let note = read(&v, moved);
    assert!(note.contains("> Assigned to [[ada-lovelace]]\n"), "{note}");
    assert!(!v.join("inbox/20261201-call").exists());
    assert!(!v.join("dossiers/contacts-people-ada-lovelace").exists());

    // A last part with a title keeps it; its folder is the slug.
    fs::create_dir_all(v.join("inbox/20261201-call")).unwrap();
    fs::write(v.join(EVENT), "---\ntype: event\n---\n\n# Call\n").unwrap();
    let out = bvault(
        &v,
        &["assign", EVENT, "./contacts/people/Grace Hopper/", "--new"],
    );
    assert!(out.status.success(), "{out:?}");
    let card = read(&v, "contacts/people/grace-hopper/grace-hopper.md");
    assert!(card.contains("name: \"Grace Hopper\"\n"), "{card}");
    assert!(
        v.join("contacts/people/grace-hopper/20261201-call/20261201-call.md")
            .is_file()
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn assign_new_with_a_plain_name_still_makes_a_dossier() {
    let v = with_event("assign-plain");
    let out = bvault(&v, &["assign", EVENT, "Garden", "--new"]);
    assert!(out.status.success(), "{out:?}");
    let wiki = read(&v, "dossiers/garden/garden.md");
    assert!(wiki.contains("category: \"dossier\"\n"), "{wiki}");
    assert!(
        v.join("dossiers/garden/20261201-call/20261201-call.md")
            .is_file()
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn assign_new_refuses_a_path_out_of_the_vault_or_a_taken_name() {
    let v = with_event("assign-escape");
    for (owner, message) in [
        ("../people/eve", "must stay inside the vault"),
        ("contacts/../../eve", "must stay inside the vault"),
        ("/tmp/eve", "relative to the vault"),
        ("C:/eve", "relative to the vault"),
        ("dossiers/house", "would make dossiers/house-2/house-2.md"),
        ("contacts/acme", "would make dossiers/acme/acme.md"),
        ("projects/apollo", "projects/projects.md is missing"),
    ] {
        let out = bvault(&v, &["assign", EVENT, owner, "--new"]);
        assert_eq!(out.status.code(), Some(2), "{owner}: {out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(message), "{owner}: {err}");
    }
    assert!(v.join(EVENT).is_file(), "nothing moved");
    for made in ["dossiers/house-2", "dossiers/acme", "dossiers/eve", "eve"] {
        assert!(!v.join(made).exists(), "{made}");
    }
    assert!(!v.join("contacts/acme").exists());
    fs::remove_dir_all(&v).unwrap();
}
