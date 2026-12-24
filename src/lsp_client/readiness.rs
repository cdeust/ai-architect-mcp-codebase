// lsp_client::readiness — wait for the server's own indexing-progress signal
// before the first `textDocument/definition` request.
//
// Split out of `lsp_client.rs` (not folded in) to keep that file under the
// §4.1 500-line cap while it owns the request/response surface.
//
// Two signals, tried in order of precedence:
//
// 1. `experimental/serverStatus` — a notification rust-analyzer sends once
//    the client opts in (capability `experimental.serverStatusNotification:
//    true`, declared in `lsp_client::build_initialize_request`), carrying
//    `quiescent: bool`. `quiescent: true` is the server's own authoritative
//    "caught up" signal — no heuristic involved. source: rust-analyzer's
//    serverStatus LSP extension; re-verified 2026-09-03 against rust-analyzer
//    1.95.0 on the dy-wcet corpus (own probe run, not taken on report):
//    `quiescent: false` (`health: "ok"`) arrives at t=0.18s, `quiescent:
//    true` at t=4.39s, and `textDocument/definition` at the method
//    identifier answers correctly immediately after. PRIMARY signal
//    whenever a server sends it.
//
// 2. workDoneProgress drain-with-a-quiet-window (below) — the FALLBACK for
//    servers that never send `experimental/serverStatus` (pyright,
//    typescript-language-server, measured against the same client), and for
//    rust-analyzer if the notification is ever suppressed. Over the same
//    re-verification run the set of OUTSTANDING `$/progress` tokens dropped
//    to zero TEN times (Fetching, Building CrateGraph, Roots Scanned,
//    Loading proc-macros, cachePriming, then a flycheck run) before
//    quiescence at t=4.39s — a naive "nothing outstanding right now" check
//    would have returned up to nine times too early; the exact count is
//    run-dependent (machine load, cache warmth), the shape is not. This
//    fallback exists because it has no server-authoritative end; it is only
//    consulted when signal 1 never arrives.
//
// source: LSP Specification 3.17 §Progress ($/progress,
// window/workDoneProgress/create) — https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#progress
//
// rust-analyzer answers `textDocument/definition` with `[]` until its
// workspace has finished loading (verified 2026-09-03: `[]` at t=0.4s,
// the correct definition at t=5.7s, same position, same file — see the
// probe transcript this fix is derived from). rust-analyzer reports that
// loading through workDoneProgress: a server-initiated
// `window/workDoneProgress/create` request naming a token, followed by
// `$/progress` notifications on that token with `value.kind` "begin", zero or
// more "report", then "end". A server that never uses progress reporting
// (pyright, typescript-language-server measured against the same client)
// simply never sends either message — this module must not delay those.
//
// The loading is NOT one token: the same transcript shows a SEQUENCE —
// `Fetching` (0.18-0.58s) -> `Building CrateGraph` (0.60s, instant) ->
// `Roots Scanned` (0.60-1.08s, overlapping `Building compile-time-deps`) ->
// a second `Fetching`/`Building CrateGraph`/`Roots Scanned`/
// `Loading proc-macros` round (1.18-1.39s) -> `cachePriming` — the actual
// indexing — ending at 2.27s, after which nothing more arrives. A detector
// that returns the instant the FIRST token's begin/end pair completes (the
// `Fetching` token, at 0.58s) declares readiness a full 1.7s before the
// server can answer a real query — measured directly: `resolved_count: 0`
// in 1.3s wall time against this exact fixture before this fix. The
// detector below instead treats "no NEW token began while none was
// outstanding" as the readiness signal (a debounce), not "the first pair
// ended".

use super::frames::next_frame;
use super::health::{parse_server_status, ServerHealth, ServerHealthLevel, ServerStatus};
use super::protocol::FrameError;
use crate::decisions::language_server::{Ending, Loading, Until};
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

pub use crate::decisions::language_server::ReadinessOutcome;

