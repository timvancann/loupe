//! A data test's SQL: where dbt wrote its compiled file, and a query for the rows it flags.

use std::path::{Path, PathBuf};

/// What the manifest says about a data test, kept for finding and querying it.
#[derive(Debug, Clone, Default)]
pub struct TestSource {
    /// Manifest `path`: the test's file name ("not_null_orders_order_id.sql").
    pub file: Option<String>,
    /// original_file_path: the YAML that declares a generic test, or a singular test's own file.
    pub original: Option<String>,
    /// Manifest `compiled_path`, relative to the project folder; only after a compile.
    pub compiled_path: Option<String>,
    /// test_metadata.kwargs.
    pub kwargs: Option<serde_json::Value>,
}

/// Where the compiled SQL may be, most reliable first:
/// 1. the manifest's `compiled_path`;
/// 2. dbt v2's layout for generic tests, `compiled/<pkg>/<target name>/generic_tests/<file>`;
/// 3. dbt 1.x's, `compiled/<pkg>/<yml path>/<file>`, or a singular test at its own path.
pub fn compiled_candidates(
    t: &TestSource,
    package: &str,
    project_dir: &Path,
    target_dir: &Path,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = &t.compiled_path {
        out.push(project_dir.join(p));
    }
    let compiled = target_dir.join("compiled").join(package);
    let yml = t
        .original
        .as_deref()
        .is_some_and(|o| o.ends_with(".yml") || o.ends_with(".yaml"));
    match (&t.file, &t.original) {
        (Some(file), Some(original)) if yml => {
            if let Some(name) = target_dir.file_name() {
                out.push(compiled.join(name).join("generic_tests").join(file));
            }
            out.push(compiled.join(original).join(file));
        }
        (_, Some(original)) => out.push(compiled.join(original)),
        _ => {}
    }
    out
}

