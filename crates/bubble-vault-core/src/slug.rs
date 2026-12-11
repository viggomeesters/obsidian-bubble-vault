//! Kebab-case slugs for file and folder names.

/// Turn a title into a kebab-case slug: lowercase ASCII letters and digits
/// separated by single hyphens. Common accented Latin letters are folded to
/// their base letter. Returns `None` when nothing usable is left.
pub fn slugify(title: &str) -> Option<String> {
    let mut out = String::with_capacity(title.len());
    let mut pending_hyphen = false;
    for ch in title.chars().flat_map(fold) {
        if ch.is_ascii_alphanumeric() {
            if pending_hyphen && !out.is_empty() {
                out.push('-');
            }
            pending_hyphen = false;
            out.push(ch.to_ascii_lowercase());
        } else {
            pending_hyphen = true;
        }
    }
    (!out.is_empty()).then_some(out)
}

/// True when `name` is already a valid kebab-case slug.
pub fn is_kebab(name: &str) -> bool {
    slugify(name).as_deref() == Some(name)
}

pub(crate) fn fold(ch: char) -> impl Iterator<Item = char> {
    let folded: &str = match ch {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => "a",
        'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => "e",
        'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => "i",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'ø' | 'Ø' => "o",
        'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => "u",
        'ý' | 'ÿ' | 'Ý' => "y",
        'ñ' | 'Ñ' => "n",
        'ç' | 'Ç' => "c",
        'ß' => "ss",
        'æ' | 'Æ' => "ae",
        'œ' | 'Œ' => "oe",
        '\'' | '’' => "",
        _ => return Fold::One(Some(ch)),
    };
    Fold::Many(folded.chars())
}

enum Fold {
    One(Option<char>),
    Many(std::str::Chars<'static>),
}

impl Iterator for Fold {
    type Item = char;
    fn next(&mut self) -> Option<char> {
        match self {
            Self::One(c) => c.take(),
            Self::Many(chars) => chars.next(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(
            slugify("Meeting with Zoë & Team!").unwrap(),
            "meeting-with-zoe-team"
        );
        assert_eq!(slugify("  --Q4  planning-- ").unwrap(), "q4-planning");
        assert_eq!(slugify("Alex's café").unwrap(), "alexs-cafe");
        assert_eq!(slugify("Straße"), Some("strasse".into()));
        assert_eq!(slugify("🎉 !!"), None);
    }

    #[test]
    fn kebab_check() {
        assert!(is_kebab("new-office"));
        assert!(!is_kebab("New Office"));
        assert!(!is_kebab("double--hyphen"));
    }
}
