//! Literal HTTP contract evidence, not an ordinary Calls edge or a deployment
//! claim. The Angular and Spring extractors share one exact path vocabulary.
mod angular;
mod spring;

use super::super::ts_receiver::ReceiverScopes;
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

#[derive(Default)]
pub(super) struct HttpContracts {
    angular_imports: Option<angular::Imports>,
    angular_fields: HashMap<usize, HashSet<String>>,
    spring_imports: Option<spring::Imports>,
    spring_controllers: HashMap<usize, Option<spring::Controller>>,
}

impl HttpContracts {
    pub(super) fn angular(
        &mut self,
        source: &str,
        call: Node<'_>,
        receivers: &mut ReceiverScopes,
    ) -> Option<String> {
        angular::outbound(self, source, call, receivers)
    }

    pub(super) fn spring(&mut self, source: &str, method: Node<'_>) -> Option<String> {
        spring::inbound(self, source, method)
    }
}

fn children(node: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    let mut cursor = node.walk();
    let mut more = cursor.goto_first_child();
    std::iter::from_fn(move || {
        while more {
            let item = cursor.node();
            more = cursor.goto_next_sibling();
            if item.is_named()
                && !matches!(item.kind(), "comment" | "line_comment" | "block_comment")
            {
                return Some(item);
            }
        }
        None
    })
}

fn text<'a>(source: &'a str, node: Node<'_>) -> &'a str {
    &source[node.byte_range()]
}

fn literal<'a>(source: &'a str, node: Node<'_>) -> Option<&'a str> {
    if !matches!(node.kind(), "string" | "string_literal") || node.has_error() {
        return None;
    }
    let raw = text(source, node);
    let quote = raw.chars().next()?;
    if !matches!(quote, '\'' | '"') {
        return None;
    }
    let body = raw.strip_prefix(quote)?.strip_suffix(quote)?;
    (!body.contains(['\\', '\'', '"'])).then_some(body)
}

fn path(value: &str) -> Option<&str> {
    let segments = value.strip_prefix('/')?;
    if segments.is_empty() {
        return Some(value);
    }
    segments
        .split('/')
        .all(|segment| {
            !segment.is_empty()
                && segment != "."
                && segment != ".."
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        })
        .then_some(value)
}

fn path_join(prefix: &str, suffix: &str) -> Option<String> {
    // Refuse ambiguous slash joining rather than rewriting the application's URL.
    let combined = match (prefix, suffix) {
        ("", "") => "/".to_owned(),
        ("", leaf) => leaf.to_owned(),
        (base, "") => base.to_owned(),
        (base, leaf) => format!("{base}{leaf}"),
    };
    path(&combined).map(str::to_owned)
}

fn root(mut node: Node<'_>) -> Node<'_> {
    while let Some(parent) = node.parent() {
        node = parent;
    }
    node
}
