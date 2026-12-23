// parser::spec::rust_file: what one Rust file declares and binds, read once.
//
// The evidence behind a receiver hint (which `let` binds this name, does a macro
// rebind it, is there one type of that name) is about the enclosing function or
// the whole file. It was read again for each call site, by a walk of the function
// or of the file: a function of 200 calls took 3 s and one of 1,000 more than a
// minute (ADR-0061). This index is one walk of the tree, and each question is a
// lookup by name, limited to the function by position.
//
// A `RustFile` is the source text too (`Deref<Target = str>`), so a reader that
// only needs the text takes `&str`.

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Deref;

use tree_sitter::Node;

use super::rust_live_binding::{reach_of, Reach};
use super::rust_module_scope::Module;
use super::rust_scope::{binds_plainly, collect_identifiers, pattern_of};
use crate::parser::node_text;

const FUNCTION_KIND: &str = "function_item";

/// Item kinds that declare a type a constructor or literal can name.
/// source: tree-sitter-rust 0.24.2 src/node-types.json.
const TYPE_KINDS: [&str; 3] = ["struct_item", "enum_item", "union_item"];

/// One pattern that binds a name.
#[derive(Clone, Copy)]
pub(super) struct Site<'t> {
    pub(super) declaration: Node<'t>,
    pub(super) pattern: Node<'t>,
    /// A parameter, a `let` or a closure parameter; the other forms (`if let`,
    /// `match`, `for`) count only where a name must be bound once.
    pub(super) plain: bool,
    /// Where the binding is live, for a form `rust_live_binding` covers.
    reach: Option<Reach>,
}

impl Site<'_> {
    /// True when the binding is in scope at `call`: a form `rust_live_binding`
    /// covers, whose scope holds the call after its binding point.
    pub(super) fn reaches(&self, call: Node) -> bool {
        self.reach.is_some_and(|reach| reach.holds(call))
    }
}

/// Every site that binds one name.
#[derive(Default)]
struct Sites<'t> {
    /// In the order the declarations open.
    all: Vec<Site<'t>>,
    /// The covered ones as (binding point, index in `all`), by point.
    by_point: Vec<(usize, usize)>,
    /// Where the declarations of a form that is not covered open.
    uncovered: Vec<usize>,
}

/// A function of an `impl`.
#[derive(Clone, Copy)]
pub(super) struct Method<'t> {
    pub(super) function: Node<'t>,
    /// In an `impl` of the type itself, without a trait or type parameters.
    pub(super) inherent: bool,
}

pub(crate) struct RustFile<'t> {
    source: &'t str,
    pub(super) root: Node<'t>,
    sites: HashMap<String, Sites<'t>>,
    /// Where something other than a pattern may bind a name: a macro handed the
    /// name, a `const`, a `static`, a const generic, a `use`.
    rebinders: HashMap<String, Vec<usize>>,
    /// Where a `use` declaration mentions a word.
    use_words: HashMap<String, Vec<usize>>,
    /// The functions, types, aliases, constants and statics, by name.
    items: HashMap<String, Vec<Node<'t>>>,
    /// The new names of `use x as name`.
    aliases: HashSet<String>,
    /// The `impl` blocks by the text of their type, and their methods by that
    /// text and the name.
    impls: HashMap<String, Vec<Node<'t>>>,
    methods: HashMap<(String, String), Vec<Method<'t>>>,
    traits: Vec<Node<'t>>,
    macro_definitions: Vec<Node<'t>>,
    /// The words of the macro calls that stand where an item can.
    item_macro_words: HashSet<String>,
    /// Whether a scoped name or a declaration of the file is called `Clone`.
    pub(super) names_clone: bool,
    /// Answers about a whole module or type, kept once given.
    modules: RefCell<HashMap<usize, Module>>,
    pub(super) std_clone: RefCell<HashMap<String, bool>>,
    pub(super) other_clone: OnceCell<bool>,
}

impl Deref for RustFile<'_> {
    type Target = str;

    fn deref(&self) -> &str {
        self.source
    }
}

/// The words of `text`: its runs of letters, digits and `_`.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
}

/// A `function_item` that is not a method: at file level, in a `mod`, or
/// nested in a body, never in an `impl` or `trait`.
fn is_free_function(function: Node) -> bool {
    match function.parent().map(|p| (p.kind(), p.parent())) {
        Some(("source_file", _)) | Some(("block", _)) => true,
        Some(("declaration_list", Some(owner))) => owner.kind() == "mod_item",
        _ => false,
    }
}

/// True when one of the ascending `positions` falls inside `scope`.
fn any_inside(positions: Option<&Vec<usize>>, scope: Node) -> bool {
    positions.is_some_and(|all| {
        let first = all.partition_point(|&at| at < scope.start_byte());
        all.get(first).is_some_and(|&at| at < scope.end_byte())
    })
}

