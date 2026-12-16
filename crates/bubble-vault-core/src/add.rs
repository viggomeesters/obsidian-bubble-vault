//! Add: the next item for the open note. A navigation page gets a new wiki
//! from its wiki template, in its folder when that is a wiki area and in
//! the dossiers folder otherwise (the inbox gets an event), a wiki gets a
//! new event package, and an event gets a new bubble.

use std::collections::BTreeMap;

use crate::capture::{self, Capture, CaptureError, Kind, shorten};
use crate::date::DateTime;
use crate::profile::Profile;
use crate::rules::layout::{NoteKind, note_kind};
use crate::slug::slugify;
use crate::template::{self, within};
use crate::writeset::Change;

/// What Add does for a note.
#[derive(Debug, PartialEq, Eq)]
pub enum Plan {
    /// Add a bubble to the note itself.
    Bubble,
    /// Make these files; `path` is the new note to open. A new wiki also
    /// gets a tile on the navigation page of its folder (`tile`).
    Create {
        path: String,
        changes: Vec<Change>,
        tile: Option<Tile>,
    },
}

/// The tile a new wiki gets: on the navigation page `page`, with `title`.
/// See [`crate::rules::navigation::add_tile`].
#[derive(Debug, PartialEq, Eq)]
pub struct Tile {
    pub page: String,
    pub title: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum AddError {
    /// The note is not a navigation page, wiki or event.
    NotANote,
    Capture(CaptureError),
}

impl std::fmt::Display for AddError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotANote => write!(f, "Add works on a navigation page, wiki or event"),
            Self::Capture(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for AddError {}

/// What Add will make for the note at `path`: "wiki", "event", "bubble",
/// or None.
pub fn target(profile: &Profile, path: &str) -> Option<&'static str> {
    match note_kind(profile, path)? {
        NoteKind::Event | NoteKind::Daily => Some("bubble"),
        // A folder note inside an event package belongs to that event.
        NoteKind::Wiki if !crate::rules::layout::is_wiki(profile, path) => None,
        NoteKind::Wiki => Some("event"),
        NoteKind::Navigation if folder(path) == clean(&profile.folders.inbox) => Some("event"),
        NoteKind::Navigation => Some("wiki"),
    }
}

/// Plan Add for the note at `path`. `text` is the new title (or the first
/// bubble of an event), `id` fills `{id}` in a wiki template, `base` is the
/// vault's folder on disk (for Finder buttons) and `taken` says whether a
/// vault-relative folder already exists.
pub fn plan(
    profile: &Profile,
    path: &str,
    text: &str,
    at: DateTime,
    id: &str,
    base: Option<&str>,
    taken: impl Fn(&str) -> bool,
) -> Result<Plan, AddError> {
    plan_with(profile, path, text, at, id, base, &BTreeMap::new(), taken)
}

/// [`plan`] with `files` (vault path → text): the reference wiki's note and
/// Bases of the wiki template's `bases_from`, so a new wiki gets copies of
/// them (see [`crate::bases::new_wiki`]).
#[allow(clippy::too_many_arguments)]
pub fn plan_with(
    profile: &Profile,
    path: &str,
    text: &str,
    at: DateTime,
    id: &str,
    base: Option<&str>,
    files: &BTreeMap<String, String>,
    taken: impl Fn(&str) -> bool,
) -> Result<Plan, AddError> {
    let here = folder(path);
    let create = |change: Change| {
        Ok(Plan::Create {
            path: change.target().to_string(),
            changes: vec![change],
            tile: None,
        })
    };
    match target(profile, path).ok_or(AddError::NotANote)? {
        "bubble" => Ok(Plan::Bubble),
        "event" => {
            let capture = Capture {
                kind: Kind::Note,
                text,
                at,
                author: &profile.author,
                base,
                title: None,
                owner: None,
            };
            capture::plan_in(
                profile,
                &capture,
                &here,
                &profile.capture.note_source,
                taken,
            )
            .map_err(AddError::Capture)
            .and_then(create)
        }
        _ => wiki(profile, &here, text, at, id, base, files, taken).map_err(AddError::Capture),
    }
}

/// Where a new wiki made from the navigation page in `here` goes: there
/// when it is a wiki area (the dossiers folder, a contacts group, the folder
/// of a wiki template or `layout.add`, a configured navigation folder),
/// else `folders.dossiers`.
fn wiki_parent(profile: &Profile, here: &str) -> String {
    let dossiers = clean(&profile.folders.dossiers);
    let contacts = clean(&profile.folders.contacts);
    let group = here
        .strip_prefix(&format!("{contacts}/"))
        .is_some_and(|g| !contacts.is_empty() && !g.is_empty() && !g.contains('/'));
    let area = within(here, &dossiers)
        || group
        || profile
            .templates
            .wiki
            .iter()
            .any(|t| within(here, &t.folder))
        || profile.layout.add.iter().any(|t| within(here, &t.folder))
        || profile.layout.navigation.iter().any(|n| clean(n) == here);
    if area { here.to_string() } else { dossiers }
}

#[allow(clippy::too_many_arguments)]
fn wiki(
    profile: &Profile,
    here: &str,
    text: &str,
    at: DateTime,
    id: &str,
    base: Option<&str>,
    files: &BTreeMap<String, String>,
    taken: impl Fn(&str) -> bool,
) -> Result<Plan, CaptureError> {
    let title = capture::title(text);
    if title.is_empty() {
        return Err(CaptureError::EmptyText);
    }
    let parent = wiki_parent(profile, here);
    let stem = slugify(&title)
        .map(|s| shorten(&s))
        .unwrap_or_else(|| "wiki".to_string());
    let folder = |name: &str| {
        if parent.is_empty() {
            name.to_string()
        } else {
            format!("{parent}/{name}")
        }
    };
    let name = std::iter::once(stem.clone())
        .chain((2..=999).map(|n| format!("{stem}-{n}")))
        .find(|name| !taken(&folder(name)))
        .ok_or_else(|| CaptureError::NoFreeName(stem.clone()))?;
    let here = folder(&name);
    let path = format!("{here}/{name}.md");
    let content = template::wiki(
        profile,
        &template::Wiki {
            title: &title,
            folder: &here,
            at,
            id,
            base,
        },
    );
    let t = template::wiki_template(profile, &parent, None, None);
    let reference = t
        .and_then(crate::bases::reference_note)
        .and_then(|n| files.get(&n));
    let (content, bases) = crate::bases::new_wiki(
        profile,
        t,
        &here,
        content,
        files,
        reference.map(String::as_str),
    );
    let mut changes = vec![Change::Create {
        path: path.clone(),
        content,
    }];
    changes.extend(bases.into_iter().map(|(file, content)| Change::Create {
        path: format!("{here}/{file}"),
        content,
    }));
    // The folder note of the wiki's folder lists it, when it is a navigation page.
    let page = (!parent.is_empty())
        .then(|| {
            format!(
                "{parent}/{}.md",
                parent.rsplit('/').next().unwrap_or(&parent)
            )
        })
        .filter(|page| note_kind(profile, page) == Some(NoteKind::Navigation));
    Ok(Plan::Create {
        path,
        changes,
        tile: page.map(|page| Tile { page, title }),
    })
}

fn clean(folder: &str) -> String {
    folder
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// The folder of a note's folder: where its siblings live.
fn folder(path: &str) -> String {
    let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
    clean(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at() -> DateTime {
        DateTime::parse("2026-12-02T14:05").unwrap()
    }

    fn created(plan: Plan) -> (String, String) {
        match plan {
            Plan::Create { path, changes, .. } => match &changes[0] {
                Change::Create { content, .. } => (path, content.clone()),
                other => panic!("{other:?}"),
            },
            Plan::Bubble => panic!("expected Create"),
        }
    }

    fn files(plan: Plan) -> Vec<(String, String)> {
        match plan {
            Plan::Create { changes, .. } => changes
                .into_iter()
                .map(|c| match c {
                    Change::Create { path, content } => (path, content),
                    other => panic!("{other:?}"),
                })
                .collect(),
            Plan::Bubble => panic!("expected Create"),
        }
    }

    #[test]
    fn navigation_page_gets_a_new_wiki() {
        let p = Profile::default();
        let (path, content) = created(
            plan(
                &p,
                "dossiers/dossiers.md",
                "Garden",
                at(),
                "x1",
                None,
                |_| false,
            )
            .unwrap(),
        );
        assert_eq!(path, "dossiers/garden/garden.md");
        assert_eq!(
            content,
            "---\ntype: collection\ncategory: \"dossier\"\nstatus: active\nlayer: wiki\ncreated: 2026-12-02\ntitle: \"Garden\"\nobsidianUIMode: preview\ncssclasses: [folder-note, vault-navigation, vault-dashboard, vault-wiki, vault-wiki-direct, vault-wiki-events]\n---\n\n# Garden\n\n> [!navigation|shortcuts]\n> - [[dossiers/dossiers|Back]]\n> - [[garden-events.base#Events|Events →]]\n> - [[garden-taken.base#All tasks|Tasks →]]\n\n> [!info|event-summary] Event notes\n>\n> ![[garden-events.base#Event notes]]\n\n> [!info|event-summary] Tasks\n>\n> ![[garden-taken.base#Task summary]]\n\n> [!navigation|locations]\n\n```wiki-toc\n```\n"
        );
    }

    #[test]
    fn new_wikis_pass_every_check() {
        let p = Profile::from_toml(
            "[layout]\nnavigation = [\"contacts/people\"]\n[[layout.wiki_blocks]]\nfind = \"{name}-events.base\"\ntext = \"![[{name}-events.base]]\"",
        )
        .unwrap();
        for (page, want) in [
            ("dossiers/dossiers.md", "dossiers/garden/garden.md"),
            (
                "contacts/people/people.md",
                "contacts/people/garden/garden.md",
            ),
            // `contacts` itself is no wiki area: the wiki goes to dossiers.
            ("contacts/contacts.md", "dossiers/garden/garden.md"),
            ("areas/areas.md", "dossiers/garden/garden.md"),
        ] {
            let made = files(plan(&p, page, "Garden", at(), "c-1", Some("/v"), |_| false).unwrap());
            let (path, content) = &made[0];
            assert_eq!(path, want);
            assert!(content.contains("![[garden-events.base]]\n"), "{content}");
            let dir = want.rsplit_once('/').unwrap().0;
            assert_eq!(made[1].0, format!("{dir}/garden-events.base"));
            assert_eq!(made[2].0, format!("{dir}/garden-taken.base"));
            let all: Vec<(&str, &str)> =
                made.iter().map(|(p, c)| (p.as_str(), c.as_str())).collect();
            let found = crate::rules::findings_for(&p, &all, Some("/v"));
            assert!(found.is_empty(), "{page}: {found:#?}");
        }
    }

    #[test]
    fn a_new_project_gets_its_meta_bar_and_passes_every_check() {
        let mut p = Profile::default();
        let project = p
            .templates
            .wiki
            .iter_mut()
            .find(|t| t.category == "project");
        project.unwrap().folder = "projects".into();
        let made = files(
            plan(
                &p,
                "projects/projects.md",
                "App",
                at(),
                "c-1",
                Some("/v"),
                |_| false,
            )
            .unwrap(),
        );
        let (path, content) = &made[0];
        assert_eq!(path, "projects/app/app.md");
        assert!(
            content.contains("> - [[app-taken.base#All tasks|Tasks →]]\n\n> [!info|project-meta] Project\n> **Status** active · **Start** 2026-12\n\n> [!info|event-summary]"),
            "{content}"
        );
        assert!(
            content.contains("\nstatus: active\nstart: 2026-12\n"),
            "{content}"
        );
        let all: Vec<(&str, &str)> = made.iter().map(|(p, c)| (p.as_str(), c.as_str())).collect();
        let found = crate::rules::findings_for(&p, &all, Some("/v"));
        assert!(found.is_empty(), "{found:#?}");

        // The bar comes from the frontmatter fields of templates.project_meta.
        let project = p
            .templates
            .wiki
            .iter_mut()
            .find(|t| t.category == "project");
        let project = project.unwrap();
        project.frontmatter = project
            .frontmatter
            .replace("start: {month}", "start: {date}\nkick_off: soon");
        p.templates.project_meta = vec!["start".into(), "client".into(), "kick_off".into()];
        let made = files(
            plan(
                &p,
                "projects/projects.md",
                "Web",
                at(),
                "c-2",
                Some("/v"),
                |_| false,
            )
            .unwrap(),
        );
        assert!(
            made[0].1.contains(
                "> [!info|project-meta] Project\n> **Start** 2026-12-02 · **Kick off** soon\n\n"
            ),
            "{}",
            made[0].1
        );
        let all: Vec<(&str, &str)> = made.iter().map(|(p, c)| (p.as_str(), c.as_str())).collect();
        let found = crate::rules::findings_for(&p, &all, Some("/v"));
        assert!(found.is_empty(), "{found:#?}");
    }

    #[test]
    fn a_new_wiki_gets_one_tile_on_its_navigation_page() {
        use crate::rules::navigation::add_tile;
        let p = Profile::from_toml("[layout]\nnavigation = [\"contacts/people\"]").unwrap();
        let tile = |page: &str| match plan(&p, page, "Garden | Tools", at(), "c-1", None, |_| false)
            .unwrap()
        {
            Plan::Create { tile, path, .. } => (tile, path),
            Plan::Bubble => panic!("expected Create"),
        };
        // From `contacts` the wiki goes to dossiers, so the dossiers page lists it.
        let (t, path) = tile("contacts/contacts.md");
        let t = t.unwrap();
        assert_eq!(t.page, "dossiers/dossiers.md");
        let shortcuts = "> [!navigation|shortcuts]\n> - [[home|Back]]\n";
        let page = format!(
            "# Dossiers\n\n{shortcuts}\n> [!navigation]\n> - [[dossiers/house/house|House]]\n\nText\n"
        );
        let Some(Change::Replace { after, .. }) = add_tile(&t.page, &page, &path, &t.title) else {
            panic!()
        };
        assert_eq!(
            after,
            format!(
                "# Dossiers\n\n{shortcuts}\n> [!navigation]\n> - [[dossiers/house/house|House]]\n> - [[dossiers/garden-tools/garden-tools|Garden - Tools]]\n\nText\n"
            )
        );
        // A second run adds nothing.
        assert_eq!(add_tile(&t.page, &after, &path, &t.title), None);
        // Without a tile block, one is made under the shortcuts.
        let bare = format!("# Dossiers\n\n{shortcuts}");
        let Some(Change::Replace { after, .. }) = add_tile(&t.page, &bare, &path, &t.title) else {
            panic!()
        };
        assert_eq!(
            after,
            format!(
                "# Dossiers\n\n{shortcuts}\n> [!navigation]\n> - [[dossiers/garden-tools/garden-tools|Garden - Tools]]\n"
            )
        );
        // A contacts group that is a navigation page lists its own wikis.
        let (t, _) = tile("contacts/people/people.md");
        assert_eq!(t.unwrap().page, "contacts/people/people.md");
        // An event gets no tile.
        assert!(matches!(
            plan(&p, "dossiers/x/x.md", "Call", at(), "c-1", None, |_| false).unwrap(),
            Plan::Create { tile: None, .. }
        ));
    }

    #[test]
    fn template_is_picked_by_the_longest_folder() {
        let p = Profile::from_toml(
            "[layout]\nnavigation = [\"contacts/people\"]\n[[layout.add]]\nfolder = \"contacts\"\nfrontmatter = \"type: contact\"\n[[layout.add]]\nfolder = \"contacts/people\"\nfrontmatter = \"id: {id}\\ncontact_kind: person\\ncreated: {date}\"",
        )
        .unwrap();
        let (path, content) = created(
            plan(
                &p,
                "contacts/people/people.md",
                "Ada Lane",
                at(),
                "c-7",
                None,
                |_| false,
            )
            .unwrap(),
        );
        assert_eq!(path, "contacts/people/ada-lane/ada-lane.md");
        assert!(
            content.starts_with(
                "---\ntype: entity\ncategory: \"person\"\nid: c-7\ncontact_kind: person\ncreated: 2026-12-02\ncssclasses: [folder-note,"
            ),
            "{content}"
        );
    }

    #[test]
    fn title_placeholders_are_not_filled_twice() {
        let p = Profile::from_toml(
            "[[layout.add]]\nfolder = \"dossiers\"\nfrontmatter = \"name: {title}\"",
        )
        .unwrap();
        let (_, content) = created(
            plan(
                &p,
                "dossiers/dossiers.md",
                "Plan {date}",
                at(),
                "x",
                None,
                |_| false,
            )
            .unwrap(),
        );
        assert!(content.contains("\nname: \"Plan {date}\"\n"), "{content}");
    }

    #[test]
    fn taken_wiki_name_gets_a_suffix() {
        let p = Profile::default();
        let (path, _) = created(
            plan(&p, "dossiers/dossiers.md", "Garden", at(), "", None, |f| {
                f == "dossiers/garden"
            })
            .unwrap(),
        );
        assert_eq!(path, "dossiers/garden-2/garden-2.md");
    }

    #[test]
    fn wiki_gets_an_event_package() {
        let p = Profile::default();
        let (path, content) = created(
            plan(
                &p,
                "dossiers/garden/garden.md",
                "Cut hedge",
                at(),
                "",
                Some("/v"),
                |_| false,
            )
            .unwrap(),
        );
        assert_eq!(
            path,
            "dossiers/garden/20261202-cut-hedge/20261202-cut-hedge.md"
        );
        assert!(content.contains("# Cut hedge"));
        assert!(
            content.contains("> - [[dossiers/garden/garden|Back]]\n> - [Finder](file:///v/dossiers/garden/20261202-cut-hedge)\n"),
            "{content}"
        );
        assert!(content.contains("event_date: 2026-12-02\n"), "{content}");
        let found = crate::rules::findings_for(&p, &[(&path, &content)], Some("/v"));
        assert!(found.is_empty(), "{found:#?}");
    }

    #[test]
    fn inbox_gets_an_event_and_event_gets_a_bubble() {
        let p = Profile::default();
        assert_eq!(target(&p, "inbox/inbox.md"), Some("event"));
        assert_eq!(
            plan(
                &p,
                "dossiers/garden/20261202-cut-hedge/20261202-cut-hedge.md",
                "x",
                at(),
                "",
                None,
                |_| false
            ),
            Ok(Plan::Bubble)
        );
        assert_eq!(target(&p, "dossiers/garden/notes.md"), None);
    }

    #[test]
    fn a_folder_note_inside_an_event_package_gets_no_event() {
        let p = Profile::default();
        assert_eq!(target(&p, "dossiers/house/house.md"), Some("event"));
        let sub = "dossiers/house/20261129-interior/16-kitchen/16-kitchen.md";
        assert_eq!(target(&p, sub), None);
        assert_eq!(
            plan(&p, sub, "x", at(), "", None, |_| false),
            Err(AddError::NotANote)
        );
    }
}
