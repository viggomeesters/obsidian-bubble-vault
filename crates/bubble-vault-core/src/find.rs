//! Find notes that answer a question, by their words.
//!
//! Everything here is local and explainable: the question and every note
//! are split into words, common words of the profile's locale are dropped,
//! and the rest are cut to a simple stem (`gerepareerd` and `reparatie`
//! both become `repar`). A note word that starts or ends with a question
//! stem of four letters or more counts too, for compounds such as
//! `daklekkage`. No network, no embeddings and no index on disk.
//!
//! An empty result means no note matched these words. It does not mean the
//! fact is absent from the vault; callers report it as `no_evidence`.

use crate::profile::Locale;

/// What `find` refuses or cannot search for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FindError {
    /// The question asks for a password, token or other secret.
    Secret(String),
    /// Nothing is left to search for after dropping common words.
    Empty,
}

impl std::fmt::Display for FindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Secret(word) => write!(
                f,
                "refused: the question asks for a secret ({word}); find does not search for passwords, tokens or keys"
            ),
            Self::Empty => f.write_str("the question has no words to search for"),
        }
    }
}

impl std::error::Error for FindError {}

/// One note that matches, with the line that serves as its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// Vault-relative path of the note.
    pub path: String,
    /// The note's first `# ` heading, else its file name.
    pub title: String,
    /// The nearest heading above the quoted line, if any.
    pub heading: Option<String>,
    /// Line number of the quote in the file, counted from 1.
    pub line: usize,
    /// The best matching line, trimmed.
    pub quote: String,
    /// The question words found in the note, in question order.
    pub matched: Vec<String>,
    /// Higher is better; only meaningful within one result list.
    pub score: u32,
}

/// The search words of `question`: lower case, without accents, common
/// words dropped, stemmed. A question about a secret is refused.
pub fn terms(locale: Locale, question: &str) -> Result<Vec<String>, FindError> {
    let words = words(question);
    if let Some(word) = secret(&words) {
        return Err(FindError::Secret(word));
    }
    let mut out: Vec<String> = Vec::new();
    for word in &words {
        if is_stopword(locale, word) {
            continue;
        }
        let stem = stem(locale, word);
        if !out.contains(&stem) {
            out.push(stem);
        }
    }
    if out.is_empty() {
        return Err(FindError::Empty);
    }
    Ok(out)
}

/// The notes that match `question`, best first, at most `limit`. A note
/// needs at least half of the question's words.
pub fn find<'a>(
    locale: Locale,
    question: &str,
    notes: impl IntoIterator<Item = (&'a str, &'a str)>,
    limit: usize,
) -> Result<Vec<Hit>, FindError> {
    let terms = terms(locale, question)?;
    let mut hits: Vec<Hit> = notes
        .into_iter()
        .filter_map(|(path, text)| score_note(locale, &terms, path, text))
        .collect();
    hits.sort_by(|a, b| {
        b.matched
            .len()
            .cmp(&a.matched.len())
            .then(b.score.cmp(&a.score))
            .then(a.path.cmp(&b.path))
    });
    hits.truncate(limit);
    Ok(hits)
}

/// How well `word` (a note stem) matches `term` (a question stem):
/// 2 for the same stem, 1 for a compound, 0 for none.
fn matches(term: &str, word: &str) -> u32 {
    if term == word {
        return 2;
    }
    let compound = |part: &str, whole: &str| {
        part.chars().count() >= 4
            && whole.chars().count() >= part.chars().count() + 3
            && (whole.starts_with(part) || whole.ends_with(part))
    };
    if compound(term, word) || compound(word, term) {
        1
    } else {
        0
    }
}

/// The best match of `term` among `stems`.
fn best(term: &str, stems: &[String]) -> u32 {
    stems.iter().map(|w| matches(term, w)).max().unwrap_or(0)
}

