//! End-to-end tests for `bvault task …` and `bvault move`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vault(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bvault-tasks-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (path, text) in files {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn bvault(v: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bvault"))
        .args(args)
        .args(["--vault", v.to_str().unwrap()])
        .output()
        .unwrap()
}

fn ok(out: &Output) -> String {
    assert!(out.status.success(), "{out:?}");
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn read(v: &Path, rel: &str) -> String {
    fs::read_to_string(v.join(rel)).unwrap()
}

const TASK: &str = "---\ntype: task\nstatus: \"🔴 to-do\"\n---\n\n# Roof\n";
const TASK_PATH: &str = "inbox/20261201-roof/20261201-roof.md";

#[test]
fn status_and_dates_edit_the_note() {
    let v = vault("status", &[(TASK_PATH, TASK)]);
    ok(&bvault(
        &v,
        &[
            "task",
            "status",
            "in-progress",
            "--note",
            TASK_PATH,
            "--reason",
            "Ladder found",
            "--at",
            "2026-12-02T10:00",
        ],
    ));
    let note = read(&v, TASK_PATH);
    assert!(note.contains("status: \"🟠 in progress\"\n"), "{note}");
    assert!(
        note.contains("> Status: 🔴 to-do → 🟠 in progress\n>\n> Ladder found\n"),
        "{note}"
    );
    // The same status again reconfirms it with a bubble.
    ok(&bvault(
        &v,
        &[
            "task",
            "status",
            "in-progress",
            "--note",
            TASK_PATH,
            "--at",
            "2026-12-02T11:00",
        ],
    ));
    let note = read(&v, TASK_PATH);
    assert!(note.contains("> Status stays 🟠 in progress\n"), "{note}");

    ok(&bvault(
        &v,
        &[
            "task",
            "today",
            "--note",
            TASK_PATH,
            "--today",
            "2026-12-02",
        ],
    ));
    ok(&bvault(
        &v,
        &[
            "task",
            "deadline",
            "--note",
            TASK_PATH,
            "--date",
            "2026-12-09",
        ],
    ));
    let note = read(&v, TASK_PATH);
    assert!(
        note.contains("work_date: 2026-12-02\ndue: 2026-12-09\n---"),
        "{note}"
    );
    assert!(note.contains("> Deadline: 2026-12-09\n"), "{note}");
    ok(&bvault(
        &v,
        &[
            "task", "plan", "--note", TASK_PATH, "--clear", "--reason", "Later",
        ],
    ));
    let note = read(&v, TASK_PATH);
    assert!(!note.contains("work_date"), "{note}");
    assert!(
        note.contains("> Plan cleared (was 2026-12-02)\n>\n> Later\n"),
        "{note}"
    );
    let both = bvault(
        &v,
        &[
            "task",
            "plan",
            "--note",
            TASK_PATH,
            "--clear",
            "--date",
            "2026-12-03",
        ],
    );
    assert!(!both.status.success());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn from_note_creates_a_task_next_to_the_package() {
    let source = "inbox/20261201-call/20261201-call.md";
    let v = vault(
        "from",
        &[(source, "# Call\n\n- [ ] Send the quote\nother\n")],
    );
    let out = ok(&bvault(
        &v,
        &[
            "task",
            "from-note",
            "--note",
            source,
            "--lines",
            "3-3",
            "--at",
            "2026-12-02T11:00",
        ],
    ));
    let task = out.trim();
    assert_eq!(
        task,
        "inbox/20261202-send-the-quote/20261202-send-the-quote.md"
    );
    let text = read(&v, task);
    assert!(
        text.contains("> Send the quote\n>\n> From [[20261201-call]]\n"),
        "{text}"
    );
    assert_eq!(
        read(&v, source),
        "# Call\n\n- [[20261202-send-the-quote]]\nother\n"
    );
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn move_takes_the_package_folder_and_updates_links() {
    let pkg = "inbox/20261201-call/20261201-call.md";
    let v = vault(
        "move",
        &[
            (pkg, "# Call\n"),
            ("inbox/20261201-call/scan.pdf", "x"),
            (
                "dossiers/house/house.md",
                "# House\n\n[[inbox/20261201-call/20261201-call]]\n",
            ),
        ],
    );
    let dry = ok(&bvault(
        &v,
        &[
            "move",
            "--note",
            pkg,
            "--to",
            "dossiers/house",
            "--plain",
            "--dry-run",
        ],
    ));
    assert!(dry.contains("would"), "{dry}");
    assert!(v.join(pkg).exists());
    ok(&bvault(
        &v,
        &["move", "--note", pkg, "--to", "dossiers/house", "--plain"],
    ));
    // --plain moves the folder as it is: no bubble.
    assert_eq!(
        read(&v, "dossiers/house/20261201-call/20261201-call.md"),
        "# Call\n"
    );
    assert!(v.join("dossiers/house/20261201-call/scan.pdf").exists());
    assert!(!v.join("inbox/20261201-call").exists());
    let house = read(&v, "dossiers/house/house.md");
    assert!(!house.contains("inbox/"), "{house}");
    let back = bvault(
        &v,
        &[
            "move",
            "--note",
            "dossiers/house/20261201-call/20261201-call.md",
            "--to",
            "dossiers/house",
            "--plain",
        ],
    );
    assert!(!back.status.success());
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn without_note_the_plugin_gets_a_link() {
    let v = vault("handoff", &[(TASK_PATH, TASK)]);
    let out = ok(&bvault(
        &v,
        &["task", "status", "done", "--reason", "ok", "--print"],
    ));
    assert!(out.contains("do=task.status&state=done&reason=ok"), "{out}");
    let out = ok(&bvault(&v, &["move", "--to", "dossiers", "--print"]));
    assert!(out.contains("do=note.move&to=dossiers"), "{out}");
    let out = ok(&bvault(&v, &["task", "deadline", "--clear", "--print"]));
    assert!(out.contains("do=task.deadline&clear=1"), "{out}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn move_folder_renames_it_and_updates_links() {
    let v = vault(
        "move-folder",
        &[
            ("dossiers/house/house.md", "---\nid: 01H\n---\n# House\n"),
            (
                "dossiers/house/20261201-call/20261201-call.md",
                "[[house]]\n",
            ),
            ("dossiers/garden/garden.md", "[[dossiers/house/house]]\n"),
            ("inbox/inbox.md", "# Inbox\n"),
        ],
    );
    let dry = ok(&bvault(
        &v,
        &[
            "move",
            "dossiers/house",
            "dossiers/home",
            "--dry-run",
            "--json",
        ],
    ));
    let json: serde_json::Value = serde_json::from_str(&dry).unwrap();
    assert_eq!(json["schema"], "bubble-vault.apply.v1");
    assert_eq!(json["applied"], false);
    // Findings that move along with the folder are not new.
    assert_eq!(json["findings"], serde_json::json!([]), "{json}");
    assert!(v.join("dossiers/house/house.md").exists());

    ok(&bvault(&v, &["move", "dossiers/house", "dossiers/home"]));
    assert_eq!(
        read(&v, "dossiers/home/home.md"),
        "---\nid: 01H\n---\n# House\n"
    );
    assert_eq!(
        read(&v, "dossiers/garden/garden.md"),
        "[[dossiers/home/home]]\n"
    );
    assert_eq!(
        read(&v, "dossiers/home/20261201-call/20261201-call.md"),
        "[[home]]\n"
    );

    // Into an existing folder, like mv; a profile folder cannot move.
    ok(&bvault(&v, &["move", "dossiers/home", "dossiers/garden"]));
    assert!(v.join("dossiers/garden/home/home.md").exists());
    let out = bvault(&v, &["move", "inbox", "x"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn move_folder_updates_bases_canvases_and_asks_for_ignored_folders() {
    let files = [
        ("dossiers/house/house.md", "# House\n"),
        (
            "dossiers/house/tasks.base",
            "filters:\n  and:\n    - file.inFolder(\"dossiers/house\")\n",
        ),
        (
            "boards/house.canvas",
            r#"{"nodes":[{"id":"1","type":"file","file":"dossiers/house/house.md"}]}"#,
        ),
        ("archive/old.md", "[[dossiers/house/house]]\n"),
        (
            ".obsidian/workspace.json",
            r#"{"file":"dossiers/house/house.md"}"#,
        ),
        ("inbox/inbox.md", "# Inbox\n"),
    ];
    let v = vault("move-scope", &files);
    let dry = ok(&bvault(
        &v,
        &[
            "move",
            "dossiers/house",
            "dossiers/home",
            "--dry-run",
            "--json",
            "--allow-findings",
        ],
    ));
    let json: serde_json::Value = serde_json::from_str(&dry).unwrap();
    assert_eq!(json["skipped_links"], serde_json::json!(["archive/old.md"]));
    let out = ok(&bvault(
        &v,
        &[
            "move",
            "dossiers/house",
            "dossiers/home",
            "--allow-findings",
        ],
    ));
    assert!(out.contains("links left in archive/old.md"), "{out}");
    assert_eq!(
        read(&v, "dossiers/home/tasks.base"),
        "filters:\n  and:\n    - file.inFolder(\"dossiers/home\")\n"
    );
    assert_eq!(
        read(&v, "boards/house.canvas"),
        r#"{"nodes":[{"id":"1","type":"file","file":"dossiers/home/home.md"}]}"#
    );
    assert_eq!(read(&v, "archive/old.md"), "[[dossiers/house/house]]\n");
    // Obsidian's own settings are never touched.
    assert_eq!(
        read(&v, ".obsidian/workspace.json"),
        r#"{"file":"dossiers/house/house.md"}"#
    );
    fs::remove_dir_all(&v).unwrap();

    let v = vault("move-scope-ignored", &files);
    ok(&bvault(
        &v,
        &[
            "move",
            "dossiers/house",
            "dossiers/home",
            "--include-ignored",
            "--allow-findings",
        ],
    ));
    assert_eq!(read(&v, "archive/old.md"), "[[dossiers/home/home]]\n");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn package_turns_a_loose_note_into_a_folder() {
    let v = vault(
        "package",
        &[
            ("dossiers/house/house.md", "[[Roof Repair]]\n"),
            ("dossiers/house/Roof Repair.md", "---\nid: 7\n---\nroof\n"),
        ],
    );
    // As a folder note it now needs navigation buttons: a new finding, so
    // it is refused like `apply` unless findings are allowed.
    let refused = bvault(&v, &["package", "dossiers/house/Roof Repair.md"]);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(v.join("dossiers/house/Roof Repair.md").exists());
    let out = ok(&bvault(
        &v,
        &[
            "package",
            "dossiers/house/Roof Repair.md",
            "--allow-findings",
            "--json",
        ],
    ));
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(json["applied"], true);
    assert_eq!(
        read(&v, "dossiers/house/roof-repair/roof-repair.md"),
        "---\nid: 7\n---\nroof\n"
    );
    assert_eq!(read(&v, "dossiers/house/house.md"), "[[roof-repair]]\n");
    let again = bvault(
        &v,
        &["package", "dossiers/house/roof-repair/roof-repair.md"],
    );
    assert_eq!(again.status.code(), Some(2), "{again:?}");
    fs::remove_dir_all(&v).unwrap();
}

const HOUSE: (&str, &str) = (
    "dossiers/house/house.md",
    "---\ncategory: dossier\n---\n\n# House\n",
);
const DOSSIERS: (&str, &str) = (
    "dossiers/dossiers.md",
    "# Dossiers\n\n> [!navigation]\n> - [[house]]\n",
);
const LINKS: (&str, &str) = ("dossiers/house/list.md", "See [[20261201-roof]].\n");

#[test]
fn assign_moves_a_task_into_a_dossier_and_updates_links() {
    let v = vault("assign", &[(TASK_PATH, TASK), HOUSE, DOSSIERS, LINKS]);
    let args = [
        "assign",
        TASK_PATH,
        "dossiers/house",
        "--at",
        "2026-12-02T10:00",
        "--allow-findings",
    ];
    ok(&bvault(&v, &args));
    let moved = "dossiers/house/20261201-roof/20261201-roof.md";
    let note = read(&v, moved);
    assert!(note.contains("> Assigned to [[house]]\n"), "{note}");
    assert!(note.contains("· Assign to dossier*"), "{note}");
    assert!(!v.join("inbox/20261201-roof").exists());
    assert_eq!(read(&v, LINKS.0), LINKS.1, "a short link still resolves");
    // Again: the task is already there.
    let out = bvault(&v, &["assign", moved, "dossiers/house", "--allow-findings"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn assign_with_new_makes_the_dossier_and_a_taken_name_gets_a_suffix() {
    let taken = "dossiers/garden/20261201-roof/20261201-roof.md";
    let v = vault("assign-new", &[(TASK_PATH, TASK), HOUSE, DOSSIERS]);
    let args = [
        "assign",
        TASK_PATH,
        "Garden",
        "--new",
        "--at",
        "2026-12-02T10:00",
        "--allow-findings",
        "--json",
    ];
    let out = ok(&bvault(&v, &args));
    assert!(out.contains("\"applied\":true"), "{out}");
    assert!(v.join("dossiers/garden/garden.md").is_file());
    assert!(read(&v, DOSSIERS.0).contains("garden"), "the tile is added");
    let note = read(&v, taken);
    assert!(note.contains("> Assigned to [[garden]]\n"), "{note}");

    // A second task with the same name lands next to it with -2.
    fs::create_dir_all(v.join("inbox/20261201-roof")).unwrap();
    fs::write(v.join(TASK_PATH), TASK).unwrap();
    let args = ["assign", TASK_PATH, "dossiers/garden", "--allow-findings"];
    ok(&bvault(&v, &args));
    assert!(
        v.join("dossiers/garden/20261201-roof-2/20261201-roof-2.md")
            .is_file()
    );
    assert_eq!(read(&v, taken), note, "the first one is untouched");
    fs::remove_dir_all(&v).unwrap();
}

const GARDEN: (&str, &str) = (
    "dossiers/garden/garden.md",
    "---\ncategory: dossier\n---\n\n# Garden\n",
);

#[test]
fn move_note_on_an_event_goes_into_the_wiki_like_the_plugin() {
    let v = vault(
        "move-owner",
        &[(TASK_PATH, TASK), HOUSE, GARDEN, DOSSIERS, LINKS],
    );
    let args = [
        "move",
        "--note",
        TASK_PATH,
        "--to",
        "dossiers/house",
        "--at",
        "2026-12-02T10:00",
        "--allow-findings",
    ];
    // A dry run writes nothing.
    let mut dry = args.to_vec();
    dry.push("--dry-run");
    let out = ok(&bvault(&v, &dry));
    assert!(out.contains("would"), "{out}");
    assert!(v.join(TASK_PATH).exists());

    let out = ok(&bvault(&v, &args));
    assert!(out.contains("did"), "{out}");
    let moved = "dossiers/house/20261201-roof/20261201-roof.md";
    let note = read(&v, moved);
    assert!(
        note.contains("> Moved from [[inbox]] to [[house]]\n"),
        "{note}"
    );
    assert!(note.contains("· Move note*"), "{note}");
    assert!(note.contains("category: \"dossier-task\"\n"), "{note}");
    assert!(note.contains("[[dossiers/house/house|Back]]"), "{note}");
    assert!(!v.join("inbox/20261201-roof").exists());
    assert_eq!(read(&v, LINKS.0), LINKS.1, "a short link still resolves");

    // On to another wiki, named by its note, with JSON.
    let out = ok(&bvault(
        &v,
        &[
            "move",
            "--note",
            moved,
            "--to",
            "dossiers/garden/garden.md",
            "--at",
            "2026-12-02T11:00",
            "--allow-findings",
            "--json",
        ],
    ));
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(json["applied"], true, "{out}");
    let note = read(&v, "dossiers/garden/20261201-roof/20261201-roof.md");
    assert!(
        note.contains("> Moved from [[house]] to [[garden]]\n"),
        "{note}"
    );
    // Into the wiki it is in already: refused.
    let out = bvault(
        &v,
        &[
            "move",
            "--note",
            "dossiers/garden/20261201-roof/20261201-roof.md",
            "--to",
            "dossiers/garden",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn move_note_on_an_event_refuses_a_folder_that_is_no_wiki() {
    let v = vault(
        "move-no-wiki",
        &[(TASK_PATH, TASK), HOUSE, ("areas/misc/misc.md", "# Misc\n")],
    );
    let out = bvault(&v, &["move", "--note", TASK_PATH, "--to", "areas/misc"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("is not a dossier or contact wiki"), "{err}");
    assert!(err.contains("--plain"), "{err}");
    assert!(v.join(TASK_PATH).exists(), "nothing moved");
    // --plain only goes with --note.
    let out = bvault(&v, &["move", "--to", "areas/misc", "--plain"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("--plain needs --note"));
    // --plain keeps the plain folder move.
    ok(&bvault(
        &v,
        &["move", "--note", TASK_PATH, "--to", "areas/misc", "--plain"],
    ));
    assert_eq!(read(&v, "areas/misc/20261201-roof/20261201-roof.md"), TASK);
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn move_note_on_another_note_keeps_the_folder_move() {
    let v = vault(
        "move-other",
        &[("dossiers/house/notes.md", "# Notes\n"), HOUSE, GARDEN],
    );
    ok(&bvault(
        &v,
        &[
            "move",
            "--note",
            "dossiers/house/notes.md",
            "--to",
            "dossiers/garden",
        ],
    ));
    assert_eq!(read(&v, "dossiers/garden/notes.md"), "# Notes\n");
    fs::remove_dir_all(&v).unwrap();
}

#[test]
fn wait_sets_waiting_and_a_plan_three_workdays_ahead() {
    let v = vault("wait", &[(TASK_PATH, TASK)]);
    ok(&bvault(
        &v,
        &[
            "task",
            "wait",
            "--note",
            TASK_PATH,
            "--today",
            "2026-12-04",
            "--reason",
            "Asked the roofer",
            "--at",
            "2026-12-04T10:00",
        ],
    ));
    let note = read(&v, TASK_PATH);
    assert!(note.contains("status: \"🔵 waiting\"\n"), "{note}");
    assert!(note.contains("work_date: 2026-12-09\n"), "{note}");
    assert!(note.contains("> Asked the roofer\n"), "{note}");
}

#[test]
fn plan_takes_a_relative_date_keyword() {
    let v = vault("plan-keyword", &[(TASK_PATH, TASK)]);
    ok(&bvault(
        &v,
        &[
            "task",
            "plan",
            "--note",
            TASK_PATH,
            "--date",
            "next-monday",
            "--today",
            "2026-12-04",
            "--at",
            "2026-12-04T10:00",
        ],
    ));
    assert!(read(&v, TASK_PATH).contains("work_date: 2026-12-07\n"));
    ok(&bvault(
        &v,
        &[
            "task",
            "plan",
            "--note",
            TASK_PATH,
            "--date",
            "next-workday",
            "--today",
            "2026-12-07",
            "--at",
            "2026-12-07T10:00",
        ],
    ));
    assert!(read(&v, TASK_PATH).contains("work_date: 2026-12-08\n"));
}
