use crate::common::TempDirExt;
use ai_architect_mcp::{graph_store::GraphStore, indexer, resolver};
use std::fs;

const CLIENT: &str = r#"import { HttpClient } from '@angular/common/http';
export class CartClient {
    constructor(private readonly http: HttpClient) {}
    load() { return this.http.get('/api/cart'); }
}
"#;

const SERVER: &str = r#"package demo;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RestController;

@RestController
@RequestMapping("/api")
public class CartController {
    @GetMapping("/cart")
    public int fetchCart() { return 1; }
}
"#;

// Source-level correlation. Do not equate this evidence (including the unique
// literal declaration) with the actual deployment binding or a Calls edge.
fn correlate() -> String {
    let sep = if cfg!(windows) { r"\\" } else { "/" };
    format!("MATCH (m:Method)         WHERE m.language = 'java' AND m.id STARTS WITH 'service{sep}' AND m.http_contract_key <> ''         WITH m.http_contract_key AS route_key, collect(m.id) AS candidates         WHERE size(candidates) = 1         MATCH (c:CallSite)         WHERE c.language = 'typescript' AND c.id STARTS WITH 'web{sep}' AND c.http_contract_key = route_key         RETURN c.id AS call_id, c.line AS call_line, candidates[1] ORDER BY call_id")
}

fn check(files: &[(&str, &str)], expected: bool) {
    let temp = tempfile::tempdir().expect("create fixture").keep_managed();
    let source = temp.join("source");
    for (path, body) in files {
        let file = source.join(path);
        fs::create_dir_all(file.parent().expect("fixture parent")).expect("create parent");
        fs::write(file, body).expect("write fixture");
    }
    let graph = temp.join("graph");
    indexer::index_codebase(&source, &graph).expect("index");
    let store = GraphStore::open_or_create(&graph).expect("open graph");
    resolver::resolve_graph(&store).expect("resolve ordinary calls");
    let rows = store
        .execute_query(&correlate())
        .expect("query contract")
        .rows;
    if expected {
        let [row] = rows.as_slice() else {
            panic!("expected exactly one declared contract: {rows:?}");
        };
        assert!(row[0]
            .replace('\\', "/")
            .starts_with("web/cart.ts::CartClient::load::call@4:"));
        assert_eq!(row[1], "4");
        assert!(
            row[2]
                .replace('\\', "/")
                .starts_with("service/CartController.java::CartController::fetchCart#"),
            "{row:?}"
        );
        let ordinary = crate::graph_accuracy_calls_scoring::collect_per_site_calls(&store);
        assert!(ordinary
            .iter()
            .all(|(_, _, to)| !to.contains("::CartController::fetchCart")));
    } else {
        assert!(
            rows.is_empty(),
            "ambiguous or unsupported contract: {rows:?}"
        );
    }
}

#[test]
fn angular_literal_get_matches_exact_spring_declaration() {
    check(
        &[
            ("web/cart.ts", CLIENT),
            ("service/CartController.java", SERVER),
        ],
        true,
    );
}

#[test]
fn angular_contract_matches_literal_paths_with_passive_options() {
    for (http, spring) in [
        (
            "get('/api/cart', { params: { page: 1 }, observe: 'response' })",
            "GetMapping",
        ),
        (
            "post('/api/cart', { id: 1 }, { responseType: 'text' })",
            "PostMapping",
        ),
    ] {
        let client = CLIENT.replace("get('/api/cart')", http);
        let server = SERVER.replace("GetMapping", spring);
        check(
            &[
                ("web/cart.ts", &client),
                ("service/CartController.java", &server),
            ],
            true,
        );
    }
}

#[test]
fn angular_contract_does_not_infer_paths_from_opaque_options() {
    for (args, spring) in [
        ("get('/api/cart', options)", "GetMapping"),
        ("get('/api/cart', { context: policy })", "GetMapping"),
        (
            "post('/api/cart', { id: 1 }, { observe: 'response' }, extra)",
            "PostMapping",
        ),
    ] {
        let client = CLIENT.replace("get('/api/cart')", args);
        let server = SERVER.replace("GetMapping", spring);
        check(
            &[
                ("web/cart.ts", &client),
                ("service/CartController.java", &server),
            ],
            false,
        );
    }
}

