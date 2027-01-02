use crate::common::TempDirExt;
use crate::graph_accuracy_calls_scoring::collect_per_site_calls;
use ai_architect_mcp::{graph_store::GraphStore, indexer, resolver};
use std::collections::BTreeSet;

fn assert_truth(files: &[(&str, &str)], expected: &[(&str, u64, &str)]) {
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
    );
}

#[test]
fn a_call_on_an_interface_means_its_declaration_and_no_implementation() {
    // JLS §15.12.3: the compile-time declaration is that of `CartService`. The two implementations get no edge.
    assert_truth(&[
        ("CartController.java", r#"package demo;
public class CartController {
    public int fromService(CartService service) { return service.total(); }
}
"#),
        ("CartService.java", "package demo;\npublic interface CartService { int total(); }\n"),
        ("CartPricing.java", "package demo;\npublic class CartPricing implements CartService { public int total() { return 1; } }\n"),
        ("LegacyPricing.java", "package demo;\npublic class LegacyPricing implements CartService { public int total() { return 2; } }\n"),
    ], &[(
        "src/main/java/demo/CartController.java::CartController::fromService#1",
        3,
        "src/main/java/demo/CartService.java::CartService::total#1",
    )]);
}

const LEGACY: &str = "package demo; class LegacyPricing { static int currentCart() { return 2; } }";
const CALL: (&str, u64, &str) = (
    "src/main/java/demo/CartController.java::CartController::fetchCart#1",
    8,
    "src/main/java/demo/CartPricing.java::CartPricing::currentCart#1",
);

#[test]
fn java_same_package_static_receiver_is_not_confused_by_homonymous_methods() {
    assert_truth(
        &[
            ("CartController.java", CONTROLLER),
            ("CartPricing.java", PRICING),
            ("LegacyPricing.java", LEGACY),
            (
                "../other/CartPricing.java",
                "package other; public class CartPricing { public static int currentCart() { return 3; } }",
            ),
        ],
        &[CALL],
    );
}

#[test]
fn a_java_name_keeps_its_meaning_among_variables_overloads_and_broken_files() {
    let shadowed = CONTROLLER.replace("fetchCart()", "fetchCart(ManualPricing CartPricing)");
    let overload = "package demo; public class CartPricing {
        public static int currentCart() { return 1; }
        public static int currentCart(int total) { return total; }
    }";
    let of_the_variable = "src/main/java/demo/ManualPricing.java::ManualPricing::currentCart#1";
    for (caller, pricing, extra, target) in [
        // JLS §6.4.2: the parameter hides the class of its name.
        (
            shadowed.as_str(),
            PRICING,
            (
                "ManualPricing.java",
                "package demo; class ManualPricing { int currentCart() { return 3; } }",
            ),
            of_the_variable,
        ),
        // JLS §15.12.2: of the two overloads, one takes no argument.
        (
            CONTROLLER,
            overload,
            ("Other.java", "package demo; record Other(int total) {}"),
            CALL.2,
        ),
        // A file that no compiler takes changes nothing for the others.
        (
            CONTROLLER,
            PRICING,
            ("Partial.java", "package demo; class Partial {"),
            CALL.2,
        ),
        (
            CONTROLLER,
            PRICING,
            ("TarifÉté.java", "package demo; class TarifÉté {}"),
            CALL.2,
        ),
    ] {
        assert_truth(
            &[
                ("CartController.java", caller),
                ("CartPricing.java", pricing),
                ("LegacyPricing.java", LEGACY),
                extra,
            ],
            &[(CALL.0, CALL.1, target)],
        );
    }
}

#[test]
fn java_static_facts_retract_and_recover_on_incremental_reindex() {
    use indexer::{coverage, manifest, IndexOptions};

    let tmp = tempfile::tempdir().expect("create fixture").keep_managed();
    let source = tmp.join("source");
    let package = source.join("src/main/java/demo");
    let graph = tmp.join("graph");
    std::fs::create_dir_all(&package).unwrap();
    let pricing = package.join("CartPricing.java");
    let partial = package.join("Partial.java");
    for (name, body) in [
        ("CartController.java", CONTROLLER),
        ("CartPricing.java", PRICING),
        ("LegacyPricing.java", LEGACY),
    ] {
        std::fs::write(package.join(name), body).unwrap();
    }
    let options = IndexOptions::default();
    let index = indexer::index_codebase_with_language(&source, &graph, &options).unwrap();
    coverage::save(&coverage::coverage_path(&tmp), &index.coverage).unwrap();
    let manifest_path = manifest::manifest_path(&tmp);
    indexer::write_full_manifest(&source, &manifest_path, &options).unwrap();
    let observed = || {
        let store = GraphStore::open_or_create(&graph).unwrap();
        resolver::resolve_graph(&store).unwrap();
        collect_per_site_calls(&store)
    };
    let refresh = || {
        let prior = manifest::load(&manifest_path).unwrap();
        indexer::index_incremental(&source, &graph, &manifest_path, &options, &prior).unwrap();
    };
    let expected = vec![(CALL.0.to_owned(), CALL.1, CALL.2.to_owned())];
    assert_eq!(observed().into_iter().collect::<Vec<_>>(), expected);

    let confidence = || {
        let store = GraphStore::open_or_create(&graph).unwrap();
        let query =
            "MATCH (:CallSite)-[r:Calls_CallSite_Method]->(:Method) RETURN r.resolution_method";
        store.execute_query(query).unwrap().rows.concat()
    };
    assert_eq!(confidence(), ["static-types"]);

    // JLS §15.12.3: a type has no instance method to call, so nothing proves the link any more.
    std::fs::write(&pricing, PRICING.replace("static ", "")).unwrap();
    refresh();
    assert_eq!(observed().into_iter().collect::<Vec<_>>(), expected);
    assert_eq!(confidence(), ["static-types-partial"]);

    std::fs::write(&pricing, PRICING.replace("currentCart", "nextCart")).unwrap();
    refresh();
    assert!(observed().is_empty(), "a link survived its method");

    std::fs::write(&pricing, PRICING).unwrap();
    std::fs::write(&partial, "package demo; class Partial {").unwrap();
    refresh();
    assert_eq!(observed().into_iter().collect::<Vec<_>>(), expected);

    std::fs::remove_file(&partial).unwrap();
    refresh();
    let refreshed = observed();
    assert_eq!(refreshed.iter().cloned().collect::<Vec<_>>(), expected);
    let full = tmp.join("full-graph");
    indexer::index_codebase_with_language(&source, &full, &options).unwrap();
    let store = GraphStore::open_or_create(&full).unwrap();
    resolver::resolve_graph(&store).unwrap();
    assert_eq!(refreshed, collect_per_site_calls(&store));

    // Model a pre-feature artifact: it may be read, but cannot certify
    // unchanged old files by performing a partially populated refresh.
    let store = GraphStore::open_or_create(&graph).unwrap();
    store
        .execute_query("MATCH (m:GraphMarker {id: 'java_fact_form'}) DELETE m")
        .unwrap();
    drop(store);
    assert!(observed().is_empty());
    let prior = manifest::load(&manifest_path).unwrap();
    let Err(error) = indexer::index_incremental(&source, &graph, &manifest_path, &options, &prior)
    else {
        panic!("legacy graph was accepted for incremental writes");
    };
    assert!(error.contains("Java fact form"), "{error}");
}
