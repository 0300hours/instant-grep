use std::ops::Range;

use crate::search::matcher::FileMatches;

pub(super) fn possible_names(file: &FileMatches) -> impl Iterator<Item = (usize, Range<usize>)> {
    file.matches.iter().flat_map(|line| {
        line.match_ranges
            .iter()
            .filter(move |range| possible_declaration(&line.line, range))
            .map(move |range| (line.line_number, range.clone()))
    })
}

fn possible_declaration(line: &[u8], range: &Range<usize>) -> bool {
    let (Some(before), Some(after)) = (line.get(..range.start), line.get(range.end..)) else {
        return true;
    };
    let before = before.trim_ascii_end();
    let after = after.trim_ascii_start();
    // Same-line member access cannot be part of a declaration name. Keep
    // ambiguous matches, including matches adjacent to comments or line breaks.
    !before.ends_with(b"->")
        && !before.ends_with(b"::")
        && !after.starts_with(b"->")
        && !after.starts_with(b"?->")
        && !after.starts_with(b"::")
}