/// A query for the rows a generic test flags, for the common built-in tests: the rows
/// themselves rather than the test's own aggregate. `relation` is the tested model's relation;
/// `resolve` turns a `ref('x')` or `source('a', 'b')` string (relationships' `to`) into one. None
/// for other tests, or when something it needs is missing.
pub fn failing_rows_sql(
    test_name: &str,
    column: Option<&str>,
    kwargs: Option<&serde_json::Value>,
    relation: Option<&str>,
    resolve: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let rel = relation?;
    let col = column
        .or_else(|| kwargs?.get("column_name")?.as_str())
        .filter(|c| !c.trim().is_empty())?;
    match test_name {
        "not_null" => Some(format!("select *\nfrom {rel}\nwhere {col} is null")),
        "unique" => Some(format!(
            "select *\nfrom {rel}\nwhere {col} in (\n    select {col}\n    from {rel}\n    where {col} is not null\n    group by {col}\n    having count(*) > 1\n)\norder by {col}"
        )),
        "accepted_values" => {
            let kw = kwargs?;
            let quote = kw.get("quote").and_then(|q| q.as_bool()).unwrap_or(true);
            let values: Vec<String> = kw
                .get("values")?
                .as_array()?
                .iter()
                .map(|v| match v {
                    serde_json::Value::String(s) if quote => format!("'{}'", s.replace('\'', "''")),
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect();
            if values.is_empty() {
                return None;
            }
            Some(format!(
                "select *\nfrom {rel}\nwhere {col} not in ({})",
                values.join(", ")
            ))
        }
        "relationships" => {
            let kw = kwargs?;
            let to = resolve(kw.get("to")?.as_str()?)?;
            let field = kw.get("field")?.as_str()?;
            Some(format!(
                "select *\nfrom {rel}\nwhere {col} is not null\n  and {col} not in (\n    select {field}\n    from {to}\n    where {field} is not null\n)"
            ))
        }
        _ => None,
    }
}

/// `ref('x')`, `ref("pkg", "x")` or `source('a', 'b')`: the kind and its quoted arguments.
pub fn parse_ref(s: &str) -> Option<(&str, Vec<String>)> {
    let s = s
        .trim()
        .trim_start_matches("{{")
        .trim_end_matches("}}")
        .trim();
    let (kind, rest) = s.split_once('(')?;
    let args = rest.trim_end().strip_suffix(')')?;
    let parts: Vec<String> = args
        .split(',')
        .map(|a| a.trim().trim_matches(['\'', '"']).to_string())
        .filter(|a| !a.is_empty() && !a.contains('='))
        .collect();
    let kind = kind.trim();
    (matches!(kind, "ref" | "source") && !parts.is_empty()).then_some((kind, parts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FIXTURE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/compiled_fixture"
    );

    #[test]
    fn real_dbt_v2_layout_is_found_with_and_without_compiled_path() {
        // tests/fixtures/compiled_fixture holds what `dbt compile` (dbt v2) wrote for
        // tests/fixture_project; the manifest fixture is the same project's.
        let project = Path::new(FIXTURE);
        let target = project.join("target");
        let ix = crate::index::testutil::fixture_index();
        let tests: Vec<_> = ix
            .nodes
            .iter()
            .filter(|n| n.resource_type == "test")
            .collect();
        assert_eq!(tests.len(), 5);
        for n in tests {
            let src = n.test_source.clone().unwrap();
            assert!(src.compiled_path.is_some(), "{}", n.unique_id);
            let found = compiled_candidates(&src, &n.package_name, project, &target)
                .into_iter()
                .find(|p| p.is_file());
            assert!(found.is_some(), "{} via compiled_path", n.unique_id);
            let without = TestSource {
                compiled_path: None,
                ..src
            };
            let found2 = compiled_candidates(&without, &n.package_name, project, &target)
                .into_iter()
                .find(|p| p.is_file());
            assert_eq!(found, found2, "{} via the layout", n.unique_id);
        }
    }

    #[test]
    fn dbt_1_layouts() {
        let t = TestSource {
            file: Some("not_null_x_id.sql".into()),
            original: Some("models/schema.yml".into()),
            compiled_path: None,
            kwargs: None,
        };
        let c = compiled_candidates(&t, "p", Path::new("/proj"), Path::new("/proj/target"));
        assert!(c.contains(&PathBuf::from(
            "/proj/target/compiled/p/models/schema.yml/not_null_x_id.sql"
        )));
        let singular = TestSource {
            file: Some("no_refunds.sql".into()),
            original: Some("tests/no_refunds.sql".into()),
            ..Default::default()
        };
        assert_eq!(
            compiled_candidates(
                &singular,
                "p",
                Path::new("/proj"),
                Path::new("/proj/target")
            ),
            vec![PathBuf::from(
                "/proj/target/compiled/p/tests/no_refunds.sql"
            )]
        );
    }

    #[test]
    fn failing_rows_for_the_built_in_tests() {
        let none = |_: &str| None;
        assert_eq!(
            failing_rows_sql("not_null", Some("id"), None, Some("db.s.t"), none).unwrap(),
            "select *\nfrom db.s.t\nwhere id is null"
        );
        let u = failing_rows_sql("unique", Some("id"), None, Some("db.s.t"), none).unwrap();
        assert!(u.contains("where id in (") && u.contains("having count(*) > 1"));
        let kw = json!({"column_name": "status", "values": ["placed", "it's"]});
        assert_eq!(
            failing_rows_sql("accepted_values", None, Some(&kw), Some("t"), none).unwrap(),
            "select *\nfrom t\nwhere status not in ('placed', 'it''s')"
        );
        let kw = json!({"values": [1, 2], "quote": false});
        assert!(
            failing_rows_sql("accepted_values", Some("n"), Some(&kw), Some("t"), none)
                .unwrap()
                .ends_with("not in (1, 2)")
        );
        let kw = json!({"column_name": "customer_id", "to": "ref('customers')", "field": "id"});
        let resolve = |s: &str| match parse_ref(s) {
            Some(("ref", a)) if a == ["customers"] => Some("db.s.customers".to_string()),
            _ => None,
        };
        let r = failing_rows_sql(
            "relationships",
            None,
            Some(&kw),
            Some("db.s.orders"),
            resolve,
        )
        .unwrap();
        assert!(r.contains("customer_id not in (\n    select id\n    from db.s.customers"));
        // unknown test, no relation, unresolvable target: fall back to the compiled SQL
        assert_eq!(
            failing_rows_sql("expression_is_true", Some("x"), None, Some("t"), none),
            None
        );
        assert_eq!(
            failing_rows_sql("not_null", Some("x"), None, None, none),
            None
        );
        assert_eq!(
            failing_rows_sql("relationships", None, Some(&kw), Some("t"), none),
            None
        );
    }

    #[test]
    fn parses_refs_and_sources() {
        assert_eq!(parse_ref("ref('a')"), Some(("ref", vec!["a".to_string()])));
        assert_eq!(
            parse_ref("{{ ref(\"pkg\", \"a\") }}"),
            Some(("ref", vec!["pkg".to_string(), "a".to_string()]))
        );
        assert_eq!(
            parse_ref("source('raw', 'orders')"),
            Some(("source", vec!["raw".to_string(), "orders".to_string()]))
        );
        assert_eq!(
            parse_ref("ref('a', v=2)"),
            Some(("ref", vec!["a".to_string()]))
        );
        assert_eq!(parse_ref("orders"), None);
    }
}
