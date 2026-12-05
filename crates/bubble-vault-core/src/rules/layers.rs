//! Layer rules for topics with a raw and a wiki layer (`[layers]`).
//!
//! A topic folder is layered when it holds a folder named `layers.raw`.
//! Every entry directly in that raw folder is a raw package: a folder with a
//! folder note of the same name, next to the source files it keeps.
//!
//! - `raw-package`: a loose file directly in a raw folder, or a package
//!   folder without its folder note.
//! - `wiki-raw-link`: a note in a wiki layer links to a file inside a raw
//!   package instead of to the package's folder note. Embeds are left alone.

use std::collections::BTreeMap;

use super::empty_folder::SYSTEM_FILES;
use super::{EntryKind, Finding, Snapshot, finding, is_skipped, join, split};
use crate::links::{LinkIndex, link_to, rewrite_links, wikilinks};
use crate::profile::Profile;
use crate::slug::slugify;
use crate::writeset::{Change, WriteSet};

pub const RAW: &str = "raw-package";
pub const WIKI_RAW: &str = "wiki-raw-link";

/// The raw folders of the vault: folders named `layers.raw` that are not
/// hidden, ignored or templates.
pub fn raw_folders<'a>(profile: &Profile, snapshot: &'a Snapshot) -> Vec<&'a str> {
    if profile.layers.raw.is_empty() {
        return Vec::new();
    }
    snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::Folder)
        .map(|e| e.path.as_str())
        .filter(|p| {
            let (parent, name) = split(p);
            !parent.is_empty()
                && name == profile.layers.raw
                && !is_skipped(p, &profile.folders.ignore)
                && !profile.is_template(p)
        })
        .collect()
}

/// The raw package a vault path lies in, as `(package folder, folder note)`,
/// or `None` when the path is not inside a raw layer. A file directly in a
/// raw folder has no package: `Some(None)`.
pub fn package_of(profile: &Profile, path: &str) -> Option<Option<(String, String)>> {
    if profile.layers.raw.is_empty() {
        return None;
    }
    let parts: Vec<&str> = path.split('/').collect();
    let at = parts
        .iter()
        .take(parts.len().saturating_sub(1))
        .position(|p| *p == profile.layers.raw)
        .filter(|i| *i > 0)?;
    if at + 2 == parts.len() {
        return Some(None);
    }
    let folder = parts[..at + 2].join("/");
    let note = join(&folder, &format!("{}.md", parts[at + 1]));
    Some(Some((folder, note)))
}

