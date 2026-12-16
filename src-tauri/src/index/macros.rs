//! Macros for the sidebar and the macro page: the project's own, installed packages', and dbt's
//! built-in ones (the `dbt` package and the adapter's `dbt_<adapter>`).

use crate::artifacts::manifest;
use crate::types::MacroOrigin;
use std::collections::HashMap;

#[derive(Debug)]
pub struct MacroInfo {
    pub unique_id: String,
    pub name: String,
    pub package_name: String,
    pub origin: MacroOrigin,
    /// original_file_path, relative to its package.
    pub path: Option<String>,
    /// The sidebar folder: `Project/...`, `Packages/<package>/...` or `dbt/<package>/...`.
    pub folder: String,
    pub description: String,
    pub arguments: Vec<manifest::MacroArgument>,
    pub sql: String,
    /// Macros it calls (depends_on.macros).
    pub calls: Vec<String>,
}

/// Top sidebar folders under Macros, in display order.
pub const ROOTS: [&str; 3] = ["Project", "Packages", "dbt"];

/// dbt's own package and the adapter's are built in; everything else that isn't the project's is
/// an installed package.
pub fn origin_of(package: &str, project: &str, adapter: Option<&str>) -> MacroOrigin {
    if package == project {
        MacroOrigin::Project
    } else if package == "dbt" || adapter.is_some_and(|a| package == format!("dbt_{a}")) {
        MacroOrigin::Dbt
    } else {
        MacroOrigin::Package
    }
}

/// The folder of a macro's file below its `macros/` folder.
fn file_folder(path: Option<&str>) -> &str {
    let Some(p) = path else { return "" };
    let p = p.strip_prefix("macros/").unwrap_or(p);
    p.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

pub fn folder_of(origin: MacroOrigin, package: &str, path: Option<&str>) -> String {
    let inner = file_folder(path);
    let base = match origin {
        MacroOrigin::Project => ROOTS[0].to_string(),
        MacroOrigin::Package => format!("{}/{package}", ROOTS[1]),
        MacroOrigin::Dbt => format!("{}/{package}", ROOTS[2]),
    };
    if inner.is_empty() {
        base
    } else {
        format!("{base}/{inner}")
    }
}

/// Every macro, sorted by unique id, with its position by id.
pub fn build(
    macros: HashMap<String, manifest::Macro>,
    project: &str,
    adapter: Option<&str>,
) -> (Vec<MacroInfo>, HashMap<String, usize>) {
    let mut out: Vec<MacroInfo> = macros
        .into_iter()
        .filter(|(k, m)| !k.is_empty() && !m.package_name.is_empty())
        .map(|(k, m)| {
            let origin = origin_of(&m.package_name, project, adapter);
            let folder = folder_of(origin, &m.package_name, m.original_file_path.as_deref());
            let name = if m.name.is_empty() {
                k.rsplit('.').next().unwrap_or(&k).to_string()
            } else {
                m.name
            };
            MacroInfo {
                unique_id: if m.unique_id.is_empty() {
                    k
                } else {
                    m.unique_id
                },
                name,
                package_name: m.package_name,
                origin,
                path: m.original_file_path,
                folder,
                description: m.description,
                arguments: m.arguments,
                sql: m.macro_sql,
                calls: m.depends_on.map(|d| d.macros).unwrap_or_default(),
            }
        })
        .collect();
    out.sort_by(|a, b| a.unique_id.cmp(&b.unique_id));
    let by_id = out
        .iter()
        .enumerate()
        .map(|(i, m)| (m.unique_id.clone(), i))
        .collect();
    (out, by_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_and_folders() {
        let a = Some("snowflake");
        assert_eq!(origin_of("shop", "shop", a), MacroOrigin::Project);
        assert_eq!(origin_of("dbt", "shop", a), MacroOrigin::Dbt);
        assert_eq!(origin_of("dbt_snowflake", "shop", a), MacroOrigin::Dbt);
        assert_eq!(origin_of("dbt_utils", "shop", a), MacroOrigin::Package);
        assert_eq!(origin_of("dbt_postgres", "shop", a), MacroOrigin::Package);
        assert_eq!(
            folder_of(MacroOrigin::Project, "shop", Some("macros/utils/keys.sql")),
            "Project/utils"
        );
        assert_eq!(
            folder_of(MacroOrigin::Project, "shop", Some("macros/keys.sql")),
            "Project"
        );
        assert_eq!(
            folder_of(
                MacroOrigin::Package,
                "dbt_utils",
                Some("macros/sql/star.sql")
            ),
            "Packages/dbt_utils/sql"
        );
        assert_eq!(
            folder_of(
                MacroOrigin::Dbt,
                "dbt",
                Some("macros/materializations/models/table.sql")
            ),
            "dbt/dbt/materializations/models"
        );
        assert_eq!(folder_of(MacroOrigin::Dbt, "dbt", None), "dbt/dbt");
    }

    /// Reads a real manifest.json: `LOUPE_TEST_MANIFEST=<path> cargo test -- --ignored macros`.
    #[test]
    #[ignore]
    fn real_manifest_macros() {
        let path = std::env::var("LOUPE_TEST_MANIFEST").expect("set LOUPE_TEST_MANIFEST");
        let m = manifest::Manifest::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let project = m.metadata.project_name.clone().unwrap_or_default();
        let adapter = m.metadata.adapter_type.clone();
        let (v, _) = build(m.macros, &project, adapter.as_deref());
        let count = |o| v.iter().filter(|x| x.origin == o).count();
        eprintln!(
            "project {} packages {} dbt {}",
            count(MacroOrigin::Project),
            count(MacroOrigin::Package),
            count(MacroOrigin::Dbt)
        );
        assert!(count(MacroOrigin::Project) > 0 && count(MacroOrigin::Dbt) > 0);
        assert!(v.iter().all(|x| !x.name.is_empty()));
    }

    #[test]
    fn builds_sorted_with_calls() {
        let m: HashMap<String, manifest::Macro> = serde_json::from_value(serde_json::json!({
            "macro.shop.b": {"unique_id": "macro.shop.b", "name": "b", "package_name": "shop",
                "original_file_path": "macros/b.sql", "macro_sql": "{% macro b() %}{% endmacro %}",
                "depends_on": {"macros": ["macro.dbt_utils.star"]}, "arguments": null, "description": null},
            "macro.dbt_utils.star": {"unique_id": "macro.dbt_utils.star", "name": "star",
                "package_name": "dbt_utils", "original_file_path": "macros/sql/star.sql",
                "macro_sql": "", "depends_on": null,
                "arguments": [{"name": "from", "type": "relation", "description": "the relation"}]}
        }))
        .unwrap();
        let (v, by_id) = build(m, "shop", Some("snowflake"));
        assert_eq!(v[0].unique_id, "macro.dbt_utils.star");
        assert_eq!(v[0].arguments[0].data_type.as_deref(), Some("relation"));
        assert_eq!(v[by_id["macro.shop.b"]].calls, vec!["macro.dbt_utils.star"]);
        assert_eq!(v[1].origin, MacroOrigin::Project);
    }
}