/// How long `wait_for_ready` treats the absence of workDoneProgress activity
/// as significant, in two roles:
///
/// - Before any token has ever begun: how long to wait before concluding the
///   server does not report progress at all (must exceed a local stdio round
///   trip for the server's own `window/workDoneProgress/create` request —
///   milliseconds, once it decides to send one — and stay far below a real
///   indexing job, so a non-reporting server is never meaningfully delayed).
/// - After every begun token has ended: how long to wait, with nothing
///   outstanding, before concluding no FURTHER token is about to begin (the
///   measured transcript shows successive phases starting up to ~450ms apart
///   — `Fetching` ends 0.58s, `Building CrateGraph` begins 0.60s is typical,
///   but the gap between the FIRST settle and the SECOND `Fetching` round is
///   ~100ms and the widest observed inter-phase gap is well under this).
///
/// Never applied while a token IS outstanding (unended) — that case waits as
/// long as the loading goes forward, whatever the size of the workspace;
/// only the "is anything about to start" question is time-boxed.
///
/// source: provisional heuristic, calibrated against the rust-analyzer
/// transcript in this module's header comment (2026-09-03, dy-wcet-shaped
/// single-crate fixture). Calibrate upward against a measured server whose
/// inter-phase gap legitimately exceeds this — the symptom would be
/// `AllProgressEnded` returned while a later phase was still about to start.
const PROGRESS_QUIET_WINDOW: Duration = Duration::from_millis(500);

/// The workDoneProgress bookkeeping `wait_for_ready` needs between frames —
/// pulled out of the function body so the event loop (below) reads as one
/// screen and stays under §4.2.
struct ProgressState {
    outstanding: HashSet<String>,
    ever_began: bool,
    // When `outstanding` last became (or has always been) empty.
    quiet_since: Instant,
    // Fixed at construction, NOT recomputed per spin: the "never began"
    // case's own quiet window, measured from when the wait started.
    onset: Instant,
    // Set once ANY `experimental/serverStatus` message is observed, even
    // `quiescent: false`. Positive proof the server offers signal 1, so the
    // onset/quiet-window heuristics (built for a server that might report
    // NOTHING) no longer apply — the loop should simply wait for
    // `quiescent: true` as long as the loading goes forward.
    //
    // Regression: without this, a `quiescent: false` arriving right at the
    // start of the wait was a no-op in `apply` — `ever_began` stayed false,
    // so `checkpoint` kept returning the FIXED `onset` (500ms from
    // construction). Under load, that window could expire before the
    // server got around to sending `quiescent: true`, and the loop gave up
    // with `NoProgressReported` — measured directly: `cargo test --lib` at
    // ~500 tests of contention flaked this exact test, panicking with the
    // log stopping at "quiescent_false_sent" and never reaching
    // "quiescent_true_sent". A server that has already proven it reports
    // serverStatus must never be treated as if it might report nothing.
    server_status_seen: bool,
    // What the server has shown of its loading, and when it last showed something new.
    shown: HashSet<u64>,
    advanced: Instant,
}

impl ProgressState {
    fn new() -> Self {
        let now = Instant::now();
        ProgressState {
            outstanding: HashSet::new(),
            ever_began: false,
            quiet_since: now,
            onset: now + PROGRESS_QUIET_WINDOW,
            server_status_seen: false,
            shown: HashSet::new(),
            advanced: now,
        }
    }

    /// Moves the end of the wait, only for a statement about the loading that this wait has not seen yet.
    ///
    /// Why the wait ends. Each time its end moves, `shown` gains an element, and it never loses one. A server has a
    /// finite number of things to say of a workspace (each package, each percentage, each state), so the end stops
    /// moving, and `silence` later the wait is over. A server that repeats itself, goes back and forth between two
    /// states, opens and closes one token for ever or sends anything else than its loading does not move the end at
    /// all. One that never stops inventing new progress cannot be told from one that works: this server runs one
    /// request at a time, so the host ends that request, and the language server with it, by ending this process.
    fn note(&mut self, statement: &Value) {
        let mut hasher = DefaultHasher::new();
        statement.to_string().hash(&mut hasher);
        if self.shown.insert(hasher.finish()) {
            self.advanced = Instant::now();
        }
    }

    /// The next point in time worth waking up for: the wait ends there if the
    /// server says no more, and in any case once it stood still for `silence`.
    fn checkpoint(&self, silence: Duration) -> Result<Instant, String> {
        let standstill = self.advanced + silence;
        let loading = Loading {
            says_its_state: self.server_status_seen,
            some_work: self.ever_began,
            some_work_is_open: !self.outstanding.is_empty(),
        };
        let until = match loading.decide()? {
            Until::Standstill => standstill,
            Until::Onset => self.onset,
            Until::Quiet => self.quiet_since + PROGRESS_QUIET_WINDOW,
        };
        Ok(until.min(standstill))
    }

