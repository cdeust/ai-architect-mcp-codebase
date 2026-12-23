//! The byte budget of a `CodebaseBrief`.
//!
//! The counts are always there. What they leave is shared between the lists, max-min fair: a list that needs less
//! than an equal share takes what it needs, and the others share the rest. So one long list never empties another,
//! and the result is the longest that an equal share allows.
//! source: Bertsekas and Gallager, Data Networks, 2nd ed., section 6.5.2 (max-min fair allocation).

use std::collections::BTreeMap;

use serde::Serialize;

use super::schema::{BriefWarning, CodebaseBrief};

const TRUNCATED_WARNING_CODE: &str = "budget_truncated";

/// Shortens the lists of `brief` so that its canonical JSON takes at most `max_bytes`, and returns it. A budget
/// that cannot hold the counts is refused, with the one that can.
pub(super) fn enforce_budget(
    brief: &mut CodebaseBrief,
    max_bytes: usize,
) -> Result<String, String> {
    let whole = canonical(brief)?;
    if whole.len() <= max_bytes {
        return Ok(whole);
    }
    mark_truncated(brief);
    let needs = lists(brief).into_iter().map(|list| list.need());
    let needs = needs.collect::<Result<Vec<_>, _>>()?;
    let lists_bytes: usize = needs.iter().sum();
    let counts = canonical(brief)?.len() - lists_bytes;
    let Some(left) = max_bytes.checked_sub(counts) else {
        let least = least_budget(counts, max_bytes);
        return Err(format!(
            "max_bytes {max_bytes} cannot hold the counts of this brief: give at least {least}"
        ));
    };
    for (list, share) in lists(brief).iter_mut().zip(fair_shares(&needs, left)) {
        list.shorten(share)?;
    }
    canonical(brief)
}

/// The least budget whose brief holds the counts, which take `counts` bytes when the budget is `budget`: the brief
/// writes its own budget, so a longer number takes more room. Each pass only adds digits, so the loop ends.
fn least_budget(counts: usize, budget: usize) -> usize {
    let digits = |n: usize| n.to_string().len();
    let others = counts - digits(budget);
    let mut least = counts;
    while others + digits(least) > least {
        least = others + digits(least);
    }
    least
}

fn canonical(brief: &CodebaseBrief) -> Result<String, String> {
    // Round-trip through `serde_json::Value` (BTreeMap-backed) so object keys
    // are strictly lexicographically sorted and match any downstream canonical
    // JSON verifier hashing the returned `brief` object.
    let value = serde_json::to_value(brief).map_err(failed)?;
    serde_json::to_string(&value).map_err(failed)
}

fn failed(e: serde_json::Error) -> String {
    format!("codebase_brief: serialise: {e}")
}

fn mark_truncated(brief: &mut CodebaseBrief) {
    brief.provenance.truncated = true;
    brief.epistemic_gaps.warnings.push(BriefWarning {
        code: TRUNCATED_WARNING_CODE.to_string(),
        message: "the brief is longer than its budget: a list shorter than its total was cut there"
            .to_string(),
    });
}

/// What each list gets of `left` bytes when it needs `needs`.
fn fair_shares(needs: &[usize], mut left: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..needs.len()).collect();
    order.sort_by_key(|&i| needs[i]);
    let mut shares = vec![0; needs.len()];
    for (served, i) in order.into_iter().enumerate() {
        shares[i] = needs[i].min(left / (needs.len() - served));
        left -= shares[i];
    }
    shares
}

/// A list of the brief, whose first items are the most useful.
trait List {
    /// The bytes of its items in the canonical JSON.
    fn need(&self) -> Result<usize, String>;
    /// Keeps the longest prefix of at most `bytes`.
    fn shorten(&mut self, bytes: usize) -> Result<(), String>;
}

/// Each item counts for its text and one separator.
fn fitting(
    sizes: impl Iterator<Item = Result<usize, String>>,
    bytes: usize,
) -> Result<usize, String> {
    let (mut kept, mut used) = (0, 0);
    for size in sizes {
        used += size?;
        if used > bytes {
            break;
        }
        kept += 1;
    }
    Ok(kept)
}

