//! Schema rules: the frontmatter contract in `[schema]` of the profile.
//!
//! - `schema-required`: a note a schema rule matches lacks a required field
//!   or leaves it empty.
//! - `schema-value`: a field holds a value outside the rule's `values`, or a
//!   value that breaks its format in `schema.formats` (checked in every
//!   note, matched or not).
//! - `schema-unique`: two notes a rule matches share the value of a field in
//!   its `unique` list; the later note by path is reported.
//!
//! `schema-required` has a fix when a matching rule names a `defaults`
//! value for the field: it writes that value (and a frontmatter block when
//! the note has none). A field several rules require is reported once.
//! The other rules have no fix: the right value is not in the note. The
//! rules are silent while `[schema]` is empty.

use std::collections::BTreeMap;

use super::{Finding, Snapshot, finding};
use crate::date::Date;
use crate::frontmatter::{self, yaml_string};
use crate::profile::{FieldFormat, Profile, SchemaRule};
use crate::writeset::{Change, WriteSet};

pub const REQUIRED: &str = "schema-required";
pub const VALUE: &str = "schema-value";
pub const UNIQUE: &str = "schema-unique";

pub fn check(profile: &Profile, snapshot: &Snapshot) -> Vec<Finding> {
    let schema = &profile.schema;
    let mut out = Vec::new();
    if schema.formats.is_empty() && schema.rules.is_empty() {
        return out;
    }
    // Per rule and unique field: value → first note that holds it.
    let mut seen: Vec<BTreeMap<&str, BTreeMap<String, &str>>> =
        vec![BTreeMap::new(); schema.rules.len()];
    for (path, text) in &snapshot.notes {
        // Templates hold placeholders, not values to compare.
        if profile.is_template(path) {
            continue;
        }
        for (field, format) in &schema.formats {
            let Some(value) = scalar(text, field) else {
                continue;
            };
            if !fits(*format, &value) {
                out.extend(finding(
                    profile,
                    VALUE,
                    path,
                    key_line(text, field),
                    format!("`{field}: {value}` is not {}.", describe(*format)),
                    None,
                ));
            }
        }
        // Missing required fields, once each: the scope of the first rule
        // that requires it and every rule's default, in rule order.
        let mut missing: Vec<(&str, String, Vec<&str>)> = Vec::new();
        // The allowed lists of every matching rule, per field.
        let mut allowed_by: BTreeMap<&str, Vec<&Vec<String>>> = BTreeMap::new();
        for (index, rule) in schema.rules.iter().enumerate() {
            if !matches(rule, path, text) {
                continue;
            }
            for field in &rule.required {
                if filled(text, field) {
                    continue;
                }
                let default = rule.defaults.get(field).map(String::as_str);
                match missing.iter_mut().find(|(f, _, _)| f == field) {
                    Some(entry) => entry.2.extend(default),
                    None => missing.push((field, scope(rule), default.into_iter().collect())),
                }
            }
            for (field, allowed) in &rule.values {
                allowed_by.entry(field.as_str()).or_default().push(allowed);
                for value in items(text, field) {
                    if !allowed.contains(&value) {
                        out.extend(finding(
                            profile,
                            VALUE,
                            path,
                            key_line(text, field),
                            format!(
                                "`{field}: {value}` is not allowed{}; use one of {}.",
                                scope(rule),
                                allowed
                                    .iter()
                                    .map(|v| format!("`{v}`"))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                            None,
                        ));
                    }
                }
            }
            for field in &rule.unique {
                let Some(value) = scalar(text, field) else {
                    continue;
                };
                let first = seen[index].entry(field.as_str()).or_default();
                match first.get(&value) {
                    Some(other) => out.extend(finding(
                        profile,
                        UNIQUE,
                        path,
                        key_line(text, field),
                        format!("`{field}: {value}` is also used by {other}."),
                        None,
                    )),
                    None => {
                        first.insert(value, path.as_str());
                    }
                }
            }
        }
        for (field, scope, defaults) in missing {
            // The first default every matching rule allows; a key present
            // with an empty value or null is left to a person.
            let allowed = allowed_by.get(field).map(Vec::as_slice).unwrap_or_default();
            let bool_field = schema.formats.get(field) == Some(&FieldFormat::Bool);
            let fix = defaults
                .into_iter()
                .find(|value| allowed.iter().all(|list| list.iter().any(|v| v == value)))
                .filter(|_| !frontmatter::has(text, field))
                .and_then(|value| {
                    let rendered = if bool_field {
                        value.to_string()
                    } else {
                        scalar_text(value)
                    };
                    frontmatter::set(text, field, Some(&rendered)).ok()
                })
                .map(|after| {
                    WriteSet::single(Change::Replace {
                        path: path.clone(),
                        before: text.clone(),
                        after,
                    })
                });
            out.extend(finding(
                profile,
                REQUIRED,
                path,
                None,
                format!("Missing `{field}`{scope}."),
                fix,
            ));
        }
    }
    out
}

/// A default as YAML: a plain word as is, anything else quoted, so a
/// value such as `true`, `12` or `a: b` stays the text it says.
pub(crate) fn scalar_text(value: &str) -> String {
    let word = value.chars().next().is_some_and(|c| c.is_alphabetic())
        && value
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    let keyword = matches!(
        value.to_ascii_lowercase().as_str(),
        "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "y" | "n"
    );
    if word && !keyword {
        value.to_string()
    } else {
        yaml_string(value)
    }
}

/// True when the note sits in the rule's folder, is not excluded and has
/// every `match` value.
fn matches(rule: &SchemaRule, path: &str, text: &str) -> bool {
    let folder = rule.folder.trim_matches('/');
    (folder.is_empty() || path.starts_with(&format!("{folder}/")))
        && !rule.exclude.iter().any(|pattern| glob(pattern, path))
        && rule
            .matches
            .iter()
            .all(|(key, want)| frontmatter::get(text, key).as_deref() == Some(want.as_str()))
}

/// True when a vault-relative path matches a glob: a `**` segment stands
/// for any number of folders, `*` and `?` match within one name. Both
/// levels run in time linear in pattern × path, whatever the pattern.
pub(crate) fn glob(pattern: &str, path: &str) -> bool {
    let pattern: Vec<&str> = pattern.split('/').collect();
    let path: Vec<&str> = path.split('/').collect();
    let (n, m) = (pattern.len(), path.len());
    // fits[i][j]: pattern[i..] matches path[j..].
    let mut fits = vec![vec![false; m + 1]; n + 1];
    fits[n][m] = true;
    for i in (0..n).rev() {
        for j in (0..=m).rev() {
            fits[i][j] = if pattern[i] == "**" {
                fits[i + 1][j] || (j < m && fits[i][j + 1])
            } else {
                j < m && name_matches(pattern[i], path[j]) && fits[i + 1][j + 1]
            };
        }
    }
    fits[0][0]
}

/// Wildcard match of one name, by character: back up only to the last `*`.
fn name_matches(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let s: Vec<char> = name.chars().collect();
    let (mut i, mut j) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while j < s.len() {
        if i < p.len() && (p[i] == '?' || p[i] == s[j]) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some((i, j));
            i += 1;
        } else if let Some((at, from)) = star {
            star = Some((at, from + 1));
            i = at + 1;
            j = from + 1;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// The values of a field: one wikilink as is (an unquoted `[[a]]` is no
/// flow list), otherwise the items of a list or the one plain value.
fn items(text: &str, field: &str) -> Vec<String> {
    match frontmatter::get(text, field) {
        Some(value) if value.starts_with("[[") => vec![value],
        _ => frontmatter::list(text, field).unwrap_or_default(),
    }
}

/// True when the field is present with a value or with list items.
fn filled(text: &str, field: &str) -> bool {
    match frontmatter::get(text, field) {
        Some(value) => !is_null(&value),
        None => frontmatter::list(text, field).is_some_and(|items| !items.is_empty()),
    }
}

fn is_null(value: &str) -> bool {
    matches!(value, "~" | "null" | "Null" | "NULL")
}

/// A one-line value to compare: `None` for a missing field, a YAML null
/// or a value that goes on over more lines (only its first line is read).
pub(crate) fn scalar(text: &str, field: &str) -> Option<String> {
    let value = frontmatter::get(text, field)?;
    let next = key_line(text, field).and_then(|line| {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        text.split('\n').nth(line).map(str::to_string)
    });
    let continues = next.is_some_and(|l| l.starts_with([' ', '\t']));
    (!is_null(&value) && !continues).then_some(value)
}

/// How a rule's scope reads in a message: ` for type: task`.
fn scope(rule: &SchemaRule) -> String {
    let mut out = String::new();
    if !rule.folder.trim_matches('/').is_empty() {
        out.push_str(&format!(" in {}", rule.folder.trim_matches('/')));
    }
    if !rule.matches.is_empty() {
        let parts: Vec<String> = rule
            .matches
            .iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect();
        out.push_str(&format!(" for {}", parts.join(", ")));
    }
    out
}

pub(crate) fn fits(format: FieldFormat, value: &str) -> bool {
    match format {
        FieldFormat::Date => Date::parse(value).is_ok(),
        FieldFormat::Month => value.split_once('-').is_some_and(|(y, m)| {
            y.len() == 4
                && m.len() == 2
                && (y.bytes().chain(m.bytes())).all(|b| b.is_ascii_digit())
                && matches!(m.parse::<u8>(), Ok(1..=12))
        }),
        FieldFormat::Bool => value == "true" || value == "false",
        FieldFormat::Wikilink => value
            .strip_prefix("[[")
            .and_then(|v| v.strip_suffix("]]"))
            .is_some_and(|inner| !inner.is_empty() && !inner.contains(['[', ']'])),
    }
}

pub(crate) fn describe(format: FieldFormat) -> &'static str {
    match format {
        FieldFormat::Date => "a date (YYYY-MM-DD)",
        FieldFormat::Month => "a month (YYYY-MM)",
        FieldFormat::Bool => "true or false",
        FieldFormat::Wikilink => "one wikilink ([[slug]])",
    }
}

/// The 1-based line of `key:` (plain or quoted) in the frontmatter, if any.
fn key_line(text: &str, key: &str) -> Option<usize> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split('\n').enumerate();
    if lines.next()?.1.trim_end() != "---" {
        return None;
    }
    for (index, line) in lines {
        if matches!(line.trim_end(), "---" | "...") {
            return None;
        }
        if crate::frontmatter::value_start(line, key).is_some() {
            return Some(index + 1);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::findings_for;

    fn profile(schema: &str) -> Profile {
        Profile::from_toml(schema).unwrap()
    }

    fn rules(found: &[Finding]) -> Vec<(&str, &str, Option<usize>)> {
        found
            .iter()
            .filter(|f| f.rule.starts_with("schema-"))
            .map(|f| (f.rule, f.path.as_str(), f.line))
            .collect()
    }

    #[test]
    fn an_empty_schema_reports_nothing() {
        let found = findings_for(
            &Profile::default(),
            &[("inbox/a.md", "---\ncreated: soon\n---\n")],
            None,
        );
        assert!(rules(&found).is_empty());
    }

    #[test]
    fn required_fields_follow_match_and_folder() {
        let p = profile(
            r#"
[[schema.rules]]
match = { type = "task" }
required = ["status", "tags"]

[[schema.rules]]
folder = "contacts"
required = ["id"]
"#,
        );
        let found = findings_for(
            &p,
            &[
                (
                    "inbox/a.md",
                    "---\ntype: task\nstatus: \ntags:\n  - x\n---\n",
                ),
                ("inbox/b.md", "---\ntype: note\n---\n"),
                ("contacts/c/c.md", "---\nname: C\n---\n"),
                ("contacts/d/d.md", "---\nid: d-1\n---\n"),
            ],
            None,
        );
        assert_eq!(
            rules(&found),
            vec![
                (REQUIRED, "contacts/c/c.md", None),
                (REQUIRED, "inbox/a.md", None),
            ]
        );
        let message = &found
            .iter()
            .find(|f| f.path == "inbox/a.md")
            .unwrap()
            .message;
        assert_eq!(message, "Missing `status` for type: task.");
    }

    #[test]
    fn exclude_leaves_matching_paths_to_other_rules() {
        let p = profile(
            r#"
[schema.formats]
created = "date"

[[schema.rules]]
folder = "dossiers"
required = ["type"]
exclude = ["**/extracted.md", "dossiers/*/2026*-call-*.md", "dossiers/x/bron/**"]

[[schema.rules]]
folder = "dossiers"
required = ["title"]
"#,
        );
        let found = findings_for(
            &p,
            &[
                ("dossiers/a/e/extracted.md", "# extract\n"),
                ("dossiers/extracted.md", "# extract\n"),
                ("dossiers/a/20260722-1158-call-phone.md", "# call\n"),
                (
                    "dossiers/a/e/20260722-1158-call-phone.md",
                    "---\ntitle: t\n---\n",
                ),
                (
                    "dossiers/x/bron/THE-1/plan.md",
                    "---\ntitle: t\ncreated: nope\n---\n",
                ),
                ("dossiers/x/bronnen.md", "---\ntitle: t\n---\n"),
            ],
            None,
        );
        let mut got = rules(&found);
        got.sort();
        assert_eq!(
            got,
            vec![
                (REQUIRED, "dossiers/a/20260722-1158-call-phone.md", None),
                (REQUIRED, "dossiers/a/e/20260722-1158-call-phone.md", None),
                (REQUIRED, "dossiers/a/e/extracted.md", None),
                (REQUIRED, "dossiers/extracted.md", None),
                (REQUIRED, "dossiers/x/bronnen.md", None),
                (VALUE, "dossiers/x/bron/THE-1/plan.md", Some(3)),
            ]
        );
    }

    #[test]
    fn glob_matches_names_and_folders() {
        assert!(glob("**/extracted.md", "extracted.md"));
        assert!(glob("**/extracted.md", "a/b/extracted.md"));
        assert!(!glob("**/extracted.md", "a/not-extracted.md"));
        assert!(glob("a/*.md", "a/x.md"));
        assert!(!glob("a/*.md", "a/b/x.md"));
        assert!(glob("a/**", "a/b/c.md"));
        assert!(glob("a/?.md", "a/é.md"));
        assert!(!glob("a/?.md", "a/ab.md"));
        assert!(glob("a/**/b.md", "a/b.md"));
        assert!(glob("a/**/b.md", "a/x/y/b.md"));
        assert!(!glob("*??.md", "€.md"));
        assert!(glob("*?.md", "😀.md"));
        assert!(!glob("*???.md", "😀.md"));
        // Hostile patterns stay fast: no exponential backtracking.
        assert!(!glob("*a*a*a*a*a*a*a*a*b", &"a".repeat(200)));
        let deep = format!("{}y.md", "d/".repeat(40));
        assert!(!glob(&format!("{}x.md", "**/".repeat(20)), &deep));
    }

    #[test]
    fn values_check_scalars_and_list_items() {
        let p = profile(
            r#"
[[schema.rules]]
match = { type = "task" }
values = { status = ["todo", "done"], tags = ["a", "b"] }
"#,
        );
        let found = findings_for(
            &p,
            &[
                (
                    "inbox/a.md",
                    "---\ntype: task\nstatus: \"done\"\ntags: [a, b]\n---\n",
                ),
                (
                    "inbox/b.md",
                    "---\ntype: task\nstatus: later\ntags:\n  - a\n  - c\n---\n",
                ),
                ("inbox/c.md", "---\ntype: note\nstatus: later\n---\n"),
            ],
            None,
        );
        assert_eq!(
            rules(&found),
            vec![
                (VALUE, "inbox/b.md", Some(3)),
                (VALUE, "inbox/b.md", Some(4))
            ]
        );
    }

    #[test]
    fn formats_apply_to_every_note() {
        let p = profile(
            r#"
[schema.formats]
created = "date"
period = "month"
done = "bool"
target = "wikilink"
"#,
        );
        let bad_month = "---\nperiod: 2026-+1\n---\n";
        let good =
            "---\ncreated: 2026-12-03\nperiod: 2026-12\ndone: true\ntarget: \"[[a-b]]\"\n---\n";
        let bad = "---\ncreated: 2026-02-30\nperiod: 2026-13\ndone: yes\ntarget: a-b\n---\n";
        let found = findings_for(
            &p,
            &[
                ("inbox/good.md", good),
                ("inbox/bad.md", bad),
                ("inbox/month.md", bad_month),
            ],
            None,
        );
        assert_eq!(
            rules(&found),
            vec![
                (VALUE, "inbox/bad.md", Some(2)),
                (VALUE, "inbox/bad.md", Some(3)),
                (VALUE, "inbox/bad.md", Some(4)),
                (VALUE, "inbox/bad.md", Some(5)),
                (VALUE, "inbox/month.md", Some(2)),
            ]
        );
    }

    #[test]
    fn unique_reports_the_later_note_within_the_rule() {
        let p = profile(
            r#"
[[schema.rules]]
folder = "contacts"
unique = ["id"]
"#,
        );
        let found = findings_for(
            &p,
            &[
                ("contacts/a/a.md", "---\nid: x-1\n---\n"),
                ("contacts/b/b.md", "---\nid: x-1\n---\n"),
                ("contacts/c/c.md", "---\nid: x-2\n---\n"),
                ("inbox/d.md", "---\nid: x-1\n---\n"),
            ],
            None,
        );
        assert_eq!(rules(&found), vec![(UNIQUE, "contacts/b/b.md", Some(2))]);
        assert_eq!(
            found.iter().find(|f| f.rule == UNIQUE).unwrap().message,
            "`id: x-1` is also used by contacts/a/a.md."
        );
    }

    #[test]
    fn an_unquoted_wikilink_is_one_value() {
        let p = profile(
            r#"
[[schema.rules]]
values = { project = ["[[house]]"] }
"#,
        );
        let found = findings_for(
            &p,
            &[("inbox/a.md", "---\nproject: [[house]]\n---\n")],
            None,
        );
        assert!(rules(&found).is_empty());
    }

    #[test]
    fn templates_are_left_out_of_unique() {
        let p = profile(
            r#"
[folders]
templates = "templates"

[[schema.rules]]
unique = ["id"]
"#,
        );
        let found = findings_for(
            &p,
            &[
                ("templates/t.md", "---\nid: x-1\n---\n"),
                ("inbox/a.md", "---\nid: x-1\n---\n"),
            ],
            None,
        );
        assert!(rules(&found).is_empty());
    }

    #[test]
    fn nulls_and_folded_values_are_no_values() {
        let p = profile(
            r#"
[schema.formats]
due = "date"
target = "wikilink"

[[schema.rules]]
required = ["due"]
"#,
        );
        let folded = "---\ndue: 2026-12-03\ntarget: '[[a#Long\n  heading]]'\n---\n";
        let found = findings_for(
            &p,
            &[
                ("inbox/a.md", "---\ndue: null\n---\n"),
                ("inbox/b.md", folded),
            ],
            None,
        );
        assert_eq!(rules(&found), vec![(REQUIRED, "inbox/a.md", None)]);
    }

    #[test]
    fn rules_can_be_turned_off() {
        let p = profile(
            r#"
[rules]
schema-required = "off"

[[schema.rules]]
required = ["type"]
"#,
        );
        let found = findings_for(&p, &[("inbox/a.md", "# A\n")], None);
        assert!(rules(&found).is_empty());
    }

    #[test]
    fn the_profile_rejects_a_bad_schema() {
        for (text, wanted) in [
            ("[schema.formats]\ncreated = \"time\"\n", "unknown variant"),
            (
                "[schema.formats]\n\"a b\" = \"date\"\n",
                "not a frontmatter key",
            ),
            (
                "[[schema.rules]]\nmatch = { type = \"x\" }\n",
                "set required, values or unique",
            ),
            (
                "[[schema.rules]]\nvalues = { status = [] }\n",
                "list at least one value",
            ),
            (
                "[[schema.rules]]\nfolder = \"../x\"\nrequired = [\"a\"]\n",
                "inside the vault",
            ),
            ("[[schema.rules]]\nrequire = [\"a\"]\n", "unknown field"),
            (
                "[[schema.rules]]\nmatch = { type = \"\" }\nrequired = [\"a\"]\n",
                "empty",
            ),
            ("[[schema.rules]]\nvalues = { status = [\"\"] }\n", "empty"),
            ("[[schema.rules]]\nrequired = [\"a\", \"a\"]\n", "twice"),
            (
                "[[schema.rules]]\nrequired = [\"a\"]\nexclude = [\"\"]\n",
                "path glob inside the vault",
            ),
            (
                "[[schema.rules]]\nrequired = [\"a\"]\nexclude = [\"a/../b\"]\n",
                "path glob inside the vault",
            ),
            (
                "[[schema.rules]]\nrequired = [\"a\"]\nexclude = [\"a/./b\"]\n",
                "path glob inside the vault",
            ),
            (
                "[[schema.rules]]\nrequired = [\"a\"]\nexclude = [\"a//b\"]\n",
                "path glob inside the vault",
            ),
            (
                "[[schema.rules]]\nrequired = [\"a\"]\nexclude = [\"a/\"]\n",
                "a/**",
            ),
            (
                "[[schema.rules]]\nrequired = [\"a\"]\nexclude = [\"/a\"]\n",
                "vault-relative",
            ),
            (
                "[[schema.rules]]\nrequired = [\"a\"]\nexclude = [\"a\\\\b\"]\n",
                "path glob inside the vault",
            ),
        ] {
            let error = Profile::from_toml(text).unwrap_err().to_string();
            assert!(error.contains(wanted), "{text}: {error}");
        }
    }

    #[test]
    fn defaults_fill_a_missing_required_field_once() {
        let p = profile(
            r#"
[[schema.rules]]
folder = "daily"
required = ["type", "category"]
defaults = { type = "entry", category = "daily" }

[[schema.rules]]
folder = "system"
required = ["type", "category"]

[[schema.rules]]
match = { type = "generated-briefing" }
required = ["category"]
defaults = { category = "briefing" }

[[schema.rules]]
folder = "odd"
required = ["flag", "label"]
defaults = { flag = "true", label = "a: b" }
"#,
        );
        let found = findings_for(
            &p,
            &[
                ("daily/2026-01-01.md", "Plain text.\n"),
                (
                    "daily/2026-01-02.md",
                    "---\ntype: entry\ncategory:\n---\nx\n",
                ),
                ("system/b.md", "---\ntype: generated-briefing\n---\n"),
                ("system/c.md", "---\ntype: note\n---\n"),
                ("odd/o.md", "---\nx: 1\n---\n"),
            ],
            None,
        );
        let fixed = |path: &str| -> Vec<Option<String>> {
            found
                .iter()
                .filter(|f| f.rule == REQUIRED && f.path == path)
                .map(|f| {
                    f.fix.as_ref().map(|w| match &w.changes[0] {
                        Change::Replace { after, .. } => after.clone(),
                        other => panic!("{other:?}"),
                    })
                })
                .collect()
        };
        // No frontmatter: a block with the field; each field its own fix.
        assert_eq!(
            fixed("daily/2026-01-01.md"),
            vec![
                Some("---\ntype: entry\n---\nPlain text.\n".to_string()),
                Some("---\ncategory: daily\n---\nPlain text.\n".to_string()),
            ]
        );
        // An empty value present is left to a person.
        assert_eq!(fixed("daily/2026-01-02.md"), vec![None]);
        // Reported once, by the folder rule, with the default of the other.
        assert_eq!(
            fixed("system/b.md"),
            vec![Some(
                "---\ntype: generated-briefing\ncategory: briefing\n---\n".to_string()
            )]
        );
        let message = &found
            .iter()
            .find(|f| f.path == "system/b.md")
            .unwrap()
            .message;
        assert_eq!(message, "Missing `category` in system.");
        assert_eq!(fixed("system/c.md"), vec![None]);
        // Values that YAML would read as something else are quoted.
        assert_eq!(
            fixed("odd/o.md"),
            vec![
                Some("---\nx: 1\nflag: \"true\"\n---\n".to_string()),
                Some("---\nx: 1\nlabel: \"a: b\"\n---\n".to_string()),
            ]
        );
    }

    #[test]
    fn defaults_respect_formats_and_every_matching_rule() {
        let p = profile(
            r#"
[schema.formats]
done = "bool"

[[schema.rules]]
folder = "t"
required = ["done", "kind"]
defaults = { done = "false", kind = "loose" }

[[schema.rules]]
folder = "t"
match = { strict = "yes" }
required = ["kind"]
values = { kind = ["firm"] }

[[schema.rules]]
folder = "t"
required = ["kind"]
defaults = { kind = "firm" }
"#,
        );
        let found = findings_for(
            &p,
            &[
                (
                    "t/a.md",
                    "---
x: 1
---
",
                ),
                (
                    "t/b.md",
                    "---
strict: yes
---
",
                ),
            ],
            None,
        );
        let fixes = |path: &str| -> Vec<Option<String>> {
            found
                .iter()
                .filter(|f| f.rule == REQUIRED && f.path == path)
                .map(|f| {
                    f.fix.as_ref().map(|w| match &w.changes[0] {
                        Change::Replace { after, .. } => after.clone(),
                        other => panic!("{other:?}"),
                    })
                })
                .collect()
        };
        // A bool default is written as a YAML bool, not as text.
        assert_eq!(
            fixes("t/a.md"),
            vec![
                Some("---\nx: 1\ndone: false\n---\n".to_string()),
                Some("---\nx: 1\nkind: loose\n---\n".to_string()),
            ]
        );
        // A default another matching rule does not allow gives way to the
        // next rule's default.
        assert_eq!(
            fixes("t/b.md")[1],
            Some("---\nstrict: yes\nkind: firm\n---\n".to_string())
        );
    }

    #[test]
    fn defaults_must_belong_to_required_and_values() {
        for (toml, want) in [
            (
                "required = [\"a\"]\ndefaults = { b = \"x\" }",
                "list \"b\" in required",
            ),
            (
                "required = [\"a\"]\ndefaults = { a = \" x\" }",
                "non-empty value",
            ),
            (
                "required = [\"a\"]\ndefaults = { a = \"\" }",
                "non-empty value",
            ),
            (
                "required = [\"a\"]\nvalues = { a = [\"y\"] }\ndefaults = { a = \"x\" }",
                "is not in",
            ),
            (
                "required = [\"due\"]\ndefaults = { due = \"soon\" }",
                "is not a date",
            ),
            (
                "required = [\"done\"]\ndefaults = { done = \"yes\" }",
                "is not true or false",
            ),
        ] {
            let err = Profile::from_toml(&format!(
                "[schema.formats]\ndue = \"date\"\ndone = \"bool\"\n\n[[schema.rules]]\n{toml}\n"
            ))
            .unwrap_err();
            assert!(err.to_string().contains(want), "{toml}: {err}");
        }
    }
}
