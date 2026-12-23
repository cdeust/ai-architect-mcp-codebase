use crate::graph_store::GraphStore;
use std::collections::{HashMap, VecDeque};

#[path = "process_persist.rs"]
mod process_persist;
use process_persist::ProcessBatch;

pub struct ProcessInfo {
    pub name: String,
    pub entry_point: String,
    pub entry_kind: String,
    pub depth: u64,
    pub node_count: u64,
}

// ---------------------------------------------------------------------------
// Entry point detection — source: stages/stage-3c.md §3.1
// ---------------------------------------------------------------------------

struct EntryPoint {
    id: String,
    label: String,
    #[allow(dead_code)]
    name: String,
    qualified_name: String,
    kind: String,
    confidence: f64,
}

/// One entry-point detection rule: a Cypher predicate over the matched
/// function `f`, the `kind` label it assigns, and how much to trust it.
struct EntryRule {
    predicate: &'static str,
    kind: &'static str,
    confidence: f64,
}

/// The detection rules, ORDERED BY DESCENDING SPECIFICITY.
///
/// The order is behaviour: `detect_entry_points` dedupes by id keeping the
/// FIRST match, so a function matching several rules (`KeyboardFocusHandler`
/// matches both the Composable-CamelCase shape and the `*Handler` suffix) is
/// labelled by the most accurate one.
///
/// Bug 6 fix — the original implementation matched only main / test_* / do_*
/// and missed every Android lifecycle callback, Compose function, Worker and
/// ContentProvider CRUD method: on dcp-wealth-android (3,200+ files, 55
/// ViewModels, 12 @Composable in settings-journey alone) exactly ONE process
/// was detected, a Python utility script.
/// source: Pictet-tech-fest benchmark 2026-05-20 / RUST_BUGS_VERIFIED.md
const ENTRY_RULES: &[EntryRule] = &[
    // Explicit harness attributes precede names; annotations are not execution.
    EntryRule {
        predicate: "f.language = 'rust' AND f.entry_kind = 'proof'",
        kind: "proof",
        confidence: 1.0,
    },
    EntryRule {
        predicate: "f.language = 'rust' AND f.entry_kind = 'test'",
        kind: "test",
        confidence: 1.0,
    },
    EntryRule {
        predicate: "f.name = 'main'",
        kind: "main",
        confidence: 1.0,
    },
    // Go program entry. The runtime entry is `func main` in `package main`
    // (caught above), but the idiomatic TESTABLE convention is a thin `func
    // main` delegating to an exported `func Main` that carries the real startup
    // logic (`os.Exit(cli.Main())`). Go is case-sensitive so the lowercase rule
    // cannot catch it; gated to Go because `Main` is not an entry marker
    // elsewhere. Confidence just below the certain lowercase `main`.
    // source: Go spec §"Program execution"; the testscript / cobra `func Main`
    //   convention. Falsified as missing by the issue #64 head-to-head (go-D3).
    EntryRule {
        predicate: "f.language = 'go' AND f.name = 'Main'",
        kind: "main",
        confidence: 0.9,
    },
    EntryRule {
        predicate: "(f.language IS NULL OR f.language <> 'rust') AND f.name STARTS WITH 'test_'",
        kind: "test",
        confidence: 1.0,
    },
    EntryRule {
        predicate: "f.name STARTS WITH 'do_'",
        kind: "handler",
        confidence: 0.8,
    },
    // Android Activity / Fragment / Service / Receiver lifecycle: every
    // lifecycle override is on[A-Z]*. ~5% false-positive in non-Android UI
    // frameworks (e.g. onClick listeners).
    // source: Android SDK reference 2025.
    EntryRule {
        predicate: "f.name =~ '^on[A-Z][A-Za-z]*$'",
        kind: "android_lifecycle",
        confidence: 0.95,
    },
    // ContentProvider CRUD — collides with non-Provider repos, hence weaker.
    // source: android.content.ContentProvider abstract methods.
    EntryRule {
        predicate: "f.name IN ['query', 'insert', 'update', 'delete', 'getType', 'openFile']",
        kind: "android_provider",
        confidence: 0.85,
    },
    // androidx.work.Worker / ListenableWorker / CoroutineWorker.
    // source: androidx.work 2.x — stable name across versions.
    EntryRule {
        predicate: "f.name IN ['doWork', 'createWork']",
        kind: "android_worker",
        confidence: 0.95,
    },
    // Composable SHAPE — CamelCase noun. No @Composable annotation tracking yet
    // (the parser would need annotation capture), so confidence is low: data
    // classes and result wrappers match the same shape.
    // source: Jetpack Compose naming convention — Composables are nouns.
    EntryRule {
        predicate: "f.name =~ '^[A-Z][a-zA-Z0-9]{1,40}$' AND f.visibility IN ['public', 'pub']",
        kind: "composable_candidate",
        confidence: 0.5,
    },
    // JUnit / Vitest patterns beyond the original `test_` prefix.
    EntryRule {
        predicate: "(f.language IS NULL OR f.language <> 'rust') AND f.name STARTS WITH 'test' AND NOT f.name STARTS WITH 'test_'",
        kind: "test",
        confidence: 1.0,
    },
    EntryRule {
        predicate: "(f.language IS NULL OR f.language <> 'rust') AND f.name ENDS WITH 'Test'",
        kind: "test",
        confidence: 1.0,
    },
    // Web-framework handlers that do not fit the do_/Handler pattern.
    EntryRule {
        predicate: "f.name ENDS WITH '_handler' OR f.name ENDS WITH 'Handler'",
        kind: "handler",
        confidence: 0.8,
    },
];

