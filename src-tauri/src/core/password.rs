// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Making and judging backup passwords.

use rand::RngExt;
use serde::Serialize;

/// No 0/o, 1/l/i, or u/v: this gets copied by hand onto paper.
const LETTERS: &[u8] = b"abcdefghjkmnpqrstwxyz23456789";

/// Six groups of four, about 116 bits.
pub fn generate() -> String {
    let mut rng = rand::rng();
    (0..6)
        .map(|_| (0..4).map(|_| char::from(LETTERS[rng.random_range(0..LETTERS.len())])).collect::<String>())
        .collect::<Vec<_>>()
        .join("-")
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Strength {
    TooShort,
    Weak,
    Fair,
    Strong,
}

/// A rough guide. Length does most of the work against offline guessing.
pub fn strength(p: &str) -> Strength {
    let n = p.chars().count();
    if n < 10 {
        return Strength::TooShort;
    }
    let distinct = p.chars().collect::<std::collections::HashSet<_>>().len();
    let kinds = [
        p.chars().any(|c| c.is_lowercase()),
        p.chars().any(|c| c.is_uppercase()),
        p.chars().any(|c| c.is_ascii_digit()),
        p.chars().any(|c| !c.is_alphanumeric()),
    ]
    .iter()
    .filter(|b| **b)
    .count();
    let low = p.to_lowercase();
    let common = ["password", "123456", "qwerty", "letmein", "backup", "abcdef"].iter().any(|w| low.contains(w));
    if distinct < 6 || (common && n < 20) {
        Strength::Weak
    } else if n >= 18 || (n >= 14 && kinds >= 3) {
        Strength::Strong
    } else {
        Strength::Fair
    }
}

/// Compares what was typed with the real one, forgiving only stray spaces at
/// the ends.
pub fn matches(typed: &str, real: &str) -> bool {
    typed.trim() == real
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_passwords_are_strong_and_different() {
        let (a, b) = (generate(), generate());
        assert_ne!(a, b);
        assert_eq!(a.len(), 29);
        assert_eq!(strength(&a), Strength::Strong);
    }

    #[test]
    fn weak_ones_are_called_weak() {
        assert_eq!(strength("short"), Strength::TooShort);
        assert_eq!(strength("password1234"), Strength::Weak);
        assert_eq!(strength("aaaaaaaaaaaaaaaaaaaaaaa"), Strength::Weak);
    }
}
