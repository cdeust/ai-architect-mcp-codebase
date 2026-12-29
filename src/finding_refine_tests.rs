//! Stage 1 from the finding that comes in to the refined artifact that stage 2 asks for: what
//! each call leaves on the disk, what a call made again keeps, and each refusal
//! (stages/stage-1.md, sections 3 to 5 and 9.2).
use super::*;
use crate::finding_extract::run_extract_finding;

const RUN: &str = "run-1";
const FINDING: &str = "FID-1";
const NOT_OURS: &str = "1999-01-01T00:00:00Z";

fn output() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir")
}

fn finding() -> Value {
    json!({
        "id": FINDING,
        "title": "A finding",
        "relevance_category": "bug",
        "component": "parser"
    })
}

fn extract(output: &Path, finding: Value) -> Value {
    run_extract_finding(&json!({"run_id": RUN, "output_dir": output, "finding": finding}))
}

fn refinement(output: &Path) -> Value {
    json!({
        "run_id": RUN,
        "finding_id": FINDING,
        "output_dir": output,
        "refined_prompt": {"text": "Correct the parser", "role_hint": "engineer"},
        "refinement": {
            "added_context": [{"kind": "file", "content": "src/parser.rs"}],
            "orchestrator_version": "2.0.0",
            "refined_at": NOT_OURS
        }
    })
}

fn read(path: impl AsRef<Path>) -> Value {
    let text = fs::read_to_string(path.as_ref()).expect("a file of the stage");
    serde_json::from_str(&text).expect("JSON")
}

fn of_the_finding(output: &Path, name: &str) -> PathBuf {
    let run = output.join(RUNS_DIR_NAME).join(RUN);
    run.join(FINDINGS_DIR_NAME).join(FINDING).join(name)
}

fn index(output: &Path) -> Value {
    read(output.join(RUNS_DIR_NAME).join(RUN).join(INDEX_FILE_NAME))
}

/// The answer without its reason is a failure of the test, so that no refusal is guessed.
fn reason(answer: &Value) -> &str {
    assert_eq!(answer["status"], "error", "{answer}");
    answer["reason"].as_str().expect("a reason")
}

#[test]
fn a_refined_finding_has_the_extracted_one_and_the_time_of_the_tool() {
    let dir = output();
    let extracted = extract(dir.path(), finding());
    assert_eq!(extracted["status"], "ok", "{extracted}");
    let written = read(of_the_finding(dir.path(), EXTRACTED_FILE_NAME));
    assert_eq!(
        written["component"], "parser",
        "a field that no schema names"
    );
    assert_eq!(written["source_form"], "inline");
    let source = read(of_the_finding(dir.path(), SOURCE_FILE_NAME));
    assert_eq!(source.get("relevance_score"), Some(&Value::Null));

    let refined = run_refine_finding(&refinement(dir.path()));
    assert_eq!(refined["status"], "ok", "{refined}");
    assert_eq!(refined["orchestrator_version"], "2.0.0");
    let path = of_the_finding(dir.path(), REFINED_FILE_NAME);
    assert_eq!(refined["artifact_path"], path.to_string_lossy().as_ref());
    assert_eq!(refined["bytes_written"], fs::metadata(&path).unwrap().len());
    let artifact = read(&path);
    assert_eq!(artifact["extracted"], written);
    assert_eq!(artifact["refined_prompt"]["text"], "Correct the parser");
    let context = &artifact["refinement"]["added_context"][0];
    assert_eq!(context["content"], "src/parser.rs");
    let at = &artifact["refinement"]["refined_at"];
    assert!(at.is_string() && at != NOT_OURS, "{at}");

    let entry = &index(dir.path())["findings"][FINDING];
    let relative = format!("{FINDINGS_DIR_NAME}/{FINDING}/{REFINED_FILE_NAME}");
    assert_eq!(entry["artifact_path"], relative);
    assert_eq!(&entry["refined_at"], at);
}

#[test]
fn a_stage_that_runs_again_keeps_what_a_later_one_wrote() {
    let dir = output();
    extract(dir.path(), finding());
    let first = index(dir.path());
    assert!(first["findings"][FINDING].get("refined_at").is_none());
    run_refine_finding(&refinement(dir.path()));
    let verified = IndexEntry {
        verified_at: Some("2026-07-28T00:00:00Z".into()),
        verified: Some(true),
        stage2_path: Some("findings/FID-1/stage-2.verified.json".into()),
        ..IndexEntry::default()
    };
    let mode = MergeMode::PreserveRefinedOnly;
    upsert_index_entry(dir.path(), RUN, FINDING, verified, mode).expect("the index");
    let mut expected = index(dir.path())["findings"][FINDING].clone();
    assert_eq!(expected["orchestrator_version"], "2.0.0");
    assert_eq!(expected["verified"], true);

    let mut again = refinement(dir.path());
    again["refinement"]["orchestrator_version"] = json!("3.0.0");
    run_refine_finding(&again);
    let after = index(dir.path())["findings"][FINDING].clone();
    expected["orchestrator_version"] = json!("3.0.0");
    expected["refined_at"] = after["refined_at"].clone();
    assert_eq!(after, expected, "a second refinement");

    extract(dir.path(), finding());
    let last = index(dir.path());
    assert_eq!(last["findings"][FINDING], expected, "a second extraction");
    assert_eq!(last["started_at"], first["started_at"]);
}