fn detect_entry_points(store: &GraphStore) -> Result<Vec<EntryPoint>, String> {
    let mut entries = Vec::new();
    for rule in ENTRY_RULES {
        query_entries(
            store,
            rule.predicate,
            rule.kind,
            rule.confidence,
            &mut entries,
        )?;
    }
    detect_lib_entries(store, &mut entries)?;

    // Dedupe by id: several rules may match one function. Keep the FIRST, which
    // is the most specific — see ENTRY_RULES' ordering contract.
    // source: persist_processes — a Process node id must be unique, and lbug's
    //   primary-key constraint fires before insert.
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    entries.retain(|e| seen.insert(e.id.clone()));

    Ok(entries)
}

fn query_entries(
    store: &GraphStore,
    filter: &str,
    kind: &str,
    confidence: f64,
    out: &mut Vec<EntryPoint>,
) -> Result<(), String> {
    let cypher = format!("MATCH (f:Function) WHERE {filter} RETURN f.id, f.name, f.qualified_name");
    let qr = store.execute_query(&cypher)?;
    for row in &qr.rows {
        if row.len() < 3 {
            continue;
        }
        out.push(EntryPoint {
            id: row[0].clone(),
            label: "Function".into(),
            name: row[1].clone(),
            qualified_name: row[2].clone(),
            kind: kind.into(),
            confidence,
        });
    }
    Ok(())
}

// Public-visibility strings emitted by each language parser. The original
// implementation accepted only Rust's 'pub' (and the Cypher comparison
// also missed TypeScript's 'export'), silently dropping every JVM, Swift,
// Go, and C public symbol from lib_entry detection. This single string
// caused process-flow tracing to return 1 result on dcp-wealth-android
// (a Python utility) instead of the hundreds of public Kotlin functions
// on the codebase.
// source: src/parser/{java,kotlin,swift,go,c,cpp,objc,python,typescript}.rs visibility outputs.
//   Bug 5 in RUST_BUGS_VERIFIED.md (Pictet-tech-fest benchmark 2026-05-20).
const PUBLIC_VISIBILITY_VALUES: &[&str] = &[
    "pub",    // Rust
    "export", // TypeScript / JavaScript
    "public", // Java, Kotlin, Swift, Go, Python
    "open",   // Swift (more permissive than public)
];

