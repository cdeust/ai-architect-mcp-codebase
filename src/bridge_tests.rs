//! Names, and the argument that lists the sibling graphs.

use super::*;

#[test]
fn last_segment_strips_qualifiers() {
    assert_eq!(last_segment("mod.rs::Type::method"), "method");
    assert_eq!(last_segment("main.rs::foo"), "foo");
    assert_eq!(last_segment("self.bar"), "bar");
    assert_eq!(last_segment("foo"), "foo");
    assert_eq!(last_segment("a::b::c.d"), "d");
}

#[test]
fn empty_arg_is_noop() {
    let args = json!({});
    let s = SiblingGraphs::from_arg(&args, Path::new("/tmp/self_graph"));
    assert!(s.is_empty());
}

/// They used to go unsaid when every sibling was missing: the question then read as one that names none.
#[test]
fn missing_paths_are_named_not_fatal() {
    let args = json!({ "sibling_graphs": ["/nonexistent/graph-bbb", "/nonexistent/graph-aaa", "/nonexistent/graph-bbb"] });
    let s = SiblingGraphs::from_arg(&args, Path::new("/tmp/self_graph"));
    assert!(!s.is_empty());
    let answer = foreign_callers(&s, "f");
    assert!(answer.found.is_empty());
    assert_eq!(
        answer.skipped,
        ["/nonexistent/graph-aaa", "/nonexistent/graph-bbb"]
    );
}

#[test]
fn self_path_is_excluded() {
    let args = json!({ "sibling_graphs": ["/tmp/self_graph"] });
    let s = SiblingGraphs::from_arg(&args, Path::new("/tmp/self_graph"));
    assert!(s.is_empty());
}

#[test]
fn non_array_arg_is_noop() {
    let args = json!({ "sibling_graphs": "not-an-array" });
    let s = SiblingGraphs::from_arg(&args, Path::new("/tmp/self_graph"));
    assert!(s.is_empty());
}