#[test]
fn a_finding_is_read_from_a_file_that_has_one() {
    let dir = output();
    let path = dir.path().join("finding.json");
    for one in [finding(), json!({"findings": [finding()]})] {
        fs::write(&path, one.to_string()).unwrap();
        let answer = extract(dir.path(), json!(path));
        assert_eq!(answer["status"], "ok", "{answer}");
        let written = read(of_the_finding(dir.path(), EXTRACTED_FILE_NAME));
        assert_eq!(written["source_form"], "json_file");
        assert_eq!(written["source_path"], path.to_string_lossy().as_ref());
        assert_eq!(written["component"], "parser");
    }
}

#[test]
fn a_file_that_is_no_finding_is_refused_and_leaves_nothing() {
    let dir = output();
    let path = dir.path().join("finding.json");
    let two = json!({"findings": [finding(), finding()]}).to_string();
    for (text, said) in [
        (two.as_str(), "findings[2]"),
        (r#"{"findings": []}"#, "findings[0]"),
        ("{", "parse finding file"),
        (r#"{"id": 1}"#, "does not match canonical schema"),
        (
            r#"{"id": "a", "title": " ", "relevance_category": "bug"}"#,
            "finding.title is required",
        ),
    ] {
        fs::write(&path, text).unwrap();
        let answer = extract(dir.path(), json!(path));
        assert!(reason(&answer).contains(said), "{text}: {answer}");
    }
    for (named, said) in [
        (json!(dir.path().join("absent.json")), "read finding file"),
        (json!(dir.path().join("a.md")), "not supported in v1"),
        (json!(dir.path().join("a.txt")), "must end in .json"),
        (json!("finding.json"), "must be an absolute path"),
        (json!(7), "must be an object or an absolute path"),
    ] {
        let answer = extract(dir.path(), named);
        assert!(reason(&answer).contains(said), "{answer}");
    }
    assert!(!dir.path().join(RUNS_DIR_NAME).exists());
}

#[test]
fn an_extraction_without_what_it_needs_is_refused() {
    let dir = output();
    let whole = json!({"run_id": RUN, "output_dir": dir.path(), "finding": finding()});
    let with = |key: &str, value: Value| {
        let mut arguments = whole.clone();
        arguments[key] = value;
        arguments
    };
    let of = |key: &str, value: Value| {
        let mut changed = finding();
        changed[key] = value;
        with("finding", changed)
    };
    for (arguments, said) in [
        (json!([]), "arguments must be an object"),
        (json!({"output_dir": dir.path()}), "field 'finding'"),
        (json!({"finding": finding()}), "field 'output_dir'"),
        (
            with("output_dir", json!("runs")),
            "output_dir must be an absolute",
        ),
        (with("run_id", json!(7)), "run_id must be a string"),
        (with("run_id", json!("../run")), "unsafe run_id"),
        (of("id", json!("../FID")), "unsafe finding_id"),
        (of("id", json!(" ")), "finding.id is required"),
        (
            of("relevance_category", json!("")),
            "finding.relevance_category is required",
        ),
        (of("title", json!(7)), "inline finding does not match"),
    ] {
        let answer = run_extract_finding(&arguments);
        assert!(reason(&answer).contains(said), "{answer}");
    }
    assert!(!dir.path().join(RUNS_DIR_NAME).exists());

    let named_by_the_tool = run_extract_finding(&with("run_id", Value::Null));
    let run = named_by_the_tool["run_id"].as_str().expect("a run id");
    assert!(dir.path().join(RUNS_DIR_NAME).join(run).is_dir());
}

#[test]
fn a_refinement_without_what_it_needs_is_refused_by_its_code() {
    let dir = output();
    let whole = refinement(dir.path());
    let code = |arguments: &Value| reason(&run_refine_finding(arguments)).to_string();
    assert_eq!(code(&whole), "no_extraction");
    assert_eq!(code(&json!([])), "bad_request");
    for key in whole.as_object().expect("an object").keys() {
        let mut lacks = whole.clone();
        lacks.as_object_mut().expect("an object").remove(key);
        let answer = run_refine_finding(&lacks);
        assert_eq!(reason(&answer), "bad_request", "{key}");
        let message = answer["message"].as_str().expect("a message");
        assert!(message.contains(&format!("'{key}'")), "{message}");
    }
    for (key, value, expected) in [
        ("run_id", json!("../run"), "unsafe_id"),
        ("finding_id", json!(".hidden"), "unsafe_id"),
        ("output_dir", json!("runs"), "bad_request"),
        ("refined_prompt", json!({"text": 7}), "bad_request"),
        (
            "refined_prompt",
            json!({"text": "", "role_hint": ""}),
            "empty_prompt",
        ),
        ("refinement", json!({}), "bad_request"),
    ] {
        let mut changed = whole.clone();
        changed[key] = value;
        assert_eq!(code(&changed), expected, "{key}");
    }

    extract(dir.path(), finding());
    let run = dir.path().join(RUNS_DIR_NAME).join(RUN);
    fs::write(run.join(INDEX_FILE_NAME), "{").unwrap();
    assert_eq!(code(&whole), "io_error", "an index that is no JSON");
    fs::write(of_the_finding(dir.path(), EXTRACTED_FILE_NAME), "{").unwrap();
    assert_eq!(code(&whole), "corrupt_extraction");
}
