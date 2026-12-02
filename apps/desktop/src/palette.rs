//! The ⌘K palette's matching and picking. A query's characters match in order anywhere in a label
//! (case and whitespace ignored), each at its first occurrence after the last: a match at a word
//! start scores 3, one right after the previous match 2, and every label character skipped costs 1,
//! so an early, tight match beats a later word start. The pick is an entry, not a place in the list,
//! since a poll can change the list under it.

/// How well `query` matches `label`, or None when its letters don't all appear in it in order.
pub fn score(query: &str, label: &str) -> Option<i32> {
    let label: Vec<char> = label.chars().flat_map(char::to_lowercase).collect();
    let (mut at, mut score, mut last) = (0, 0, None);
    for q in query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
    {
        let i = (at..label.len()).find(|&i| label[i] == q)?;
        let word_start = i == 0 || !label[i - 1].is_alphanumeric();
        score += 3 * i32::from(word_start) + 2 * i32::from(last == Some(i.wrapping_sub(1)));
        score -= (i - at) as i32;
        (at, last) = (i + 1, Some(i));
    }
    Some(score)
}

/// The indices of the labels `query` matches, best first; equal ones keep their order. An empty query
/// matches all.
pub fn rank<'a>(query: &str, labels: impl IntoIterator<Item = &'a str>) -> Vec<usize> {
    let mut hits: Vec<(usize, i32)> = (labels.into_iter().enumerate())
        .filter_map(|(i, l)| score(query, l).map(|s| (i, s)))
        .collect();
    hits.sort_by_key(|&(i, s)| (std::cmp::Reverse(s), i));
    hits.into_iter().map(|(i, _)| i).collect()
}

/// Where the highlight is: the picked entry's place, else the top.
pub fn highlight<T: PartialEq>(list: &[T], picked: Option<&T>) -> usize {
    picked
        .and_then(|p| list.iter().position(|x| x == p))
        .unwrap_or(0)
}

/// The entry `by` places from the highlighted one, kept within the list.
pub fn step<T: PartialEq + Clone>(list: &[T], picked: Option<&T>, by: isize) -> Option<T> {
    let last = list.len().checked_sub(1)?;
    let at = highlight(list, picked).saturating_add_signed(by).min(last);
    list.get(at).cloned()
}

/// What ↵ runs: the picked entry while it is listed, the top one when nothing was picked, and nothing
/// when the picked one went (never whatever took its place).
pub fn chosen<T: PartialEq + Clone>(list: &[T], picked: Option<&T>) -> Option<T> {
    match picked {
        Some(p) => list.iter().find(|x| *x == p).cloned(),
        None => list.first().cloned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_match_in_order_ignoring_case_and_spaces() {
        assert!(score("nsh", "New shell").is_some());
        assert!(score("NEW", "new shell").is_some());
        assert!(score("hsn", "New shell").is_none(), "out of order");
        assert!(score("x", "New shell").is_none());
        let l = "Jump to 1 ACME-12 · Fix login";
        assert!(
            score("acme 12", l).is_some(),
            "a space where the label has none"
        );
        assert_eq!(
            score(" acme 12 ", l),
            score("acme12", l),
            "spaces add nothing"
        );
        assert_eq!(
            rank("   ", ["b", "a"]),
            [0, 1],
            "only spaces lists everything"
        );
        assert!(
            score("ss", "Show Queue").is_none(),
            "each label letter matches once"
        );
        assert!(score("école", "École").is_some() && score("ÉCOLE", "école").is_some());
        assert!(
            score("istanbul", "İstanbul").is_some(),
            "a capital whose lowercase is two characters"
        );
    }

    #[test]
    fn word_starts_and_runs_rank_first() {
        let labels = ["Push the board", "Show Queue", "New shell"];
        assert_eq!(rank("sh", labels), [1, 2, 0]);
        assert_eq!(
            rank("q", ["Show Queue", "Quit"]),
            [1, 0],
            "earlier in the label wins"
        );
        assert_eq!(rank("a", ["c a", "b a"]), [0, 1], "a tie keeps the order");
        assert_eq!(
            rank("ab", ["zaxb", "zxab"]),
            [1, 0],
            "a run beats the same letters apart"
        );
    }

    #[test]
    fn a_row_s_number_picks_that_row() {
        let rows = [
            "Jump to 1 ACME-4 · Fix",
            "Jump to 4 ACME-9 · Ship",
            "Jump to 10 ACME-1 · Doc",
            "Jump to 14 ACME-2 · Lint",
        ];
        assert_eq!(rank("j 4", rows)[0], 1);
        assert_eq!(rank("4", rows)[0], 1, "not 14, not a key ending in 4");
        assert_eq!(rank("j 1", rows)[0], 0, "1 and 10 tie: the order breaks it");
    }

    #[test]
    fn the_pick_is_an_entry_that_stays_on_the_list() {
        let list = ['a', 'b', 'c'];
        assert_eq!(step(&list, None, 1), Some('b'), "down from the top");
        assert_eq!(step(&list, None, -1), Some('a'), "up at the top stays");
        assert_eq!(
            step(&list, Some(&'c'), 5),
            Some('c'),
            "down at the bottom stays"
        );
        assert_eq!(
            step(&['x', 'c', 'a'], Some(&'c'), -1),
            Some('x'),
            "from where the pick is now"
        );
        assert_eq!(step::<char>(&[], None, 1), None);
        assert_eq!(
            highlight(&list, Some(&'z')),
            0,
            "a pick that went: the top is shown"
        );
        assert_eq!(chosen(&list, None), Some('a'));
        assert_eq!(
            chosen(&['x', 'b'], Some(&'b')),
            Some('b'),
            "the pick, wherever it moved"
        );
        assert_eq!(
            chosen(&['x', 'y'], Some(&'b')),
            None,
            "never what took a gone pick's place"
        );
        assert_eq!(
            chosen::<char>(&[], None),
            None,
            "Nothing matches runs nothing"
        );
    }

    #[test]
    fn an_empty_query_lists_everything_in_order() {
        assert_eq!(rank("", ["b", "a", "c"]), [0, 1, 2]);
        assert_eq!(rank("zz", ["b", "a"]), Vec::<usize>::new());
    }
}
