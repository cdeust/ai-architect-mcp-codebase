//! What the benchmark writes: the totals of comparison (a), the results.json document and the printed summary.

use crate::measure::Measured;
use serde_json::{json, Value};
use std::path::Path;

/// Comparison (a) aggregates: ids/tabular vs current JSON. Tabular is the
/// apples-to-apples "same information" comparison; ids is the cheapest sweep.
pub(crate) struct Totals {
    json: usize,
    tabular: usize,
    ids: usize,
    tabular_reduction: f64,
    ids_reduction: f64,
}

impl Totals {
    pub(crate) fn of(measured: &[Measured]) -> Totals {
        let json: usize = measured.iter().map(|m| m.json_chars).sum();
        let tabular: usize = measured.iter().map(|m| m.tabular_chars).sum();
        let ids: usize = measured.iter().map(|m| m.ids_chars).sum();
        Totals {
            json,
            tabular,
            ids,
            tabular_reduction: pct_reduction(json, tabular),
            ids_reduction: pct_reduction(json, ids),
        }
    }
}

/// Assembles the results.json document from the per-query measurements and
/// the comparison aggregates.
pub(crate) fn build_results(measured: &[Measured], t: &Totals, files_chars: usize) -> Value {
    let per_query: Vec<Value> = measured
        .iter()
        .map(|m| {
            json!({
                "label": m.label,
                "question": m.question,
                "rows": m.row_count,
                "json_chars": m.json_chars,
                "tabular_chars": m.tabular_chars,
                "ids_chars": m.ids_chars,
                "tabular_reduction_pct": pct_reduction(m.json_chars, m.tabular_chars),
                "ids_reduction_pct": pct_reduction(m.json_chars, m.ids_chars),
            })
        })
        .collect();
    let files_ratio = files_chars as f64 / t.tabular.max(1) as f64;
    json!({
        "workload": "fixed 5-query structural workload on a generated fixture repo",
        "token_proxy": "characters of compact JSON serialization (~4 chars per token)",
        "comparison_a_ids_tabular_vs_json": {
            "json_total_chars": t.json,
            "tabular_total_chars": t.tabular,
            "ids_total_chars": t.ids,
            "tabular_reduction_pct": t.tabular_reduction,
            "ids_reduction_pct": t.ids_reduction,
            "meets_30pct_criterion": t.tabular_reduction >= 30.0 || t.ids_reduction >= 30.0,
        },
        "comparison_b_graph_vs_files": {
            "graph_tabular_total_chars": t.tabular,
            "grep_read_transcript_chars": files_chars,
            "files_to_graph_ratio": round2(files_ratio),
            "note": "comparison (b) is a SCRIPTED simulation of a grep/read transcript, NOT a live agent run",
        },
        "per_query": per_query,
    })
}

/// Writes results.json next to this crate's Cargo.toml and prints the
/// human-readable summary.
pub(crate) fn write_and_print(results: &Value, t: &Totals, files_chars: usize) {
    let out_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("results.json");
    let pretty = serde_json::to_string_pretty(results).expect("encode results");
    std::fs::write(&out_path, &pretty).expect("write results.json");

    let (json_total, tabular_total, ids_total) = (t.json, t.tabular, t.ids);
    let (tabular_reduction, ids_reduction) = (t.tabular_reduction, t.ids_reduction);
    let files_ratio = files_chars as f64 / t.tabular.max(1) as f64;
    println!("== token_surface_bench ==");
    println!(
        "(a) ids/tabular vs current JSON over 5 queries:\n    json={json_total}  tabular={tabular_total} ({tabular_reduction:.1}% less)  ids={ids_total} ({ids_reduction:.1}% less)"
    );
    println!(
        "(b) graph (tabular) vs scripted grep/read transcript:\n    graph={}  files={files_chars}  files/graph = {:.1}x",
        tabular_total, files_ratio
    );
    println!("wrote {}", out_path.display());
    println!(
        "meets >=30% criterion (a): {}",
        tabular_reduction >= 30.0 || ids_reduction >= 30.0
    );
}

/// Percentage reduction of `compact` relative to `base` (positive = smaller).
fn pct_reduction(base: usize, compact: usize) -> f64 {
    if base == 0 {
        return 0.0;
    }
    round2((base as f64 - compact as f64) / base as f64 * 100.0)
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}
