use super::*;
use crate::test_support::work_time;

fn candidate(id: &str, start: u64, end: u64) -> Candidate {
    let name = id.rsplit("::").next().unwrap_or(id);
    Candidate {
        id: id.to_string(),
        name: name.to_string(),
        qualified_name: name.to_string(),
        label: "Function",
        start,
        end,
        overlap: 0,
    }
}

fn owners(candidates: &[Candidate], line: u64) -> Vec<&str> {
    innermost(candidates, line, line)
        .into_iter()
        .map(|i| candidates[i].name.as_str())
        .collect()
}

#[test]
fn a_nested_symbol_wins_over_its_container() {
    let c = [
        candidate("s.ts::Shape", 1, 8),
        candidate("s.ts::Shape::area", 2, 4),
    ];
    assert_eq!(owners(&c, 3), vec!["area"]);
    assert_eq!(owners(&c, 6), vec!["Shape"]);
    assert!(owners(&c, 9).is_empty());
}

/// Codex review of PR #482: `fn a() {} fn b() {}` on one line.
#[test]
fn siblings_on_one_line_all_keep_it() {
    let c = [candidate("m.rs::a", 5, 5), candidate("m.rs::b", 5, 5)];
    assert_eq!(owners(&c, 5), vec!["a", "b"]);
}

/// Codex security review of PR #482: the sweep equals the pairwise
/// definition, and many siblings on one line stay fast.
#[test]
fn the_sweep_matches_the_pairwise_definition() {
    let pairwise = |c: &[Candidate], from: u64, to: u64| -> Vec<usize> {
        let holding: Vec<usize> = (0..c.len())
            .filter(|&i| c[i].start <= from && to <= c[i].end)
            .collect();
        holding
            .iter()
            .copied()
            .filter(|&i| !holding.iter().any(|&j| encloses(&c[i], &c[j])))
            .collect()
    };
    // Overlapping, nested, equal and id-nested ranges around lines 1..12.
    let mut c = Vec::new();
    let mut seed: u64 = 7;
    for n in 0..300 {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let start = 1 + (seed >> 33) % 10;
        let end = start + (seed >> 45) % 4;
        let parent = (seed >> 20) % 6;
        let id = if n % 3 == 0 {
            format!("f.rs::s{parent}")
        } else {
            format!("f.rs::s{parent}::m{n}")
        };
        c.push(candidate(&id, start, end));
    }
    for line in 0..15 {
        assert_eq!(
            innermost(&c, line, line),
            pairwise(&c, line, line),
            "line {line}"
        );
        assert_eq!(innermost(&c, line, line + 1), pairwise(&c, line, line + 1));
    }
    let many: Vec<Candidate> = (0..50_000)
        .map(|n| candidate(&format!("f.rs::C{n}"), 1, 1))
        .collect();
    let (found, worked) = work_time(|| innermost(&many, 1, 1).len());
    assert_eq!(found, 50_000);
    assert!(worked < std::time::Duration::from_secs(10));
}

/// Claude review of PR #482: `class A { m() {} }` on one line.
#[test]
fn on_one_line_the_deeper_id_wins() {
    let c = [candidate("s.ts::A", 3, 3), candidate("s.ts::A::m", 3, 3)];
    assert_eq!(owners(&c, 3), vec!["m"]);
    // `A::mx` is not inside `A::m`.
    let c = [
        candidate("s.ts::A::m", 3, 3),
        candidate("s.ts::A::mx", 3, 3),
    ];
    assert_eq!(owners(&c, 3), vec!["m", "mx"]);
}
