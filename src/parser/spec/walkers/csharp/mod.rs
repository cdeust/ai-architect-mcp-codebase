//! The C# walker (ADR-0069): one file to its symbols, its usings and its call sites.
//!
//! - `declarations`, `members`: namespaces, types and members;
//! - `bodies`: the calls of a member, with the local names in reach (`scope`);
//! - `targets`: the type that a place asks for;
//! - `text`: how types and signatures are written;
//! - `branches`: the branches of `#if` that the grammar leaves unread.
//!
//! A name is known by the byte it begins at. The readings of `branches` keep each position, so a declaration or a call
//! that two readings show is written once, and what is new in the second one is added.

mod bodies;
mod branches;
mod declarations;
mod members;
mod scope;
mod targets;
mod text;

use std::collections::{HashMap, HashSet};

use tree_sitter::{Node, Parser};

use super::super::csharp::{called_name_node, CSHARP_SPEC};
use super::{end_line_of, line_of, WalkCtx};
use crate::parser::{
    collect_error_ranges, count_parse_errors, node_text, parse_tree_too_deep, parse_with_timeout,
    qual, ExtractedNode, ExtractedRef, ParseResult, LABEL_CALL_SITE, LABEL_METHOD, MAX_TREE_DEPTH,
};
use scope::STEP;

/// The walk of one file, over each of its readings.
struct Walk<'a> {
    ctx: WalkCtx<'a>,
    source: &'a str,
    /// The id of each declaration, by the byte its name begins at.
    declared: HashMap<usize, String>,
    /// The bytes at which a called name is written down.
    called: HashSet<usize>,
    /// The names of the local functions of the file.
    local_functions: HashSet<String>,
}

/// Who calls: the member a body belongs to.
#[derive(Clone, Copy)]
struct Caller<'c> {
    id: &'c str,
    /// The names that may stand for a method given by its name.
    methods: &'c HashSet<String>,
}

/// What a declaration is, beside its name.
struct Declaration {
    label: &'static str,
    visibility: String,
    properties: Vec<(String, String)>,
}

/// Reads one C# file.
///
/// precondition: `source` is at most `MAX_PARSE_BYTES` long.
/// postcondition: every range the readings could not follow is in `error_ranges`; `Err` only when the file itself
/// cannot be parsed in time or nests deeper than `MAX_TREE_DEPTH`.
pub(crate) fn parse_csharp(source: &str, file_path: &str) -> Result<ParseResult, String> {
    let mut parser = Parser::new();
    parser
        .set_language(&(CSHARP_SPEC.ts_language)())
        .map_err(|e| format!("failed to set the C# language: {e}"))?;
    let tree = parse_with_timeout(&mut parser, source)?;
    let root = tree.root_node();
    if parse_tree_too_deep(root, MAX_TREE_DEPTH) {
        return Err(format!(
            "parse_tree_too_deep: exceeds {MAX_TREE_DEPTH} levels (adversarial or generated nesting)"
        ));
    }
    let mut walk = Walk {
        ctx: WalkCtx::new(source, file_path, None, HashMap::new()),
        source,
        declared: HashMap::new(),
        called: HashSet::new(),
        local_functions: HashSet::new(),
    };
    walk.file(root, file_path);
    let mut errors = count_parse_errors(root);
    let mut ranges = collect_error_ranges(root);
    let others = branches::other_readings(source);
    ranges.extend(&others.unread);
    for text in &others.texts {
        let Ok(tree) = parse_with_timeout(&mut parser, text) else {
            ranges.push((1, end_line(source)));
            continue;
        };
        let root = tree.root_node();
        if parse_tree_too_deep(root, MAX_TREE_DEPTH) {
            ranges.push((1, end_line(source)));
            continue;
        }
        walk.file(root, file_path);
        errors += count_parse_errors(root);
        ranges.extend(collect_error_ranges(root));
    }
    ranges.sort_unstable();
    ranges.dedup();
    Ok(ParseResult {
        nodes: walk.ctx.nodes,
        refs: walk.ctx.refs,
        parse_errors: errors,
        error_ranges: ranges,
    })
}

fn end_line(source: &str) -> u32 {
    u32::try_from(source.lines().count().max(1)).unwrap_or(u32::MAX)
}

impl<'a> Walk<'a> {
    /// One reading of the file: its declarations under `file_path`, and its top-level statements.
    fn file(&mut self, root: Node, file_path: &str) {
        self.local_functions
            .extend(local_function_names(self.source, root));
        self.declarations(root, file_path);
        self.top_level_statements(root, file_path);
    }

