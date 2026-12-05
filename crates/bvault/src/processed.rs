//! `bvault processed <note> --target <wiki>[#Heading]`: mark a source as
//! processed into a wiki, through the same check and transaction as `apply`.

use bubble_vault_core::activity::{Bubble, Speaker};
use bubble_vault_core::date::Date;
use bubble_vault_core::move_note::owner_wiki;
use bubble_vault_core::processed::{self, Processed, link_name};
use bubble_vault_core::{Change, WriteSet, frontmatter};
use bubble_vault_fs::{check_relative, inside};

use crate::checker::{snapshot, today};
use crate::{Exit, Flags, load, writes};

pub(crate) fn processed(flags: &Flags, note: &str) -> Result<Exit, String> {
    let (vault, profile, _) = load(flags)?;
    let root = vault.canonicalize().map_err(|e| e.to_string())?;
    let note = note.trim_start_matches("./");
    inside(&root, note)?;
    let target = flags.required("target")?;
    let (wiki_ref, heading) = match target.split_once('#') {
        Some((wiki, heading)) => (wiki, Some(heading)),
        None => (target, None),
    };
    let wiki = wiki_note(wiki_ref);
    check_relative(&wiki)?;
    if owner_wiki(&profile, note) {
        return Err(format!(
            "{note} is a wiki; processed takes an event or source note"
        ));
    }
    if !owner_wiki(&profile, &wiki) || !root.join(&wiki).is_file() {
        return Err(format!(
            "{wiki_ref} is no dossier or contact wiki; --target takes the wiki's folder or its note"
        ));
    }
    let stamp = crate::clock::stamp(flags, &profile)?;
    let snap = snapshot(&root, &profile, today(flags)?)?;
    let expects = crate::expect::parse(flags)?;
    crate::expect::check(&expects, &root, Some(note), |p| snap.notes.get(p).cloned())?;
    let text = snap
        .notes
        .get(note)
        .ok_or_else(|| format!("not a note file: {note}"))?;
    // Without --on, a note that is already processed keeps its day, so a
    // repeat on a later day changes nothing.
    let on = match flags.get("on") {
        Some(day) => Date::parse(day).map_err(|e| format!("--on: {e}"))?,
        None => match (
            frontmatter::get(text, "wiki_status").as_deref(),
            frontmatter::get(text, "wiki_processed_on").map(|d| Date::parse(&d)),
        ) {
            (Some("processed"), Some(Ok(day))) => day,
            _ => stamp.at.date,
        },
    };
    let wiki_text = snap
        .notes
        .get(&wiki)
        .ok_or_else(|| format!("{wiki} is missing"))?;
    let invocation = processed::invocation(&crate::expect::sha256(link_name(note)));
    let request = Processed {
        note,
        text,
        wiki: &wiki,
        wiki_text,
        heading,
        on,
        bubble: Bubble {
            at: stamp.at,
            speaker: Speaker::Human,
            author: flags.get("author").unwrap_or(&profile.author),
            source: "Processed",
            text: "",
        },
        time_unknown: !stamp.known,
        invocation: &invocation,
    };
    let changes: Vec<Change> = processed::plan(&profile, &request).map_err(|e| e.to_string())?;
    let plan = WriteSet { changes };
    writes::apply_plan(flags, &root, &profile, &plan, &[], Some((note, text)))
}

/// The wiki note for a folder or a note path (`.md` optional).
fn wiki_note(target: &str) -> String {
    let target = target.trim().trim_start_matches("./").trim_matches('/');
    if let Some(stem) = target.strip_suffix(".md") {
        return format!("{stem}.md");
    }
    let name = target.rsplit('/').next().unwrap_or(target);
    format!("{target}/{name}.md")
}