impl<'t> RustFile<'t> {
    /// Reads the file in one walk, in the order the nodes open.
    ///
    /// precondition: `root` is the root of the tree of `source`.
    pub(crate) fn of(source: &'t str, root: Node<'t>) -> Self {
        let mut file = RustFile {
            source,
            root,
            sites: HashMap::new(),
            rebinders: HashMap::new(),
            use_words: HashMap::new(),
            items: HashMap::new(),
            aliases: HashSet::new(),
            impls: HashMap::new(),
            methods: HashMap::new(),
            traits: Vec::new(),
            macro_definitions: Vec::new(),
            item_macro_words: HashSet::new(),
            names_clone: false,
            modules: RefCell::default(),
            std_clone: RefCell::default(),
            other_clone: OnceCell::new(),
        };
        let mut stack = vec![(root, None)];
        while let Some((node, parent)) = stack.pop() {
            file.read(node, parent);
            let mut cursor = node.walk();
            let from = stack.len();
            stack.extend(node.children(&mut cursor).map(|child| (child, Some(node))));
            stack[from..].reverse();
        }
        for sites in file.sites.values_mut() {
            sites.by_point.sort_unstable();
        }
        file
    }

    fn read(&mut self, node: Node<'t>, parent: Option<Node<'t>>) {
        if !node.is_named() {
            return;
        }
        let kind = node.kind();
        self.read_binding(node, parent);
        match kind {
            "use_declaration" => self.read_use(node),
            "use_as_clause" => {
                if let Some(alias) = node.child_by_field_name("alias") {
                    self.aliases.insert(node_text(self.source, alias));
                }
            }
            "impl_item" => self.read_impl(node),
            "trait_item" => self.traits.push(node),
            "macro_definition" => self.macro_definitions.push(node),
            "macro_invocation" => self.read_macro(node, parent),
            "function_item" | "struct_item" | "enum_item" | "union_item" | "type_item"
            | "const_item" | "static_item" | "const_parameter" => self.read_item(node),
            _ => {}
        }
        if let Some(name) = node.child_by_field_name("name") {
            self.names_clone |= &self.source[name.byte_range()] == "Clone";
        }
    }

    fn read_binding(&mut self, node: Node<'t>, parent: Option<Node<'t>>) {
        let Some(pattern) = pattern_of(node, parent) else {
            return;
        };
        let site = Site {
            declaration: node,
            pattern,
            plain: binds_plainly(node, parent),
            reach: reach_of(node),
        };
        let mut names = HashSet::new();
        collect_identifiers(self.source, pattern, &mut names);
        for name in names {
            let sites = self.sites.entry(name).or_default();
            match site.reach {
                Some(reach) => sites.by_point.push((reach.point, sites.all.len())),
                None => sites.uncovered.push(node.start_byte()),
            }
            sites.all.push(site);
        }
    }

    fn read_use(&mut self, node: Node<'t>) {
        for word in words(&self.source[node.byte_range()]) {
            for map in [&mut self.use_words, &mut self.rebinders] {
                map.entry(word.to_string())
                    .or_default()
                    .push(node.start_byte());
            }
        }
    }

    fn read_item(&mut self, node: Node<'t>) {
        let Some(name) = node.child_by_field_name("name") else {
            return;
        };
        let name = node_text(self.source, name);
        if matches!(
            node.kind(),
            "const_item" | "static_item" | "const_parameter"
        ) {
            let at = self.rebinders.entry(name.clone()).or_default();
            at.push(node.start_byte());
        }
        if node.kind() != "const_parameter" {
            self.items.entry(name).or_default().push(node);
        }
    }

    fn read_impl(&mut self, node: Node<'t>) {
        let Some(ty) = node.child_by_field_name("type") else {
            return;
        };
        let ty = node_text(self.source, ty);
        let inherent = node.child_by_field_name("trait").is_none()
            && node.child_by_field_name("type_parameters").is_none();
        if let Some(body) = node.child_by_field_name("body") {
            let mut cursor = body.walk();
            for function in body.named_children(&mut cursor) {
                let name = function.child_by_field_name("name");
                if let Some(name) = name.filter(|_| function.kind() == "function_item") {
                    let key = (ty.clone(), node_text(self.source, name));
                    let method = Method { function, inherent };
                    self.methods.entry(key).or_default().push(method);
                }
            }
        }
        self.impls.entry(ty).or_default().push(node);
    }

