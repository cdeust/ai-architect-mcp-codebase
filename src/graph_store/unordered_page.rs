//! One page of the rows of a statement that has no order of its own: they come in the order of a digest of their text,
//! which is the same on every run. A first run counts the rows by share of the digests, a second one keeps the rows of
//! the shares where the page stands: a result of any size takes the memory of these counts and of about one page.
use super::result_rows::{chars_of, decoded, EngineRow, PageRow, RowWindow};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Each row with its digest, which comes first in the order, and how many times the result has it.
type Rows = BTreeMap<(u64, PageRow), u64>;

/// The bits of a digest that name its share.
/// source: the 65,536 counts are 1 MiB, and a result of a hundred million rows puts about 1,500 of them in each.
const SHARE_BITS: u32 = 16;

fn digest(row: &PageRow) -> u64 {
    let mut hasher = DefaultHasher::new();
    row.hash(&mut hasher);
    hasher.finish()
}

fn share_of(digest: u64) -> usize {
    (digest >> (u64::BITS - SHARE_BITS)) as usize
}

#[derive(Clone, Copy, Default)]
struct Share {
    rows: u64,
    chars: usize,
}

/// How many rows a run gave, and the sum of their digests: two runs that differ by a row differ here.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Run {
    rows: u64,
    digests: u64,
}

impl Run {
    fn add(&mut self, digest: u64) {
        self.rows += 1;
        self.digests = self.digests.wrapping_add(digest);
    }
}

/// What a first run says of the rows of a result.
pub(super) struct Census {
    shares: Vec<Share>,
    run: Run,
    /// Every row, when a page has room for them all.
    whole: Option<Rows>,
    window: RowWindow,
}

impl Census {
    pub(super) fn counted(
        rows: impl IntoIterator<Item = EngineRow>,
        window: RowWindow,
    ) -> Result<Self, String> {
        let mut census = Self {
            shares: vec![Share::default(); 1 << SHARE_BITS],
            run: Run::default(),
            whole: Some(Rows::new()),
            window,
        };
        let mut chars = 0;
        for row in rows {
            let row = decoded(row)?;
            let digest = digest(&row);
            let share = &mut census.shares[share_of(digest)];
            share.rows += 1;
            share.chars += chars_of(&row);
            census.run.add(digest);
            chars += chars_of(&row);
            if chars > window.max_chars {
                census.whole = None;
            }
            if let Some(whole) = &mut census.whole {
                *whole.entry((digest, row)).or_default() += 1;
            }
        }
        Ok(census)
    }

    /// How many rows the result has.
    pub(super) fn seen(&self) -> u64 {
        self.run.rows
    }

    /// The rows of the page. `again` runs the statement a second time for the part of its rows that it is given.
    pub(super) fn page(
        self,
        again: impl FnOnce(&Part) -> Result<Rows, String>,
    ) -> Result<Vec<PageRow>, String> {
        if self.window.skip >= self.seen() {
            return Ok(Vec::new());
        }
        if let Some(whole) = self.whole {
            return Ok(cut(whole, self.window));
        }
        let part = self.part();
        let window = RowWindow {
            skip: self.window.skip - part.before,
            ..self.window
        };
        Ok(cut(again(&part)?, window))
    }

    /// From the share of the first row of the page to the one that fills it.
    fn part(&self) -> Part {
        let (mut before, mut from) = (0, 0);
        while before + self.shares[from].rows <= self.window.skip {
            before += self.shares[from].rows;
            from += 1;
        }
        let (mut to, mut chars) = (from, 0);
        while chars <= self.window.max_chars && to + 1 < self.shares.len() {
            to += 1;
            chars += self.shares[to].chars;
        }
        Part {
            from,
            to,
            before,
            run: self.run,
        }
    }
}

/// The shares that hold a page.
pub(super) struct Part {
    from: usize,
    to: usize,
    /// The rows of the shares before them.
    before: u64,
    /// The first run, of every row.
    run: Run,
}

impl Part {
    pub(super) fn rows_of(
        &self,
        rows: impl IntoIterator<Item = EngineRow>,
    ) -> Result<Rows, String> {
        let (mut found, mut run) = (Rows::new(), Run::default());
        for row in rows {
            let row = decoded(row)?;
            let digest = digest(&row);
            run.add(digest);
            if (self.from..=self.to).contains(&share_of(digest)) {
                *found.entry((digest, row)).or_default() += 1;
            }
        }
        if run == self.run {
            Ok(found)
        } else {
            Err(
                "rows_change_between_runs: two runs of this statement gave two results, so it \
                 has no pages; give an ORDER BY to each of its branches that has a LIMIT or a SKIP"
                    .to_owned(),
            )
        }
    }
}