fn score_note(locale: Locale, terms: &[String], path: &str, text: &str) -> Option<Hit> {
    let stems_of = |s: &str| -> Vec<String> {
        words(s)
            .iter()
            .filter(|w| !is_stopword(locale, w))
            .map(|w| stem(locale, w))
            .collect()
    };
    let name = path
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .trim_end_matches(".md");
    let body_start = body_start(text);
    let lines: Vec<&str> = text.lines().collect();
    let title = lines[body_start.min(lines.len())..]
        .iter()
        .find_map(|l| l.strip_prefix("# "))
        .map(|t| t.trim().to_string())
        .unwrap_or_else(|| name.to_string());
    let title_stems = stems_of(&format!("{title} {}", path.replace(['/', '-', '_'], " ")));

    // Per line: its stems and the heading it sits under.
    let mut heading: Option<String> = None;
    let mut per_line: Vec<(usize, Vec<String>, Option<String>, bool)> = Vec::new();
    for (i, line) in lines.iter().enumerate().skip(body_start) {
        let trimmed = line.trim_start_matches(['>', ' ']).trim();
        let is_heading = trimmed.starts_with('#');
        if is_heading {
            heading = Some(trimmed.trim_start_matches('#').trim().to_string());
        }
        if trimmed.is_empty() {
            continue;
        }
        per_line.push((i, stems_of(trimmed), heading.clone(), is_heading));
    }

    let mut matched = Vec::new();
    let mut score = 0u32;
    for term in terms {
        let in_title = best(term, &title_stems);
        let mut in_body = 0;
        let mut count = 0u32;
        for (_, stems, _, is_heading) in &per_line {
            let m = best(term, stems);
            if m > 0 {
                count += 1;
                in_body = in_body.max(if *is_heading { m * 2 } else { m });
            }
        }
        let weight = (in_title * 3).max(in_body);
        if weight > 0 {
            matched.push(term.clone());
            score += weight * 10 + count.min(5);
        }
    }
    if matched.is_empty() || matched.len() * 2 < terms.len() {
        return None;
    }

    // The quote: the line with the most question words, the first on a tie;
    // a body line before a heading.
    let quote = per_line
        .iter()
        .map(|(i, stems, h, is_heading)| {
            let n = terms.iter().filter(|t| best(t, stems) > 0).count();
            (n, !*is_heading, *i, h)
        })
        .filter(|(n, ..)| *n > 0)
        .max_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(b.2.cmp(&a.2)));
    let (line, quote, heading) = match quote {
        Some((_, _, i, h)) => (i + 1, clip(lines[i]), h.clone()),
        None => {
            // Only the title or path matched: quote the title line.
            let at = lines
                .iter()
                .enumerate()
                .skip(body_start)
                .find(|(_, l)| l.starts_with("# "))
                .map(|(i, _)| i);
            match at {
                Some(i) => (i + 1, clip(lines[i]), None),
                None => (0, title.clone(), None),
            }
        }
    };
    Some(Hit {
        path: path.to_string(),
        title,
        heading,
        line,
        quote,
        matched,
        score,
    })
}

/// The index of the first line after the frontmatter.
fn body_start(text: &str) -> usize {
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return 0;
    }
    for (i, line) in lines.enumerate() {
        if line.trim_end() == "---" {
            return i + 2;
        }
    }
    0
}

/// A line as a quote: without quote marks, at most 240 characters.
fn clip(line: &str) -> String {
    let text = line.trim_start_matches(['>', ' ']).trim();
    if text.chars().count() <= 240 {
        return text.to_string();
    }
    let cut: String = text.chars().take(239).collect();
    format!("{}…", cut.trim_end())
}

/// Lower-case words without accents; anything that is not a letter or a
/// digit separates words.
fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            word.push(fold(c));
        } else if !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

fn fold(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        other => other,
    }
}

/// The secret a question asks for, if any.
fn secret(words: &[String]) -> Option<String> {
    const PARTS: [&str; 8] = [
        "password",
        "passwd",
        "wachtwoord",
        "token",
        "credential",
        "inloggegeven",
        "apikey",
        "passphrase",
    ];
    const WHOLE: [&str; 6] = ["secret", "secrets", "pincode", "pin", "otp", "2fa"];
    for (i, word) in words.iter().enumerate() {
        if PARTS.iter().any(|p| word.contains(p)) || WHOLE.contains(&word.as_str()) {
            return Some(word.clone());
        }
        if word == "api" && words.get(i + 1).is_some_and(|n| n.starts_with("key")) {
            return Some("api key".into());
        }
        if (word == "private" || word == "ssh")
            && words.get(i + 1).is_some_and(|n| n.starts_with("key"))
        {
            return Some(format!("{word} key"));
        }
    }
    None
}

fn is_stopword(locale: Locale, word: &str) -> bool {
    const EN: &[&str] = &[
        "a", "about", "an", "and", "any", "are", "as", "at", "be", "been", "being", "by", "can",
        "could", "did", "do", "does", "for", "from", "had", "has", "have", "how", "i", "in",
        "into", "is", "it", "its", "me", "my", "no", "not", "of", "on", "or", "our", "should",
        "so", "some", "still", "than", "that", "the", "their", "them", "then", "there", "these",
        "they", "this", "those", "to", "us", "was", "we", "were", "what", "when", "where", "which",
        "who", "why", "will", "with", "would", "yet", "you", "your",
    ];
    const NL: &[&str] = &[
        "aan", "al", "als", "bij", "dan", "dat", "de", "deze", "die", "dit", "door", "een", "en",
        "er", "heb", "hebben", "hebt", "heeft", "het", "hier", "hoe", "hun", "ik", "in", "is",
        "je", "jij", "kan", "kun", "kunnen", "maar", "me", "mij", "mijn", "moet", "moeten", "naar",
        "niet", "nog", "nu", "of", "om", "ons", "onze", "ook", "op", "over", "te", "tot", "u",
        "uit", "van", "voor", "waar", "wanneer", "waarom", "was", "wat", "we", "wel", "welk",
        "welke", "werd", "wie", "wij", "wordt", "worden", "ze", "zij", "zijn", "zal", "zullen",
    ];
    let list = match locale {
        Locale::En => EN,
        Locale::Nl => NL,
    };
    list.contains(&word)
}