#[test]
fn angular_contract_keeps_lexical_this_not_function_this() {
    for (body, expected) in [
        ("return [1].map(() => this.http.get('/api/cart'));", true),
        (
            "return [1].map(function (this: CartClient) { return this.http.get('/api/cart'); });",
            false,
        ),
    ] {
        let client = CLIENT.replace("return this.http.get('/api/cart');", body);
        check(
            &[
                ("web/cart.ts", &client),
                ("service/CartController.java", SERVER),
            ],
            expected,
        );
    }
}

#[test]
fn angular_contract_declines_an_injected_field_replaced_in_constructor() {
    let property = "constructor(private readonly http: HttpClient) {}";
    for (constructor, expected) in [
        ("constructor(private readonly http: HttpClient, another: HttpClient) { this.http = another; }", false),
        ("other = 0; constructor(private readonly http: HttpClient) { this.other = 1; }", true),
        ("constructor(private readonly http: HttpClient, another: HttpClient) { this['http'] = another; }", false),
        ("constructor(private readonly http: HttpClient, another: HttpClient) { const makeBase = (_client: HttpClient) => class {}; class Local extends makeBase(this.http = another) {} void Local; }", false),
    ] {
        let client = CLIENT.replace(property, constructor);
        check(&[("web/cart.ts", &client), ("service/CartController.java", SERVER)], expected);
    }
}

#[test]
fn unrelated_lexical_this_does_not_invalidate_the_angular_client() {
    let client = CLIENT.replace(
        "constructor(private readonly http: HttpClient) {}",
        "constructor(private readonly http: HttpClient) { const other = function (this: {http: number}) { this.http = 1; }; void other; }",
    );
    check(
        &[
            ("web/cart.ts", &client),
            ("service/CartController.java", SERVER),
        ],
        true,
    );
}

#[test]
fn spring_contract_rejects_a_shadowed_mapping_annotation() {
    let shadowed = SERVER.replace(
        "public class CartController {",
        "public class CartController { @interface GetMapping { String value(); }",
    );
    check(
        &[
            ("web/cart.ts", CLIENT),
            ("service/CartController.java", &shadowed),
        ],
        false,
    );
    check(
        &[
            ("web/cart.ts", CLIENT),
            ("service/CartController.java", SERVER),
            (
                "service/OtherController.java",
                &shadowed.replace("CartController", "OtherController"),
            ),
        ],
        true,
    );
}

#[test]
fn spring_contract_honors_a_qualified_prefix_and_competing_mapping() {
    let qualified = SERVER.replace(
        "@RequestMapping(",
        "@org.springframework.web.bind.annotation.RequestMapping(",
    );
    check(
        &[
            ("web/cart.ts", CLIENT),
            ("service/CartController.java", &qualified),
        ],
        true,
    );
    let root = CLIENT.replace("'/api/cart'", "'/cart'");
    check(
        &[
            ("web/cart.ts", &root),
            ("service/CartController.java", &qualified),
        ],
        false,
    );
    let competing = SERVER.replace(
        "@GetMapping(",
        "@org.springframework.web.bind.annotation.PostMapping(\"/other\") @GetMapping(",
    );
    check(
        &[
            ("web/cart.ts", CLIENT),
            ("service/CartController.java", &competing),
        ],
        false,
    );
}

#[test]
fn fully_qualified_spring_names_ignore_lexical_trivia_not_invalid_trees() {
    let qualified = SERVER
        .replace(
            "@RestController",
            "@org.springframework.web.bind.annotation.RestController",
        )
        .replace(
            "@RequestMapping(",
            "@org.springframework.web.bind.annotation /* prefix */ . RequestMapping(",
        )
        .replace(
            "@GetMapping(",
            "@org.springframework.web.bind.annotation.GetMapping(",
        );
    check(
        &[
            ("web/cart.ts", CLIENT),
            ("service/CartController.java", &qualified),
        ],
        true,
    );
    let root = CLIENT.replace("'/api/cart'", "'/cart'");
    check(
        &[
            ("web/cart.ts", &root),
            ("service/CartController.java", &qualified),
        ],
        false,
    );
    let invalid = qualified.replace("return 1;", "return +;");
    check(
        &[
            ("web/cart.ts", CLIENT),
            ("service/CartController.java", &invalid),
        ],
        false,
    );
}

