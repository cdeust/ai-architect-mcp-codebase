use crate::common::TempDirExt;
use crate::graph_accuracy_calls_scoring::collect_per_site_calls;
use ai_architect_mcp::{graph_store::GraphStore, indexer, resolver};
use std::collections::BTreeSet;

fn assert_truth(
    files: &[(&str, &str)],
    expected: &[(&str, u64, &str)],
    unbound: Option<(&str, &str)>,
) {
    let tmp = tempfile::tempdir().expect("create fixture").keep_managed();
    let source = tmp.join("source");
    for (name, body) in files {
        let path = source.join("src/main/java/demo").join(name);
        std::fs::create_dir_all(path.parent().expect("fixture parent")).expect("create parent");
        std::fs::write(path, body).expect("write fixture");
    }
    let graph = tmp.join("graph");
    indexer::index_codebase(&source, &graph).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open graph");
    resolver::resolve_graph(&store).expect("resolve");
    if let Some((site_prefix, selector)) = unbound {
        let sites = store
            .execute_query("MATCH (cs:CallSite) RETURN cs.id, cs.callee_name")
            .expect("query syntax sites");
        assert_eq!(
            sites
                .rows
                .iter()
                .filter(|row| row[0].starts_with(site_prefix) && row[1] == selector)
                .count(),
            1,
            "unresolved interface call must remain indexed"
        );
    }
    let observed = collect_per_site_calls(&store);
    let actual: BTreeSet<_> = observed
        .iter()
        .map(|(from, line, to)| (from.as_str(), *line, to.as_str()))
        .collect();
    let expected: BTreeSet<_> = expected.iter().copied().collect();
    let missing: Vec<_> = expected.difference(&actual).collect();
    let spurious: Vec<_> = actual.difference(&expected).collect();
    assert!(
        missing.is_empty() && spurious.is_empty(),
        "missing={missing:?}; spurious={spurious:?}"
    );
}

const CONTROLLER: &str = r#"package demo;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.RestController;

@RestController
public class CartController {
    @GetMapping("/api/cart")
    public int fetchCart() { return CartPricing.currentCart(); }
}
"#;
const PRICING: &str = r#"package demo;
public class CartPricing {
    public static int currentCart() { return 1; }
}
"#;
#[test]
fn java_spring_controller_service_truth() {
    assert_truth(
        &[
            ("CartController.java", CONTROLLER),
            ("CartPricing.java", PRICING),
        ],
        &[(
            "src/main/java/demo/CartController.java::CartController::fetchCart#1",
            8,
            "src/main/java/demo/CartPricing.java::CartPricing::currentCart#1",
        )],
        None,
    );
}

#[test]
fn java_interface_dispatch_without_concrete_receiver_stays_unbound() {
    assert_truth(&[
        ("CartController.java", r#"package demo;
public class CartController {
    public int fromService(CartService service) { return service.total(); }
}
"#),
        ("CartService.java", "package demo;\npublic interface CartService { int total(); }\n"),
        ("CartPricing.java", "package demo;\npublic class CartPricing implements CartService { public int total() { return 1; } }\n"),
        ("LegacyPricing.java", "package demo;\npublic class LegacyPricing implements CartService { public int total() { return 2; } }\n"),
    ], &[], Some(("src/main/java/demo/CartController.java::CartController::fromService#1::call@3:", "total")));
}