/// A simple stem: enough to join inflections and derivations of one word.
fn stem(locale: Locale, word: &str) -> String {
    let stem = match locale {
        Locale::En => stem_en(word),
        Locale::Nl => stem_nl(word),
    };
    undouble(stem)
}

fn strip<'a>(word: &'a str, suffixes: &[&str], keep: usize) -> Option<&'a str> {
    suffixes.iter().find_map(|s| {
        word.strip_suffix(s)
            .filter(|rest| rest.chars().count() >= keep)
    })
}

fn stem_en(word: &str) -> String {
    if let Some(rest) = strip(word, &["ies"], 3) {
        return format!("{rest}y");
    }
    const SUFFIXES: [&str; 10] = [
        "ations", "ation", "ments", "ment", "ness", "ings", "ing", "ed", "ly", "es",
    ];
    if let Some(rest) = strip(word, &SUFFIXES, 3) {
        return rest.to_string();
    }
    if word.ends_with('s') && !word.ends_with("ss") && word.chars().count() > 3 {
        return word[..word.len() - 1].to_string();
    }
    word.to_string()
}

fn stem_nl(word: &str) -> String {
    if let Some(rest) = strip(word, &["heden", "heid"], 3) {
        return rest.to_string();
    }
    let mut word = word;
    // A past participle: ge…d or ge…t (gerepareerd → repareer).
    if let Some(rest) = word.strip_prefix("ge")
        && rest.chars().count() >= 5
        && (rest.ends_with('d') || rest.ends_with('t'))
    {
        word = &rest[..rest.len() - 1];
    }
    const SUFFIXES: [&str; 17] = [
        "eerden", "eerde", "aties", "ingen", "lijke", "ische", "atie", "eerd", "eert", "eren",
        "isch", "lijk", "eer", "ing", "en", "e", "s",
    ];
    match strip(word, &SUFFIXES, 3) {
        // A plural s can sit on another suffix: lekkages → lekkage → lekkag.
        Some(rest) if word.ends_with('s') => strip(rest, &SUFFIXES, 3).unwrap_or(rest).to_string(),
        Some(rest) => rest.to_string(),
        None => word.to_string(),
    }
}

/// Drop a doubled last consonant: `lekk` → `lek`, `repairr` → `repair`.
fn undouble(mut word: String) -> String {
    let mut chars = word.chars().rev();
    if let (Some(a), Some(b)) = (chars.next(), chars.next())
        && a == b
        && a.is_alphabetic()
        && !"aeiou".contains(a)
        && word.chars().count() > 3
    {
        word.pop();
    }
    word
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dutch_inflections_share_a_stem() {
        let s = |w| stem(Locale::Nl, w);
        assert_eq!(s("gerepareerd"), s("reparatie"));
        assert_eq!(s("repareren"), s("reparatie"));
        assert_eq!(s("lekkage"), s("lekkages"));
        assert_eq!(s("bevestigd"), s("bevestigd"));
    }

    #[test]
    fn english_inflections_share_a_stem() {
        let s = |w| stem(Locale::En, w);
        assert_eq!(s("repaired"), s("repair"));
        assert_eq!(s("repairs"), s("repairing"));
        assert_eq!(s("deliveries"), s("delivery"));
    }

    #[test]
    fn question_words_drop_common_words() {
        assert_eq!(
            terms(Locale::Nl, "Is het gerepareerd?").unwrap(),
            vec!["repar".to_string()]
        );
        assert_eq!(terms(Locale::Nl, "is het?"), Err(FindError::Empty));
    }

    #[test]
    fn secrets_are_refused() {
        for q in [
            "wat is het wifi-wachtwoord",
            "the API key of the router",
            "github token",
            "Password for the NAS",
            "pincode van de kluis",
        ] {
            assert!(
                matches!(terms(Locale::Nl, q), Err(FindError::Secret(_))),
                "{q}"
            );
        }
        assert!(terms(Locale::Nl, "secretaris van de vereniging").is_ok());
    }

    #[test]
    fn compounds_match_their_parts() {
        let notes = [(
            "dossiers/roof/roof.md",
            "# Roof\n\nDaklekkage boven de keuken.\n",
        )];
        let hits = find(Locale::Nl, "lekkage", notes, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 3);
    }

    #[test]
    fn quote_skips_frontmatter_and_names_its_heading() {
        let text =
            "---\nstatus: repaired\n---\n\n# Boiler\n\n## Status\n\n> Repair not yet confirmed.\n";
        let hits = find(
            Locale::En,
            "is it repaired?",
            [("d/boiler/boiler.md", text)],
            10,
        )
        .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 9);
        assert_eq!(hits[0].quote, "Repair not yet confirmed.");
        assert_eq!(hits[0].heading.as_deref(), Some("Status"));
        assert_eq!(hits[0].title, "Boiler");
    }

    #[test]
    fn half_of_the_words_must_match() {
        let notes = [("a.md", "# Garden\n\nThe hedge needs trimming.\n")];
        assert!(
            find(Locale::En, "boiler pressure hedge", notes, 10)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            find(Locale::En, "boiler hedge", notes, 10).unwrap().len(),
            1
        );
    }
}