    /// Records that a `quiescent: false` (or any other non-`true`)
    /// `experimental/serverStatus` was observed — see `server_status_seen`.
    fn note_server_status_activity(&mut self, msg: &Value) {
        self.server_status_seen = true;
        self.note(&msg["params"]);
    }

    fn ended(&self, is_ready: bool) -> Result<ReadinessOutcome, String> {
        Ending {
            is_ready,
            says_its_state: self.server_status_seen,
            some_work: self.ever_began,
            some_work_is_open: !self.outstanding.is_empty(),
        }
        .decide()
    }

    /// Applies one non-quiescent frame: acknowledges a server-initiated
    /// `create`, or updates the outstanding-token set on `$/progress`.
    /// Anything else is not progress-related and is a no-op.
    fn apply(
        &mut self,
        msg: &Value,
        respond_to_create: &mut impl FnMut(i64) -> Result<(), String>,
    ) {
        if let Some(id) = server_workdone_progress_create(msg) {
            // Best-effort: a failed ack just means the server may choose not
            // to progress-report on this token; the wait still proceeds on
            // whatever `$/progress` (if any) follows.
            let _ = respond_to_create(id);
            return;
        }
        match progress_kind(msg) {
            Some((token, ProgressKind::Begin)) => {
                self.ever_began = true;
                self.outstanding.insert(token);
                self.note(&msg["params"]);
            }
            Some((token, ProgressKind::End)) => {
                if self.outstanding.remove(&token) {
                    self.note(&msg["params"]);
                }
                if self.outstanding.is_empty() {
                    self.quiet_since = Instant::now();
                }
            }
            // A report is activity on an ALREADY-outstanding token — it
            // cannot itself make the server quiet (that only happens on the
            // end above).
            Some((token, ProgressKind::Report)) if self.outstanding.contains(&token) => {
                self.note(&msg["params"]);
            }
            Some((_, ProgressKind::Report)) | None => {}
        }
    }
}

/// Tracks the LAST `experimental/serverStatus.health`/`.message` observed
/// during one `wait_for_ready` call, independent of the progress/quiescent
/// bookkeeping `ProgressState` owns — a server can report `health` on every
/// serverStatus message, not only the final `quiescent: true` one (sonde D,
/// `health.rs` module header: `warning` arrives before `error` on the same
/// wait). "Last wins" is deliberate: it is the server's most recent verdict,
/// not its first.
struct HealthTrack {
    level: ServerHealthLevel,
    message: Option<String>,
}

impl HealthTrack {
    fn new() -> Self {
        HealthTrack {
            level: ServerHealthLevel::Unknown,
            message: None,
        }
    }

    fn record(&mut self, status: &ServerStatus) {
        self.level = status.health;
        self.message = status.message.clone();
    }

    fn finish(self, readiness: ReadinessOutcome) -> ServerHealth {
        ServerHealth {
            level: self.level,
            message: self.message,
            readiness,
        }
    }
}

