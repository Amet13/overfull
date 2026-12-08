//! "Did you mean" suggestions (ported from `log/hints.ts`; the tables are in `data.rs`).

/// Levenshtein distance, giving up (returning `max + 1`) once it exceeds `max`.
fn edit_distance(a: &str, b: &str, max: usize) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return max + 1;
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut current = vec![i];
        let mut row_min = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let value = (previous[j] + 1)
                .min(current[j - 1] + 1)
                .min(previous[j - 1] + cost);
            current.push(value);
            row_min = row_min.min(value);
        }
        if row_min > max {
            return max + 1;
        }
        previous = current;
    }
    previous[b.len()]
}

/// The closest candidate within a distance that scales with the word length.
pub fn closest<'a>(word: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let length = crate::text::utf16_len(word);
    if length < 3 {
        return None;
    }
    let max = if length <= 4 { 1 } else { 2 };
    let mut best = None;
    let mut best_distance = max + 1;
    for &candidate in candidates {
        if candidate == word {
            return None;
        }
        let d = edit_distance(word, candidate, max);
        if d < best_distance {
            best = Some(candidate);
            best_distance = d;
        }
    }
    best
}

/// Looks `key` up in a table of pairs.
pub fn lookup(table: &'static [(&str, &str)], key: &str) -> Option<&'static str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_close_commands() {
        let commands = ["textbf", "section", "label"];
        assert_eq!(closest("textbff", &commands), Some("textbf"));
        assert_eq!(closest("textbf", &commands), None);
        assert_eq!(closest("zz", &commands), None);
        assert_eq!(closest("foobar", &commands), None);
    }
}
