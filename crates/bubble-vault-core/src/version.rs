//! Engine versions and the version ranges a profile or script can require,
//! such as `>=1.1, <2`.

use std::cmp::Ordering;

/// This engine's version.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// A full `major.minor.patch` version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub [u64; 3]);

impl Version {
    pub fn parse(text: &str) -> Result<Self, String> {
        let parts = numbers(text)?;
        let [major, minor, patch] = parts[..] else {
            return Err(format!("not a version (major.minor.patch): {text:?}"));
        };
        Ok(Self([major, minor, patch]))
    }

    /// This engine's version.
    pub fn engine() -> Self {
        Self::parse(ENGINE_VERSION).unwrap_or(Self([0, 0, 0]))
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Eq,
    Gt,
    Ge,
    Lt,
    Le,
}

/// Comparators separated by commas, all of which must hold. Each is `>=`,
/// `>`, `<=`, `<`, `=` or nothing (`=`) followed by a version of one to
/// three numbers. A shorter version stands for every version it starts:
/// `=1.1` matches 1.1.0 to 1.1.x, `<2` is below 2.0.0, `>1.1` is 1.2.0 and
/// up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range(Vec<(Op, Vec<u64>)>);

impl Range {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut out = Vec::new();
        for part in text.split(',') {
            let part = part.trim();
            let (op, rest) = [
                (">=", Op::Ge),
                ("<=", Op::Le),
                (">", Op::Gt),
                ("<", Op::Lt),
                ("=", Op::Eq),
            ]
            .iter()
            .find_map(|(sign, op)| part.strip_prefix(sign).map(|rest| (*op, rest)))
            .unwrap_or((Op::Eq, part));
            let numbers =
                numbers(rest.trim()).map_err(|e| format!("version range {text:?}: {e}"))?;
            if numbers.len() > 3 {
                return Err(format!(
                    "version range {text:?}: too many numbers in {rest:?}"
                ));
            }
            out.push((op, numbers));
        }
        Ok(Self(out))
    }

    pub fn matches(&self, version: Version) -> bool {
        self.0.iter().all(|(op, want)| {
            let cmp = version.0[..want.len()].cmp(want.as_slice());
            match op {
                Op::Eq => cmp == Ordering::Equal,
                Op::Gt => cmp == Ordering::Greater,
                Op::Ge => cmp != Ordering::Less,
                Op::Lt => cmp == Ordering::Less,
                Op::Le => cmp != Ordering::Greater,
            }
        })
    }
}

fn numbers(text: &str) -> Result<Vec<u64>, String> {
    if text.is_empty() {
        return Err("missing version".into());
    }
    text.split('.')
        .map(|n| {
            n.parse::<u64>()
                .map_err(|_| format!("not a version number: {text:?}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(range: &str, version: &str) -> bool {
        Range::parse(range)
            .unwrap()
            .matches(Version::parse(version).unwrap())
    }

    #[test]
    fn ranges_match_like_cargo_comparators() {
        assert!(ok(">=1.1, <2", "1.1.0"));
        assert!(ok(">=1.1, <2", "1.9.3"));
        assert!(!ok(">=1.1, <2", "2.0.0"));
        assert!(!ok(">=1.1, <2", "1.0.9"));
        assert!(ok("1.1", "1.1.7"));
        assert!(!ok("=1.1.0", "1.1.1"));
        assert!(ok(">1.1", "1.2.0"));
        assert!(!ok(">1.1", "1.1.9"));
        assert!(ok("<=1.1", "1.1.9"));
        assert!(!ok("<=1.1", "1.2.0"));
    }

    #[test]
    fn bad_ranges_are_refused() {
        for bad in ["", ">=", "1.x", ">=1.1,", "~1.1", "1.2.3.4"] {
            assert!(Range::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(Version::engine().to_string(), ENGINE_VERSION);
    }
}