#[test]
fn spring_contract_does_not_infer_a_root_path_for_an_unresolved_hierarchy() {
    let server = SERVER.replace(
        "@RequestMapping(\"/api\")\npublic class CartController {",
        "public class CartController implements CartApi {",
    ) + "\n@RequestMapping(\"/api\") interface CartApi {}\n";
    let root_path = CLIENT.replace("'/api/cart'", "'/cart'");
    check(
        &[
            ("web/cart.ts", &root_path),
            ("service/CartController.java", &server),
        ],
        false,
    );
}

#[test]
fn angular_spring_contract_declines_duplicate_handlers() {
    let duplicate = SERVER.replace("CartController", "OtherController");
    check(
        &[
            ("web/cart.ts", CLIENT),
            ("service/CartController.java", SERVER),
            ("service/OtherController.java", &duplicate),
        ],
        false,
    );
}

#[test]
fn angular_spring_contract_declines_non_framework_and_non_literal_spelling() {
    let custom_client = CLIENT.replace("@angular/common/http", "./local-client");
    let dynamic_url = CLIENT.replace("'/api/cart'", "cartUrl");
    let async_route = SERVER.replace("GetMapping", "PostMapping");
    for (client, server) in [
        (&*custom_client, SERVER),
        (&*dynamic_url, SERVER),
        (CLIENT, &*async_route),
    ] {
        check(
            &[
                ("web/cart.ts", client),
                ("service/CartController.java", server),
            ],
            false,
        );
    }
}

#[test]
fn angular_spring_contract_retracts_a_changed_route_after_warm_refresh() {
    let temp = tempfile::tempdir().expect("create fixture").keep_managed();
    let source = temp.join("source");
    fs::create_dir_all(source.join("web")).expect("web directory");
    fs::create_dir_all(source.join("service")).expect("service directory");
    fs::write(source.join("web/cart.ts"), CLIENT).expect("write Angular");
    let server = source.join("service/CartController.java");
    fs::write(&server, SERVER).expect("write Spring");
    let graph = temp.join("graph");
    use indexer::{coverage, manifest, IndexOptions};

    let options = IndexOptions::default();
    let index = indexer::index_codebase_with_language(&source, &graph, &options).expect("index");
    coverage::save(&coverage::coverage_path(&temp), &index.coverage).expect("save coverage");
    let manifest_path = manifest::manifest_path(&temp);
    indexer::write_full_manifest(&source, &manifest_path, &options).expect("save manifest");
    let observe = || {
        let store = GraphStore::open_or_create(&graph).expect("open graph");
        store
            .execute_query(&correlate())
            .expect("query contract")
            .rows
    };
    assert_eq!(observe().len(), 1);
    let moved = SERVER.replace("/cart", "/basket");
    for (spelling, count) in [(moved.as_str(), 0), (SERVER, 1)] {
        fs::write(&server, spelling).expect("change only backend");
        let prior = manifest::load(&manifest_path).expect("load manifest");
        let change = indexer::index_incremental(&source, &graph, &manifest_path, &options, &prior)
            .expect("refresh");
        assert_eq!(change.files_reparsed, 1, "do not reparse Angular");
        let rows = observe();
        assert_eq!(rows.len(), count, "{rows:?}");
    }
}

