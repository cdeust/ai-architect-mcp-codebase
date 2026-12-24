// client.rs — the MCP server under measure: its process, one call, and an answer read to its last page.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

/// Parse the MCP envelope `{content:[{text: "..."}]}` and return the inner
/// JSON payload the tool produced.
fn parse_tool_payload(resp: &Value) -> Result<Value, String> {
    let text = extract_text(resp)?;
    serde_json::from_str(&text).map_err(|e| format!("payload parse: {e}"))
}

/// Pull `content[0].text` out of an MCP response.
fn extract_text(resp: &Value) -> Result<String, String> {
    resp.get("content")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|e| e.get("text"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("tool response missing content[0].text: {resp}"))
}

/// MCP client that owns a child process + its stdio pipes + a request id.
pub struct McpClient {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl McpClient {
    /// Spawn the MCP binary with piped stdio.
    pub fn spawn(binary: &Path) -> Result<Self, String> {
        let mut child = Command::new(binary)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("spawn {:?}: {e}", binary))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = BufReader::new(child.stdout.take().ok_or("no stdout")?);
        Ok(McpClient {
            child,
            stdin,
            stdout,
            next_id: 1,
        })
    }

    /// Send the initialize handshake; required before any tool calls.
    pub fn initialize(&mut self) -> Result<(), String> {
        let _ = self.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "bench_end_result", "version": "0.0.1"},
            }),
        )?;
        self.notification("notifications/initialized", json!({}))?;
        Ok(())
    }

    /// The JSON that one call of a tool answers with: one page of it, when its lists are long.
    pub fn answer(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        let envelope = self.request("tools/call", json!({"name": name, "arguments": args}))?;
        parse_tool_payload(&envelope)
    }

    /// The answer with every entry of its lists, page after page (ADR-0061).
    pub fn whole_answer(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        every_page(args, |args| self.answer(name, args))
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        self.send(&msg)?;
        self.read_response(id)
    }

    fn notification(&mut self, method: &str, params: Value) -> Result<(), String> {
        let msg = json!({"jsonrpc": "2.0", "method": method, "params": params});
        self.send(&msg)
    }

    fn send(&mut self, msg: &Value) -> Result<(), String> {
        let line = serde_json::to_string(msg).map_err(|e| format!("serialize: {e}"))?;
        writeln!(self.stdin, "{}", line).map_err(|e| format!("write: {e}"))?;
        self.stdin.flush().map_err(|e| format!("flush: {e}"))
    }

    fn read_response(&mut self, id: u64) -> Result<Value, String> {
        // Read lines until we get one whose id matches.  Ignore notifications.
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            if Instant::now() > deadline {
                return Err(format!("timeout waiting for id={id}"));
            }
            let mut line = String::new();
            let n = self
                .stdout
                .read_line(&mut line)
                .map_err(|e| format!("read: {e}"))?;
            if n == 0 {
                return Err("mcp server closed stdout".to_string());
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let v: Value = serde_json::from_str(trimmed)
                .map_err(|e| format!("json parse {trimmed:?}: {e}"))?;
            if v.get("id").and_then(|x| x.as_u64()) == Some(id) {
                if let Some(err) = v.get("error") {
                    return Err(format!("mcp error: {err}"));
                }
                return Ok(v.get("result").cloned().unwrap_or(Value::Null));
            }
        }
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Asks for the pages of an answer until one has no `next_offset`, and gives them as one.
fn every_page(
    args: &Value,
    mut ask: impl FnMut(&Value) -> Result<Value, String>,
) -> Result<Value, String> {
    let mut args = args.clone();
    let mut whole = ask(&args)?;
    let lists = paged_lists(&whole);
    let mut next = whole["next_offset"].as_u64();
    let mut at = args["offset"].as_u64().unwrap_or(0);
    while let Some(offset) = next {
        if offset <= at {
            return Err(format!("the page after {at} starts at {offset}"));
        }
        at = offset;
        args["offset"] = json!(offset);
        let mut page = ask(&args)?;
        next = page["next_offset"].as_u64();
        if paged_lists(&page) != lists {
            return Err(format!("the page at {offset} has other lists: {page}"));
        }
        append(&mut whole, &mut page, &lists);
    }
    Ok(whole)
}

/// The names of the lists that the pages divide: the last word of each path of `paged_lists`, or `rows`, which
/// `query_graph` pages alone.
fn paged_lists(answer: &Value) -> Vec<String> {
    let Some(paths) = answer["paged_lists"].as_array() else {
        return vec!["rows".to_string()];
    };
    let paths = paths.iter().filter_map(Value::as_str);
    let last = |path: &str| path.rsplit('.').next().unwrap_or(path).to_string();
    paths.map(last).collect()
}

/// Adds to each of these lists of `whole`, wherever it stands, the entries that `page` has of it.
fn append(whole: &mut Value, page: &mut Value, lists: &[String]) {
    let (Some(whole), Some(page)) = (whole.as_object_mut(), page.as_object_mut()) else {
        return;
    };
    for (key, value) in whole {
        let Some(more) = page.get_mut(key) else {
            continue;
        };
        match (value.as_array_mut(), more.as_array_mut()) {
            (Some(entries), Some(more)) if lists.contains(key) => entries.append(more),
            _ => append(value, more, lists),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pages of one entry of each of these answers, as a server that has room for one gives them.
    fn served(pages: &[Value]) -> Result<(Value, Vec<Value>), String> {
        let (mut left, mut asked) = (pages.iter(), Vec::new());
        let whole = every_page(&json!({"graph_path": "g"}), |args| {
            asked.push(args["offset"].clone());
            left.next().cloned().ok_or("no page left".to_string())
        });
        whole.map(|whole| (whole, asked))
    }

    #[test]
    fn an_answer_is_read_to_its_last_page_wherever_its_lists_stand() {
        let page = |calls: Value, flags: Value, next: Value| {
            let relationships = json!({"calls": calls, "kinds": ["Function"]});
            let mut page = json!({"relationships": relationships, "report": {"flags": flags}});
            page["paged_lists"] = json!(["calls", "report.flags"]);
            page["next_offset"] = next;
            page
        };
        let pages = [
            page(json!(["a"]), json!([]), json!(1)),
            page(json!(["b"]), json!(["x"]), json!(3)),
            page(json!([]), json!(["y"]), Value::Null),
        ];
        let (whole, asked) = served(&pages).unwrap();
        assert_eq!(whole["relationships"]["calls"], json!(["a", "b"]));
        assert_eq!(whole["relationships"]["kinds"], json!(["Function"]));
        assert_eq!(whole["report"]["flags"], json!(["x", "y"]));
        assert_eq!(asked, [Value::Null, json!(1), json!(3)]);
    }

    #[test]
    fn the_rows_of_a_query_are_read_to_the_last() {
        let pages = [
            json!({"columns": ["n"], "rows": [["1"]], "next_offset": 1}),
            json!({"columns": ["n"], "rows": [["2"]]}),
        ];
        let (whole, _) = served(&pages).unwrap();
        assert_eq!(whole["rows"], json!([["1"], ["2"]]));
        assert_eq!(whole["columns"], json!(["n"]));
    }

    #[test]
    fn a_page_that_does_not_go_on_or_fails_is_an_error() {
        let first = json!({"rows": [["1"]], "next_offset": 1});
        assert!(served(&[first.clone(), first.clone()]).is_err());
        assert!(served(std::slice::from_ref(&first)).is_err());
        let failed = json!({"status": "error", "paged_lists": ["other"]});
        assert!(served(&[first, failed]).is_err());
    }
}