    fn read_macro(&mut self, node: Node<'t>, parent: Option<Node<'t>>) {
        let names = super::rust_macro_binds::names_a_macro_may_rebind(self.source, node);
        for name in names {
            self.rebinders
                .entry(name)
                .or_default()
                .push(node.start_byte());
        }
        if parent.is_some_and(|p| matches!(p.kind(), "source_file" | "declaration_list")) {
            let text = &self.source[node.byte_range()];
            self.item_macro_words
                .extend(words(text).map(str::to_string));
        }
    }

    /// The sites that bind `name` inside `scope`, in the order they open.
    pub(super) fn sites(&self, scope: Node, name: &str) -> &[Site<'t>] {
        let Some(sites) = self.sites.get(name) else {
            return &[];
        };
        let first = sites
            .all
            .partition_point(|s| s.declaration.start_byte() < scope.start_byte());
        let last = sites
            .all
            .partition_point(|s| s.declaration.start_byte() < scope.end_byte());
        &sites.all[first..last]
    }

    /// Of the sites that bind `name` inside `scope`, the one live at `call`: the
    /// one whose binding point is the last before the call among those whose scope
    /// holds it. `None` when none does, or when one of the sites has a form that
    /// `rust_live_binding` does not cover.
    pub(super) fn live_site(&self, scope: Node, name: &str, call: Node) -> Option<Site<'t>> {
        let sites = self.sites.get(name)?;
        if any_inside(Some(&sites.uncovered), scope) {
            return None;
        }
        let before = sites
            .by_point
            .partition_point(|&(point, _)| point <= call.start_byte());
        sites.by_point[..before]
            .iter()
            .rev()
            .take_while(|&&(point, _)| point >= scope.start_byte())
            .map(|&(_, index)| sites.all[index])
            .find(|site| scope.start_byte() <= site.declaration.start_byte() && site.reaches(call))
    }

    /// True when something other than a pattern may bind `name` inside `scope`.
    pub(super) fn may_be_rebound(&self, scope: Node, name: &str) -> bool {
        any_inside(self.rebinders.get(name), scope)
    }

    /// True when a `use` declaration inside `scope` mentions `word`.
    pub(super) fn use_mentions(&self, scope: Node, word: &str) -> bool {
        any_inside(self.use_words.get(word), scope)
    }

    fn items(&self, name: &str) -> &[Node<'t>] {
        self.items.get(name).map_or(&[], Vec::as_slice)
    }

    /// The type called `name`, when it is the only item of that name: a function,
    /// a constant and a static share the value namespace with tuple structs, and
    /// an alias names another type (Rust Reference, "Namespaces").
    pub(super) fn only_type(&self, name: &str) -> Option<Node<'t>> {
        match self.items(name) {
            [item] if TYPE_KINDS.contains(&item.kind()) => Some(*item),
            _ => None,
        }
    }

    /// The free function called `name`, when it is the only one and no other item
    /// but methods has that name (Rust Reference, "Namespaces").
    pub(super) fn only_function(&self, name: &str) -> Option<Node<'t>> {
        let mut found = None;
        for &item in self.items(name) {
            if item.kind() != FUNCTION_KIND {
                return None;
            }
            if is_free_function(item) && found.replace(item).is_some() {
                return None;
            }
        }
        found
    }

    /// True when the file declares a type, an alias, a constant or a static
    /// called `name`.
    pub(super) fn redefines(&self, name: &str) -> bool {
        self.items(name)
            .iter()
            .any(|item| item.kind() != FUNCTION_KIND)
    }

    /// True when the file gives the name `name` to another type: `type name = ..`
    /// or `use path::Real as name`.
    pub(super) fn is_alias(&self, name: &str) -> bool {
        self.aliases.contains(name)
            || self
                .items(name)
                .iter()
                .any(|item| item.kind() == "type_item")
    }

    /// What `question` reads of the module whose body is `body`.
    pub(super) fn module<T>(&self, body: Node, question: impl FnOnce(&Module) -> T) -> T {
        let mut modules = self.modules.borrow_mut();
        let module = modules
            .entry(body.id())
            .or_insert_with(|| Module::of(self.source, body));
        question(module)
    }

    pub(super) fn impls_of(&self, ty: &str) -> &[Node<'t>] {
        self.impls.get(ty).map_or(&[], Vec::as_slice)
    }

    pub(super) fn methods(&self, ty: &str, name: &str) -> &[Method<'t>] {
        let key = (ty.to_string(), name.to_string());
        self.methods.get(&key).map_or(&[], Vec::as_slice)
    }

    pub(super) fn traits(&self) -> &[Node<'t>] {
        &self.traits
    }

    pub(super) fn macro_definitions(&self) -> &[Node<'t>] {
        &self.macro_definitions
    }

    /// True when a macro call that stands where an item can mentions `word`.
    pub(super) fn an_item_macro_mentions(&self, word: &str) -> bool {
        self.item_macro_words.contains(word)
    }
}