/// Blocks until the server reports quiescence (signal 1, module header), or
/// its workDoneProgress tokens have all ended (signal 2, fallback), or until
/// its loading did not go forward for `silence`, whichever comes first: a
/// workspace loads for as long as its size asks, and only progress keeps the
/// wait open (`ProgressState::note` says why it ends).
/// Acknowledges every
/// `window/workDoneProgress/create` request it observes (the server will not
/// emit `$/progress` for a token it never got acknowledged — LSP 3.17
/// §Progress) and swallows a failure to do so: an unanswered `create`
/// degrades this to a best-effort wait, not a broken handshake.
///
/// Returns the server's health as last observed during the wait (`Unknown`
/// with no message for a server that never sends `experimental/serverStatus`
/// at all), paired with why the wait ended — see `ServerHealth`.
///
/// Any frame that is neither signal — another notification, a stray
/// response — is set aside and left for `read_response_for_id` to find, so
/// this never consumes an answer the caller still needs. `next_frame` alone
/// cannot un-consume a frame, so callers that need the general request/
/// response path AFTER this one must expect it to have already read past
/// any non-progress traffic that arrived during the wait; `LspClient` only
/// calls this once, immediately after the `initialized` notification and
/// before any request whose answer matters, so there is nothing left to
/// preserve.
pub(super) fn wait_for_ready(
    frames: &Receiver<Result<Value, FrameError>>,
    mut respond_to_create: impl FnMut(i64) -> Result<(), String>,
    silence: Duration,
) -> Result<ServerHealth, String> {
    let mut state = ProgressState::new();
    let mut health = HealthTrack::new();
    loop {
        let now = Instant::now();
        let checkpoint = state.checkpoint(silence)?;
        if now >= checkpoint {
            return Ok(health.finish(state.ended(false)?));
        }
        let msg = match next_frame(frames, checkpoint - now) {
            Ok(msg) => msg,
            // A frame that failed to parse is skippable exactly as it is in
            // the request/response loop (frames.rs `UnparseableFrame::Skip`):
            // the stream stays aligned, one bad notification must not end
            // the wait.
            Err(e) if e.is_skippable() => continue,
            // The budget ran out with nothing arriving: `recv_timeout`
            // itself did the waiting, so looping back to the checkpoint
            // check above is not a busy spin — it resolves on the next
            // iteration.
            Err(FrameError::Timeout(_)) => continue,
            // Framing/IO failure (EOF, reader thread gone): `recv_timeout`
            // returns this WITHOUT waiting, so continuing here would busy-
            // spin with nothing left to ever read. Give up now instead.
            Err(_) => return Ok(health.finish(state.ended(false)?)),
        };

        // Signal 1 wins outright, even over a still-outstanding progress
        // token — it is the server's own authoritative answer, not another
        // heuristic to reconcile with the drain below.
        match parse_server_status(&msg) {
            Some(status) => {
                health.record(&status);
                if status.quiescent {
                    return Ok(health.finish(state.ended(true)?));
                }
                // `quiescent: false` is proof the server WILL eventually
                // report `true` — stop applying the workDoneProgress
                // onset/quiet-window heuristics, which exist only for a
                // server that might report nothing at all (see
                // `server_status_seen`).
                state.note_server_status_activity(&msg);
            }
            None => state.apply(&msg, &mut respond_to_create),
        }
    }
}

/// Orchestration entry point for `LspClient::initialize_with_probe`. A free
/// function, not an `LspClient` method — moved out of `impl LspClient`
/// (coding-standards §4.3) because it needs only two of the client's
/// fields.
/// Lives in this module (not `lsp_client.rs`) because it IS the readiness
/// orchestration, not merely a caller of it — `LspClient`'s private fields
/// are reachable here since this module is a child of `lsp_client`.
pub(super) fn client_wait_for_ready(client: &mut super::LspClient) -> Result<(), String> {
    let ack = |id| {
        let ack = json!({ "jsonrpc": "2.0", "id": id, "result": Value::Null });
        client.outbox.send(&ack)
    };
    client.server_health = wait_for_ready(&client.frames, ack, client.timeout)?;
    Ok(())
}

enum ProgressKind {
    Begin,
    Report,
    End,
}

/// `id` when `msg` is a server-initiated `window/workDoneProgress/create`
/// request (has a `method` AND an `id` — a response never carries `method`).
fn server_workdone_progress_create(msg: &Value) -> Option<i64> {
    if msg.get("method").and_then(Value::as_str) != Some("window/workDoneProgress/create") {
        return None;
    }
    msg.get("id").and_then(Value::as_i64)
}

/// `(token, kind)` when `msg` is a `$/progress` notification carrying a
/// `WorkDoneProgress` value (`kind` one of "begin" | "report" | "end" — LSP
/// 3.17 §Progress). The token is stringified once here so both the numeric
/// and string token forms the spec permits compare equal as map keys.
fn progress_kind(msg: &Value) -> Option<(String, ProgressKind)> {
    if msg.get("method").and_then(Value::as_str) != Some("$/progress") {
        return None;
    }
    let params = msg.get("params")?;
    let token = params.get("token")?;
    let token = token
        .as_str()
        .map(str::to_string)
        .or_else(|| token.as_i64().map(|n| n.to_string()))?;
    let kind = params.get("value")?.get("kind")?.as_str()?;
    let kind = match kind {
        "begin" => ProgressKind::Begin,
        "report" => ProgressKind::Report,
        "end" => ProgressKind::End,
        _ => return None,
    };
    Some((token, kind))
}

#[cfg(test)]
#[path = "readiness_tests.rs"]
mod tests;