    /// Writes down the declaration `node`, named by its `name` field, under `scope`, and gives its id. A declaration an
    /// earlier reading showed keeps its id.
    fn define(&mut self, node: Node, declaration: Declaration, scope: &str) -> Option<String> {
        let name = node.child_by_field_name("name")?;
        let text = node_text(self.source, name);
        self.define_as(node, (name.start_byte(), &text), declaration, scope)
    }

    /// `define`, for a declaration whose name is not a field: `(where it stands, the name)`.
    fn define_as(
        &mut self,
        node: Node,
        name: (usize, &str),
        declaration: Declaration,
        scope: &str,
    ) -> Option<String> {
        let (at, name) = name;
        if name.is_empty() {
            return None;
        }
        if let Some(known) = self.declared.get(&at) {
            return Some(known.clone());
        }
        let id = self.unique(qual(scope, name), node);
        let kind = match declaration.label {
            LABEL_METHOD => "HasMethod",
            crate::parser::LABEL_FIELD => "HasField",
            crate::parser::LABEL_VARIANT => "HasVariant",
            _ => "Defines",
        };
        self.ctx.nodes.push(ExtractedNode {
            label: declaration.label.to_string(),
            name: name.to_string(),
            qualified_name: id.clone(),
            start_line: line_of(node),
            end_line: end_line_of(node),
            visibility: declaration.visibility,
            properties: declaration.properties,
        });
        self.ctx.refs.push(ExtractedRef {
            kind: kind.to_string(),
            from_qualified_name: scope.to_string(),
            to_qualified_name: id.clone(),
        });
        self.declared.insert(at, id.clone());
        Some(id)
    }

    /// `id`, or `id@line` for the next overload, or `id@line#column` for one more on the same line: the forms that
    /// `call_evidence::strip_definition_number` takes off when it compares names.
    fn unique(&mut self, id: String, node: Node) -> String {
        let (line, column) = (line_of(node), node.start_position().column + 1);
        let tried = [
            id.clone(),
            format!("{id}@{line}"),
            format!("{id}@{line}#{column}"),
        ];
        let free = tried
            .into_iter()
            .find(|it| self.ctx.emitted_qns.insert(it.clone()));
        free.unwrap_or(id)
    }

    /// Writes down the call `node` of `caller`: the name it calls, the value it is called on, and its shape
    /// (`member(…)`, `direct(…)`, `new(…)` with what is known of each argument, or `group`).
    fn call(&mut self, node: Node, caller: &Caller, receiver: Option<String>, shape: String) {
        let conventions = CSHARP_SPEC.conventions;
        let callee = match node.kind() {
            "identifier" => Some(node_text(self.source, node)),
            "constructor_initializer" | "implicit_object_creation_expression" => {
                Some(created_name(receiver.as_deref()))
            }
            _ => conventions.call_callee(self.source, node),
        };
        let Some(callee) = callee else {
            return;
        };
        if !self
            .called
            .insert(called_name_node(node).unwrap_or(node).start_byte())
        {
            return;
        }
        let seq = self.ctx.next_seq();
        let mut entry = conventions.call_entry(self.source, node, caller.id, &callee, seq);
        entry.properties.push(("callee_shape".to_string(), shape));
        if let Some(receiver) = receiver {
            entry
                .properties
                .push(("receiver_hint".to_string(), receiver));
        }
        self.ctx.nodes.push(ExtractedNode {
            label: LABEL_CALL_SITE.to_string(),
            name: entry.name,
            qualified_name: entry.qualified_name.clone(),
            start_line: entry.start_line,
            end_line: entry.end_line,
            visibility: entry.visibility,
            properties: entry.properties,
        });
        self.ctx.refs.push(ExtractedRef {
            kind: entry.ref_kind.to_string(),
            from_qualified_name: caller.id.to_string(),
            to_qualified_name: entry.qualified_name,
        });
    }
}

/// `List` for `:List<Foo>?`, `base` for `base`, `new` when the source does not name the type.
fn created_name(target: Option<&str>) -> String {
    let written = target.filter(|it| !it.contains([STEP, '=']));
    let written = written.unwrap_or("new").trim_start_matches(':');
    let plain = written.split(['<', '?']).next().unwrap_or(written);
    plain.rsplit('.').next().unwrap_or(plain).to_string()
}

/// The names of the functions that the bodies of a file declare: like a method, one can be given by its name.
fn local_function_names(source: &str, root: Node) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.kind() == "local_function_statement" {
            names.insert(crate::parser::node_field_text(source, node, "name"));
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    names
}