/// "my-export" → "My export".
fn title(slug: &str) -> String {
    let words = slug.replace('-', " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let mut out = Vec::new();
    let raws = raw_folders(profile, snapshot);
    if raws.is_empty() {
        return out;
    }
    let taken: std::collections::BTreeSet<String> = snapshot
        .entries
        .iter()
        .map(|e| e.path.to_lowercase())
        .collect();
    let mut children: BTreeMap<&str, Vec<(&str, EntryKind)>> = BTreeMap::new();
    for entry in &snapshot.entries {
        let (parent, name) = split(&entry.path);
        children.entry(parent).or_default().push((name, entry.kind));
    }
    for raw in &raws {
        for &(name, kind) in children.get(raw).map_or(&[][..], Vec::as_slice) {
            if name.starts_with('.') || SYSTEM_FILES.contains(&name) {
                continue;
            }
            let path = join(raw, name);
            match kind {
                EntryKind::File => {
                    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
                    let fix = slugify(stem).and_then(|slug| {
                        let package = join(raw, &slug);
                        if taken.contains(&package.to_lowercase()) {
                            return None;
                        }
                        let note = join(&package, &format!("{slug}.md"));
                        let changes = if name.ends_with(".md") {
                            vec![Change::Rename {
                                from: path.clone(),
                                to: note,
                            }]
                        } else {
                            vec![
                                Change::Create {
                                    path: note,
                                    content: format!("# {}\n\n![[{name}]]\n", title(&slug)),
                                },
                                Change::Rename {
                                    from: path.clone(),
                                    to: join(&package, name),
                                },
                            ]
                        };
                        Some(WriteSet { changes })
                    });
                    out.extend(finding(
                        profile,
                        RAW,
                        &path,
                        None,
                        format!("File sits loose in {raw}/; give it its own raw package."),
                        fix,
                    ));
                }
                EntryKind::Folder => {
                    let own = format!("{name}.md");
                    let inside = children.get(path.as_str()).map_or(&[][..], Vec::as_slice);
                    let used = inside.iter().any(|(n, k)| {
                        *k == EntryKind::File && !n.starts_with('.') && !SYSTEM_FILES.contains(n)
                    });
                    if !used || inside.iter().any(|(n, _)| *n == own) {
                        continue;
                    }
                    let target = join(&path, &own);
                    let fix = (!taken.contains(&target.to_lowercase())).then(|| {
                        WriteSet::single(Change::Create {
                            path: target,
                            content: format!("# {}\n", title(name)),
                        })
                    });
                    out.extend(finding(
                        profile,
                        RAW,
                        &path,
                        None,
                        format!("Raw package has no folder note; expected {own}."),
                        fix,
                    ));
                }
            }
        }
    }
    wiki_links(profile, snapshot, &mut out);
    out
}

/// True when `path` lies in a wiki layer of a layered topic.
fn in_wiki(profile: &Profile, snapshot: &Snapshot, path: &str) -> bool {
    if profile.layers.wiki.is_empty() {
        return false;
    }
    let parts: Vec<&str> = path.split('/').collect();
    parts
        .iter()
        .enumerate()
        .take(parts.len().saturating_sub(1))
        .any(|(i, p)| {
            *p == profile.layers.wiki && i > 0 && {
                let topic = parts[..i].join("/");
                let raw = join(&topic, &profile.layers.raw);
                snapshot
                    .entries
                    .iter()
                    .any(|e| e.kind == EntryKind::Folder && e.path == raw)
            }
        })
}

fn wiki_links(profile: &Profile, snapshot: &Snapshot, out: &mut Vec<Finding>) {
    let files: Vec<&str> = snapshot
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::File)
        .map(|e| e.path.as_str())
        .collect();
    let index = LinkIndex::new(files.iter().copied());
    for (path, text) in &snapshot.notes {
        if is_skipped(path, &profile.folders.ignore)
            || profile.is_template(path)
            || !in_wiki(profile, snapshot, path)
        {
            continue;
        }
        // The package note each bad link should point at, per line.
        let mut lines: BTreeMap<usize, Vec<Option<String>>> = BTreeMap::new();
        for link in wikilinks(text) {
            if link.embed {
                continue;
            }
            let Some(dest) = index.resolve(link.target) else {
                continue;
            };
            match package_of(profile, dest) {
                Some(Some((_, note))) if note == dest => {}
                Some(Some((_, note))) => {
                    let exists = files.contains(&note.as_str());
                    lines
                        .entry(link.line)
                        .or_default()
                        .push(exists.then_some(note));
                }
                Some(None) => lines.entry(link.line).or_default().push(None),
                None => {}
            }
        }
        for (line, notes) in lines {
            let fixable = notes.iter().all(Option::is_some);
            let fix = fixable.then(|| {
                let after = rewrite_links(text, |link| {
                    if link.line != line || link.embed {
                        return None;
                    }
                    let dest = index.resolve(link.target)?;
                    let (_, note) = package_of(profile, dest)??;
                    (note != dest).then(|| link.render(&link_to(&files, &note), link.alias))
                });
                WriteSet::single(Change::Replace {
                    path: path.clone(),
                    before: text.clone(),
                    after,
                })
            });
            out.extend(finding(
                profile,
                WIKI_RAW,
                path,
                Some(line),
                "Wiki links to a file inside a raw package; link to the package note instead.",
                fix,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{Entry, check_all};

    fn layered() -> Profile {
        Profile::from_toml("[layers]\nraw = \"raw\"\nwiki = \"wiki\"\n").unwrap()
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

    const TREE: [&str; 10] = [
        "dossiers/",
        "dossiers/house/",
        "dossiers/house/house.md",
        "dossiers/house/raw/",
        "dossiers/house/raw/offer/",
        "dossiers/house/raw/offer/offer.md",
        "dossiers/house/raw/offer/Offer 2026.pdf",
        "dossiers/house/raw/Scan.pdf",
        "dossiers/house/raw/bare/",
        "dossiers/house/raw/bare/mail.eml",
    ];

    #[test]
    fn loose_files_and_packages_without_note_are_found() {
        let found = check(&layered(), &snap(&TREE, &[]));
        let ids: Vec<String> = found.iter().map(Finding::id).collect();
        assert_eq!(
            ids,
            [
                "raw-package:dossiers/house/raw/Scan.pdf",
                "raw-package:dossiers/house/raw/bare"
            ]
        );
        let loose = &found[0].fix.as_ref().unwrap().changes;
        assert_eq!(
            loose[1],
            Change::Rename {
                from: "dossiers/house/raw/Scan.pdf".into(),
                to: "dossiers/house/raw/scan/Scan.pdf".into()
            }
        );
        assert_eq!(loose[0].target(), "dossiers/house/raw/scan/scan.md");
        assert_eq!(
            found[1].fix.as_ref().unwrap().changes[0].target(),
            "dossiers/house/raw/bare/bare.md"
        );
    }

    #[test]
    fn without_layers_nothing_changes() {
        let notes = [("dossiers/house/wiki/costs.md", "See [[Offer 2026.pdf]].\n")];
        let mut paths = TREE.to_vec();
        paths.extend(["dossiers/house/wiki/", "dossiers/house/wiki/costs.md"]);
        let s = snap(&paths, &notes);
        assert!(check(&Profile::default(), &s).is_empty());
        assert!(
            check_all(&Profile::default(), &s)
                .iter()
                .all(|f| f.rule != RAW && f.rule != WIKI_RAW)
        );
    }

    #[test]
    fn wiki_links_to_raw_files_point_to_the_package() {
        let text =
            "Costs: [[Offer 2026.pdf]] and [[offer]].\n![[Offer 2026.pdf]]\nLoose [[Scan.pdf]]\n";
        let notes = [("dossiers/house/wiki/costs.md", text)];
        let mut paths = TREE.to_vec();
        paths.extend(["dossiers/house/wiki/", "dossiers/house/wiki/costs.md"]);
        let found = check(&layered(), &snap(&paths, &notes));
        let wiki: Vec<&Finding> = found.iter().filter(|f| f.rule == WIKI_RAW).collect();
        assert_eq!(wiki.len(), 2);
        assert_eq!(wiki[0].line, Some(1));
        let Change::Replace { after, .. } = &wiki[0].fix.as_ref().unwrap().changes[0] else {
            panic!()
        };
        assert_eq!(
            after,
            "Costs: [[offer]] and [[offer]].\n![[Offer 2026.pdf]]\nLoose [[Scan.pdf]]\n"
        );
        // A loose raw file has no package to point at.
        assert_eq!(wiki[1].line, Some(3));
        assert!(wiki[1].fix.is_none());
    }

    #[test]
    fn the_templates_folder_is_left_out_of_every_rule() {
        let paths = [
            "system/",
            "system/system.md",
            "system/templates/",
            "system/templates/Meeting Template.md",
            "system/templates/empty/",
        ];
        let notes = [("system/templates/Meeting Template.md", "[[nowhere]]\n")];
        let s = snap(&paths, &notes);
        let all = check_all(&Profile::default(), &s);
        assert!(all.iter().any(|f| f.path.starts_with("system/templates")));
        let p = Profile::from_toml("[folders]\ntemplates = \"system/templates\"\n").unwrap();
        let left: Vec<String> = check_all(&p, &s).iter().map(Finding::id).collect();
        assert!(left.iter().all(|id| !id.contains("templates")), "{left:?}");
    }

    #[test]
    fn package_of_finds_the_package() {
        let p = layered();
        assert_eq!(
            package_of(&p, "d/x/raw/a/b/c.pdf"),
            Some(Some(("d/x/raw/a".into(), "d/x/raw/a/a.md".into())))
        );
        assert_eq!(package_of(&p, "d/x/raw/c.pdf"), Some(None));
        assert_eq!(package_of(&p, "d/x/wiki/c.md"), None);
        assert_eq!(package_of(&p, "raw/c.md"), None);
    }
}