// Extensions whose top-level public functions are candidate library
// entry points. The original implementation hard-coded ".rs" only,
// excluding 9 of the 10 supported languages.
// source: Bug 7 in RUST_BUGS_VERIFIED.md.
const LIB_ENTRY_FILE_EXTENSIONS: &[&str] = &[
    ".rs", // Rust
    ".ts", ".tsx", ".js", ".mjs", ".cjs", ".jsx",  // TypeScript / JavaScript
    ".py",   // Python
    ".java", // Java
    ".kt", ".kts",   // Kotlin
    ".swift", // Swift
    ".go",    // Go
    ".c", ".h", // C (no visibility keyword — handled below)
    ".cc", ".cpp", ".cxx", ".hpp", // C++
    ".m", ".mm", // Objective-C
];

fn ends_with_any(s: &str, suffixes: &[&str]) -> bool {
    suffixes.iter().any(|suf| s.ends_with(suf))
}

fn detect_lib_entries(store: &GraphStore, entries: &mut Vec<EntryPoint>) -> Result<(), String> {
    // Bug 5 fix — widen the visibility list. Cypher IN clause matches any of
    // the language-specific public-visibility strings.
    let in_list = PUBLIC_VISIBILITY_VALUES
        .iter()
        .map(|v| format!("'{v}'"))
        .collect::<Vec<_>>()
        .join(",");
    let cypher = format!(
        "MATCH (f:Function) WHERE f.visibility IN [{in_list}] \
         RETURN f.id, f.name, f.qualified_name"
    );
    let qr = store.execute_query(&cypher)?;
    for row in &qr.rows {
        if row.len() < 3 {
            continue;
        }
        let qn = &row[2];
        let segments: Vec<&str> = qn.split("::").collect();
        // Bug 7 fix — accept any of the 10 supported source extensions,
        // not just .rs.
        if segments.len() == 2 && ends_with_any(segments[0], LIB_ENTRY_FILE_EXTENSIONS) {
            let already = entries.iter().any(|e| e.id == row[0]);
            if !already {
                entries.push(EntryPoint {
                    id: row[0].clone(),
                    label: "Function".into(),
                    name: row[1].clone(),
                    qualified_name: qn.clone(),
                    kind: "lib_entry".into(),
                    confidence: 0.6,
                });
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// BFS process tracing — source: stages/stage-3c.md §3.2
// ---------------------------------------------------------------------------

fn trace_one_process(
    batch: &mut ProcessBatch,
    entry: &EntryPoint,
    call_edges: &HashMap<String, Vec<String>>,
    id_to_label: &HashMap<String, String>,
) {
    let process_id = format!("process::{}", entry.qualified_name);
    let depths = bfs_from_entry(&entry.id, call_edges);
    let max_depth = depths.values().copied().max().unwrap_or(0);
    let symbol_count = depths.len() as u64;
    batch.add_process(entry, &process_id, symbol_count, max_depth);
    batch.add_participants(&depths, &process_id, id_to_label);
}

/// BFS from an entry point along Calls edges, returning every reachable
/// node mapped to its BFS depth — the distance, in calls, from the entry
/// point. BFS visits each node exactly once at its minimal distance, so the
/// map is the shortest-path depth: the ordering of the process's call chain.
/// The map only grows and holds nodes of the graph alone, so the walk ends by
/// itself, however long the chain is.
///
/// source: stages/stage-3c.md §3.2. Ordering fix — the per-node depth was
/// previously collapsed into a `HashSet` plus a single `max_depth`, and the
/// distance was discarded at the call site, flattening the causal chain into
/// an unordered reachability bag. Returning the full id→depth map preserves
/// the chain so `ParticipatesIn` edges can carry the real step number.
fn bfs_from_entry(
    start_id: &str,
    call_edges: &HashMap<String, Vec<String>>,
) -> HashMap<String, u64> {
    let mut depths: HashMap<String, u64> = HashMap::new();
    let mut queue: VecDeque<(String, u64)> = VecDeque::new();

    depths.insert(start_id.to_string(), 0);
    queue.push_back((start_id.to_string(), 0));

    while let Some((node_id, depth)) = queue.pop_front() {
        if let Some(targets) = call_edges.get(&node_id) {
            for target in targets {
                if !depths.contains_key(target) {
                    depths.insert(target.clone(), depth + 1);
                    queue.push_back((target.clone(), depth + 1));
                }
            }
        }
    }
    depths
}

/// Loads id -> label for every Function and Method in the graph. One scan
/// per label (two total) replaces the per-node probes that used to fire
/// for each participant of each process.
fn build_call_target_labels(store: &GraphStore) -> Result<HashMap<String, String>, String> {
    let mut map = HashMap::new();
    for label in &["Function", "Method"] {
        let cypher = format!("MATCH (n:{label}) RETURN n.id");
        let qr = match store.execute_query(&cypher) {
            Ok(q) => q,
            Err(_) => continue,
        };
        for row in &qr.rows {
            if !row.is_empty() {
                map.insert(row[0].clone(), label.to_string());
            }
        }
    }
    Ok(map)
}

fn collect_call_edges(store: &GraphStore) -> Result<HashMap<String, Vec<String>>, String> {
    let mut edges: HashMap<String, Vec<String>> = HashMap::new();
    let call_rels = &[
        ("Calls_Function_Function", "Function", "Function"),
        ("Calls_Function_Method", "Function", "Method"),
        ("Calls_Method_Function", "Method", "Function"),
        ("Calls_Method_Method", "Method", "Method"),
    ];
    for &(rel, from_label, to_label) in call_rels {
        let cypher = format!("MATCH (a:{from_label})-[:{rel}]->(b:{to_label}) RETURN a.id, b.id");
        let qr = match store.execute_query(&cypher) {
            Ok(q) => q,
            Err(_) => continue,
        };
        for row in &qr.rows {
            if row.len() >= 2 {
                edges
                    .entry(row[0].clone())
                    .or_default()
                    .push(row[1].clone());
            }
        }
    }
    Ok(edges)
}

// ---------------------------------------------------------------------------
// Entry point: trace_processes — source: stages/stage-3c.md §3
// ---------------------------------------------------------------------------

pub fn trace_processes(store: &GraphStore) -> Result<u64, String> {
    store.require_entry_metadata()?;
    let entries = detect_entry_points(store)?;
    let call_edges = collect_call_edges(store)?;
    // Single scan: build id -> label once so `ProcessBatch::add_participants`
    // needs zero database probes. source: Fermi audit April 2026.
    let id_to_label = build_call_target_labels(store)?;
    // The processes are written in bulk chunks, not one statement each: one
    // `CREATE` and one `MATCH ... CREATE` per process cost 1.8 s of a second
    // `analyze_codebase` on ripgrep (issue #443). Full chunks are written
    // between processes, so the rows held in memory stay bounded.
    let mut batch = ProcessBatch::default();
    for entry in &entries {
        trace_one_process(&mut batch, entry, &call_edges, &id_to_label);
        batch.flush_full_chunks(store)?;
    }
    batch.write(store)?;
    Ok(entries.len() as u64)
}

// ---------------------------------------------------------------------------
// get_processes — list all processes
// ---------------------------------------------------------------------------

pub fn get_processes(store: &GraphStore) -> Result<Vec<ProcessInfo>, String> {
    let qr = store.execute_query(
        "MATCH (p:Process) RETURN p.id, p.name, p.entry_point_id, \
         p.entry_kind, p.depth, p.symbol_count",
    )?;
    let mut result = Vec::new();
    for row in &qr.rows {
        if row.len() < 6 {
            continue;
        }
        // Found by the 2026-08-25 sweep, not by review: an empty `Process.name`
        // names no process, and this is the `get_processes` tool's own output.
        if row[1].is_empty() {
            continue;
        }
        result.push(ProcessInfo {
            name: row[1].clone(),
            entry_point: row[2].clone(),
            entry_kind: row[3].clone(),
            depth: row[4].parse().unwrap_or(0),
            node_count: row[5].parse().unwrap_or(0),
        });
    }
    Ok(result)
}
