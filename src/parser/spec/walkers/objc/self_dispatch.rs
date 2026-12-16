use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use tree_sitter::Node;

use crate::{
    graph_store::RECEIVER_HINT_VIA_OBJC_SELF,
    parser::{node_field_text, ExtractedNode, LABEL_CALL_SITE, LABEL_METHOD},
};

use super::ObjcFamilySpec;

type Selector = (&'static str, String);

/// The syntax facts of one primary interface or implementation block. A
/// declaration may obstruct traversal, but only a body can be the target.
#[derive(Default)]
pub(super) struct ClassBlock {
    definitions: HashMap<Selector, Option<String>>,
    declarations: HashSet<Selector>,
    callers: Vec<(&'static str, Range<usize>)>,
    uncertain: bool,
}

impl ClassBlock {
    pub(super) fn decline(&mut self) {
        self.uncertain = true;
    }

    pub(super) fn record(
        &mut self,
        method: Node,
        body: Option<Node>,
        first: usize,
        (nodes, source): (&[ExtractedNode], &str),
    ) {
        let Some(n) = nodes.get(first).filter(|n| n.label == LABEL_METHOD) else {
            return;
        };
        let mut cursor = method.walk();
        let kind = match method.children(&mut cursor).next().map(|n| n.kind()) {
            Some("+") => "+",
            Some("-") => "-",
            _ => {
                self.decline();
                return;
            }
        };
        let selector = (kind, n.name.clone());
        let Some(body) = body else {
            self.declarations.insert(selector);
            return;
        };
        self.definitions
            .entry(selector)
            .and_modify(|target| *target = None)
            .or_insert_with(|| (!method.has_error()).then(|| n.qualified_name.clone()));
        let calls = first + 1..nodes.len();
        if nodes[calls.clone()].iter().any(is_self_send)
            && !method.has_error()
            && uses_only_receiver(body, source)
        {
            self.callers.push((kind, calls));
        }
    }
}

#[derive(Default)]
struct Class {
    interface: Option<ClassBlock>,
    implementation: Option<ClassBlock>,
    parent: Option<String>,
    uncertain: bool,
}

#[derive(Default)]
pub(super) struct FileDispatch {
    classes: HashMap<String, Class>,
}

impl FileDispatch {
    pub(super) fn record_class(
        &mut self,
        name: String,
        node: Node,
        spec: &ObjcFamilySpec,
        source: &str,
        block: ClassBlock,
    ) {
        let class = self.classes.entry(name).or_default();
        if node.child_by_field_name(spec.category_field).is_some()
            || node.has_error()
            || node.parent().is_none_or(|p| p.kind() != "translation_unit")
            || block.uncertain
        {
            class.uncertain = true;
            return;
        }
        let parent = node_field_text(source, node, spec.superclass_field);
        if !parent.is_empty() {
            if class.parent.as_ref().is_some_and(|old| *old != parent) {
                class.uncertain = true;
            }
            class.parent = Some(parent);
        }
        let slot = if node.kind() == "class_implementation" {
            &mut class.implementation
        } else {
            &mut class.interface
        };
        if slot.replace(block).is_some() {
            class.uncertain = true;
        }
    }

    /// The nearest class with a matching body is the static target, only
    /// through a chain of known, unambiguous classes in this file. Don't
    /// bypass a declaration in an intervening class without a known body.
    fn target(&self, owner: &str, selector: &Selector) -> Option<&str> {
        let mut seen = HashSet::new();
        let mut current = owner;
        while seen.insert(current) {
            let class = self.classes.get(current).filter(|class| !class.uncertain)?;
            let implementation = class.implementation.as_ref()?;
            if let Some(target) = implementation.definitions.get(selector) {
                return target.as_deref();
            }
            if implementation.declarations.contains(selector)
                || class
                    .interface
                    .as_ref()
                    .is_some_and(|i| i.declarations.contains(selector))
            {
                return None;
            }
            current = class.parent.as_deref()?;
        }
        None
    }

    pub(super) fn attach(self, nodes: &mut [ExtractedNode]) {
        for (owner, class) in &self.classes {
            let Some(implementation) = &class.implementation else {
                continue;
            };
            for (kind, range) in &implementation.callers {
                for call in &mut nodes[range.clone()] {
                    if is_self_send(call) {
                        if let Some(target) = self.target(owner, &(*kind, call.name.clone())) {
                            call.properties
                                .push(("receiver_hint".into(), target.into()));
                        }
                    }
                }
            }
        }
    }
}

fn is_self_send(call: &ExtractedNode) -> bool {
    call.label == LABEL_CALL_SITE
        && call
            .properties
            .iter()
            .any(|(key, value)| key == "receiver_hint_via" && value == RECEIVER_HINT_VIA_OBJC_SELF)
}

/// Be conservative if self is written, declared again or escapes; the
/// ordinary message receiver alone tells us nothing in those methods.
fn uses_only_receiver(root: Node, source: &str) -> bool {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.child_count() == 0 && source.get(node.byte_range()) == Some("self") {
            let is_receiver = node.parent().is_some_and(|p| {
                p.kind() == "message_expression" && p.child_by_field_name("receiver") == Some(node)
            });
            if !is_receiver {
                return false;
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
    true
}
