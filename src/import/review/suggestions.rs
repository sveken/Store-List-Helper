use super::{Line, ProductNames, normalized};
use std::collections::HashMap;

// Similarities measure spelling, not OCR confidence. Even a perfect reread
// still requires confirmation if the original name didn't match.
const MIN_SCORE: f64 = 0.85;
const MIN_LEAD: f64 = 0.10;

// Only cache spelling comparisons. Saved rules and products already used
// on another line can change during review and are checked on every frame.
#[derive(Default)]
pub struct SuggestionCache {
    names: ProductNames,
    candidates: HashMap<(String, String), Option<i64>>,
}

impl SuggestionCache {
    pub(super) fn refresh(&mut self, names: &ProductNames) {
        if self.names != *names {
            self.names.clone_from(names);
            self.candidates.clear();
        }
    }

    pub(super) fn suggest(&mut self, line: &Line) -> Option<i64> {
        let readings = (normalized(&line.name), normalized(&line.retry_name));
        *self
            .candidates
            .entry(readings)
            .or_insert_with_key(|(first, retry)| suggest(first, retry, &self.names))
    }
}

fn numbers(name: &str) -> impl Iterator<Item = &str> {
    name.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
}

// A reread may restore a missing pack count, but it must not erase or
// contradict a number on the other reading. A damaged suffix like "4P1<"
// can contain a stray digit after the count in the same word.
fn compatible_numbers(name: &str, other: &str) -> bool {
    let mut expected = numbers(name);
    for word in other.split_whitespace() {
        for (i, number) in numbers(word).enumerate() {
            match expected.next() {
                Some(n) if n == number => {}
                None if i == 1 && number.len() == 1 && word.ends_with(['<', '>']) => {}
                _ => return false,
            }
        }
    }
    true
}

fn suggest(first: &str, retry: &str, names: &ProductNames) -> Option<i64> {
    let mut best = 0.0;
    let mut second = 0.0;
    let mut winner = None;
    for (name, &id) in names {
        let original = similarity(first, name);
        let reread = similarity(retry, name);
        let score = original.max(reread);
        if score > best {
            second = best;
            best = score;
            winner = Some((name, id, original >= reread));
        } else if score > second {
            second = score;
        }
    }
    let (name, id, original) = winner?;
    let (reading, other) = if original {
        (first, retry)
    } else {
        (retry, first)
    };
    if best < MIN_SCORE
        || second >= MIN_SCORE
        || best - second < MIN_LEAD
        || !numbers(name).eq(numbers(reading))
        || !compatible_numbers(name, other)
    {
        return None;
    }
    id
}

fn similarity(query: &str, name: &str) -> f64 {
    if query.is_empty() {
        return 0.0;
    }
    // The shorter/longer length ratio bounds the score even with a perfect prefix.
    let (a, b) = (query.chars().count(), name.chars().count());
    if (a.min(b) as f64) < (MIN_SCORE - MIN_LEAD) * a.max(b) as f64 {
        return 0.0;
    }
    strsim::normalized_levenshtein(query, name)
}