fn size_of<T: Serialize>(item: &T) -> Result<usize, String> {
    Ok(serde_json::to_string(item).map_err(failed)?.len() + 1)
}

impl<T: Serialize> List for Vec<T> {
    fn need(&self) -> Result<usize, String> {
        let bytes: usize = self.iter().map(size_of).sum::<Result<_, _>>()?;
        Ok(bytes.saturating_sub(1))
    }
    fn shorten(&mut self, bytes: usize) -> Result<(), String> {
        // The last item has no separator.
        let kept = fitting(self.iter().map(size_of), bytes + 1)?;
        self.truncate(kept);
        Ok(())
    }
}

impl<V: Serialize> List for BTreeMap<String, V> {
    fn need(&self) -> Result<usize, String> {
        let bytes: usize = self.iter().map(entry_size).sum::<Result<_, _>>()?;
        Ok(bytes.saturating_sub(1))
    }
    fn shorten(&mut self, bytes: usize) -> Result<(), String> {
        let kept = fitting(self.iter().map(entry_size), bytes + 1)?;
        if let Some(first_dropped) = self.keys().nth(kept).cloned() {
            self.split_off(&first_dropped);
        }
        Ok(())
    }
}

fn entry_size<V: Serialize>((key, value): (&String, &V)) -> Result<usize, String> {
    Ok(size_of(key)? + size_of(value)?)
}

fn lists(brief: &mut CodebaseBrief) -> Vec<&mut dyn List> {
    let (architecture, focus, gaps) = (
        &mut brief.architecture,
        &mut brief.focus,
        &mut brief.epistemic_gaps,
    );
    let mut lists: Vec<&mut dyn List> = vec![
        &mut architecture.communities,
        &mut architecture.processes,
        &mut architecture.god_nodes,
        &mut focus.matched_symbols,
        &mut focus.candidate_symbols,
        &mut focus.candidate_terms,
        &mut focus.impacted_communities,
        &mut focus.impacted_processes,
        &mut focus.cochange_partners,
        &mut gaps.parse_incomplete_files,
        &mut gaps.unresolved_samples,
        &mut gaps.pruned_directories,
    ];
    if let Some(extensions) = &mut gaps.no_extraction_by_extension {
        lists.push(extensions);
    }
    lists
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_gives_back_what_it_does_not_need_and_the_long_ones_share_it() {
        assert_eq!(fair_shares(&[10, 500, 0, 900], 210), [10, 100, 0, 100]);
        assert_eq!(fair_shares(&[10, 20], 100), [10, 20]);
        assert_eq!(fair_shares(&[5, 5], 0), [0, 0]);
    }

    #[test]
    fn the_least_budget_holds_its_own_digits() {
        assert_eq!(least_budget(997, 10), 998);
        assert_eq!(least_budget(1_002, 10), 1_004);
        assert_eq!(least_budget(4_000, 3_999), 4_000);
    }

    #[test]
    fn a_shortened_list_takes_at_most_its_share() {
        let bytes = |list: &Vec<String>| serde_json::to_string(list).unwrap().len() - 2;
        let whole: Vec<String> = ["a", "bé", "\"c", "d"].map(String::from).into();
        assert_eq!(whole.need().unwrap(), bytes(&whole));
        for share in 0..=bytes(&whole) {
            let mut list = whole.clone();
            list.shorten(share).unwrap();
            assert!(bytes(&list) <= share);
            let one_more = whole[..(list.len() + 1).min(whole.len())].to_vec();
            assert!(list == whole || bytes(&one_more) > share);
        }
        let map = |n: usize| {
            (0..n)
                .map(|i| (format!("k{i}"), i))
                .collect::<BTreeMap<_, _>>()
        };
        let mut kept = map(9);
        kept.shorten(map(4).need().unwrap()).unwrap();
        assert_eq!(kept, map(4));
    }
}