#[test]
fn angular_spring_contract_leaves_dynamic_qualified_and_type_only_calls_unproved() {
    let type_only = CLIENT.replace("import {", "import type {");
    let external = CLIENT.replace("/api/cart", "https://example.test/api/cart");
    let optional = CLIENT.replace(".http.get", ".http?.get");
    let fake_annotation = SERVER.replace(
        "org.springframework.web.bind.annotation.GetMapping",
        "example.annotations.GetMapping",
    );
    for (client, server) in [
        (type_only.as_str(), SERVER),
        (external.as_str(), SERVER),
        (optional.as_str(), SERVER),
        (CLIENT, fake_annotation.as_str()),
    ] {
        check(
            &[
                ("web/cart.ts", client),
                ("service/CartController.java", server),
            ],
            false,
        );
    }
}

#[test]
fn angular_inject_and_spring_literal_http_methods_match_without_cross_verb_edges() {
    let injection = CLIENT
        .replace(
            "import { HttpClient }",
            "import { inject } from '@angular/core'; import { HttpClient }",
        )
        .replace(
            "constructor(private readonly http: HttpClient) {}",
            "private readonly http = inject(HttpClient);",
        );
    for (client_verb, spring_verb, call_args) in [
        ("get", "GetMapping", "'/api/cart'"),
        ("delete", "DeleteMapping", "'/api/cart'"),
        ("post", "PostMapping", "'/api/cart', { id: 1 }"),
        ("put", "PutMapping", "'/api/cart', { id: 1 }"),
        ("patch", "PatchMapping", "'/api/cart', { id: 1 }"),
    ] {
        let client = injection.replace("get('/api/cart')", &format!("{client_verb}({call_args})"));
        let server = SERVER.replace("GetMapping", spring_verb);
        check(
            &[
                ("web/cart.ts", &client),
                ("service/CartController.java", &server),
            ],
            true,
        );
        let wrong_server = if spring_verb == "GetMapping" {
            "PostMapping"
        } else {
            "GetMapping"
        };
        let wrong = SERVER.replace("GetMapping", wrong_server);
        check(
            &[
                ("web/cart.ts", &client),
                ("service/CartController.java", &wrong),
            ],
            false,
        );
    }
}

#[test]
fn angular_contract_refuses_unproven_inject_origin_or_qualified_calls() {
    let injection = CLIENT
        .replace(
            "import { HttpClient }",
            "import { inject } from '@angular/core'; import { HttpClient }",
        )
        .replace(
            "constructor(private readonly http: HttpClient) {}",
            "private readonly http = inject(HttpClient);",
        );
    let wrong_module = injection.replace("@angular/core", "./local-core");
    let nested = injection.replace("export class", "namespace Nested { export class") + "}";

    let mutable = injection.replace("readonly http", "http");
    let injected_with_options = injection.replace(
        "inject(HttpClient)",
        "inject(HttpClient, { optional: true })",
    );
    let request_with_options =
        injection.replace("get('/api/cart')", "get('/api/cart', { ...settings })");
    let another_method_mapping =
        SERVER.replace("@GetMapping", "@RequestMapping(\"/other\") @GetMapping");
    for (client, server) in [
        (wrong_module.as_str(), SERVER),
        (nested.as_str(), SERVER),
        (mutable.as_str(), SERVER),
        (injected_with_options.as_str(), SERVER),
        (request_with_options.as_str(), SERVER),
        (injection.as_str(), another_method_mapping.as_str()),
    ] {
        check(
            &[
                ("web/cart.ts", client),
                ("service/CartController.java", server),
            ],
            false,
        );
    }
}

#[test]
fn angular_constructor_decorator_must_name_the_http_client_token() {
    let source = CLIENT
        .replace(
            "import { HttpClient }",
            "import { Inject } from '@angular/core'; import { HttpClient }",
        )
        .replace(
            "constructor(private",
            "constructor(@Inject(HttpClient) private",
        );
    for (client, accepted) in [
        (source.clone(), true),
        (
            source.replace("@Inject(HttpClient)", "@Inject(CART_TOKEN)"),
            false,
        ),
        (source.replace("@angular/core", "./local-core"), false),
    ] {
        check(
            &[
                ("web/cart.ts", &client),
                ("service/CartController.java", SERVER),
            ],
            accepted,
        );
    }
}