/// The rows of `window`; the one that reaches its characters is the last.
fn cut(rows: Rows, window: RowWindow) -> Vec<PageRow> {
    let (mut skip, mut chars, mut kept) = (window.skip, 0, Vec::new());
    for ((_, row), times) in rows {
        let passed = skip.min(times);
        skip -= passed;
        for _ in passed..times {
            if chars > window.max_chars {
                return kept;
            }
            chars += chars_of(&row);
            kept.push(row.clone());
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use lbug::Value;

    fn rows(from: i64, to: i64) -> impl Iterator<Item = EngineRow> {
        (from..to).map(|i| Ok(vec![Value::Int64(i)]))
    }

    fn window(skip: u64) -> RowWindow {
        RowWindow {
            skip,
            max_chars: 400,
            in_order: false,
        }
    }

    /// Two runs give the rows in two orders, and the pages hold each of them as many times as the result does.
    #[test]
    fn the_pages_hold_each_row_once_and_little_more_than_a_page_in_memory() {
        const N: i64 = 10_000;
        let twice = |i: i64| rows(i, N).chain(rows(0, i)).chain(rows(0, 3));
        let (mut all, mut pages) = (Vec::new(), 0);
        for start in [0, 777, 7_500].into_iter().cycle() {
            let window = window(all.len() as u64);
            let census = Census::counted(twice(start), window).unwrap();
            assert_eq!(census.seen(), N as u64 + 3);
            assert!(census.whole.is_none());
            let page = census.page(|part| {
                let held = part.rows_of(twice(start / 2))?;
                assert!(held.len() < 200, "{} rows held", held.len());
                Ok(held)
            });
            let page = page.unwrap();
            if page.is_empty() {
                break;
            }
            all.extend(page);
            pages += 1;
        }
        assert!(pages > 100, "{pages}");
        let mut all: Vec<i64> = all
            .iter()
            .map(|row| row[0].as_ref().unwrap().parse().unwrap())
            .collect();
        all.sort_unstable();
        let mut expected: Vec<i64> = (0..N).chain(0..3).collect();
        expected.sort_unstable();
        assert!(all == expected, "a row is missing or twice");
    }

    #[test]
    fn a_row_that_the_result_repeats_is_held_once() {
        let same = || (0..100_000).map(|_| Ok(vec![Value::Int64(7)]));
        let census = Census::counted(same(), window(99_998)).unwrap();
        let page = census.page(|part| {
            let held = part.rows_of(same())?;
            assert_eq!(held.len(), 1);
            Ok(held)
        });
        let seven = vec![Some("7".to_owned())];
        assert_eq!(page.unwrap(), [seven.clone(), seven]);
    }

    /// A value that is not set and an empty text are two rows, in a page of one run and in one of two.
    #[test]
    fn an_unset_value_and_an_empty_text_are_two_rows() {
        let unset = || Ok(vec![Value::Null(lbug::LogicalType::String)]);
        let empty = || Ok(vec![Value::String(String::new())]);
        for times in [1, 1_000] {
            let both = || (0..times).flat_map(|_| [unset(), empty()]);
            let first_from = |skip| {
                let census = Census::counted(both(), window(skip)).unwrap();
                let page = census.page(|part| part.rows_of(both())).unwrap();
                page[0][0].clone()
            };
            let mut found = [first_from(0), first_from(times)];
            found.sort_unstable();
            assert_eq!(found, [None, Some(String::new())], "{times}");
        }
    }

    #[test]
    fn a_result_that_a_page_holds_is_read_in_one_run() {
        let census = Census::counted(rows(0, 9), window(4)).unwrap();
        let page = census.page(|_| unreachable!("a second run")).unwrap();
        assert_eq!(page.len(), 5);
        let past = Census::counted(rows(0, 9_000), window(9_000)).unwrap();
        let past = past.page(|_| unreachable!("a second run")).unwrap();
        assert!(past.is_empty());
    }

    #[test]
    fn a_result_that_changes_between_its_runs_is_an_error() {
        let other = |second: Vec<EngineRow>| {
            let census = Census::counted(rows(0, 9_000), window(0)).unwrap();
            census.page(|part| part.rows_of(second))
        };
        // As many rows, and one of them another; then one less.
        for second in [
            rows(0, 8_999).chain(rows(9_000, 9_001)).collect(),
            rows(0, 8_999).collect(),
        ] {
            let error = other(second).unwrap_err();
            assert!(error.starts_with("rows_change_between_runs"), "{error}");
        }
    }
}
