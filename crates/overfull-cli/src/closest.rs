//! `editDistance` and `closest` of `config.ts` (UTF-16 lengths, as in JavaScript).

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[must_use]
pub fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b) = (units(a), units(b));
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 1..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
    }
    d[a.len()][b.len()]
}

/// The option nearest to `word` when it is close enough to be a typo.
#[must_use]
pub fn closest<'a, S: AsRef<str>>(word: &str, options: &'a [S]) -> Option<&'a str> {
    let lower = word.to_lowercase();
    let best = options
        .iter()
        .map(|o| {
            (
                o.as_ref(),
                edit_distance(&lower, &o.as_ref().to_lowercase()),
            )
        })
        .min_by_key(|&(_, d)| d)?;
    (best.1 <= 2.max(word.encode_utf16().count() / 3)).then_some(best.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_typos() {
        let cmds = ["check", "build", "explain"];
        assert_eq!(closest("chek", &cmds), Some("check"));
        assert_eq!(closest("zzzzzzzz", &cmds), None);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }
}
