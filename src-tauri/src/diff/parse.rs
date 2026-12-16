//! `dbt show --output json` rows into a compare's parts: both sides' schemas and the schema diff
//! (D6), then the counts of the keyed, keyless or dev-only query.
//!
//! Column names in the output are matched case-insensitively, and counts are read whether the
//! adapter wrote them as JSON numbers or as strings.

use super::sql::{Col, Dialect};
use crate::dbt::show::ShowRows;
use crate::types::{DiffColumn, DiffColumnType, DiffRetyped};
use serde_json::Value;

/// Both sides' columns in position order, and the prod row count from metadata (None for a view
/// or when the warehouse does not say).
#[derive(Debug, Default, PartialEq)]
pub struct Schema {
    pub dev: Vec<DiffColumnType>,
    pub prod: Vec<DiffColumnType>,
    pub prod_rows: Option<u64>,
}

fn find(rows: &ShowRows, name: &str) -> Option<usize> {
    rows.columns.iter().position(|c| c.eq_ignore_ascii_case(name))
}

fn number(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64)),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|f| *f >= 0.0).map(|f| f as u64),
        _ => None,
    }
}

fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Null => None,
        other => Some(other.to_string()),
    }
}

pub fn schema(rows: &ShowRows) -> Result<Schema, String> {
    let col = |n: &str| find(rows, n).ok_or_else(|| format!("The schema query returned no {n} column."));
    let (side, name, ty, pos) = (col("side")?, col("name")?, col("type")?, col("pos")?);
    let (prec, scale, count) = (find(rows, "precision"), find(rows, "scale"), find(rows, "rows"));
    let mut s = Schema::default();
    let mut dev = Vec::new();
    let mut prod = Vec::new();
    for r in &rows.rows {
        let get = |i: Option<usize>| i.and_then(|i| r.get(i)).unwrap_or(&Value::Null);
        let which = text(get(Some(side))).unwrap_or_default();
        if which == "prod_rows" {
            s.prod_rows = number(get(count));
            continue;
        }
        let Some(n) = text(get(Some(name))) else {
            continue;
        };
        let mut t = text(get(Some(ty))).unwrap_or_default();
        // Snowflake reports NUMBER and its precision apart: NUMBER(38,2)
        if let (Some(p), Some(sc)) = (number(get(prec)), number(get(scale))) {
            if !t.contains('(') {
                t = format!("{t}({p},{sc})");
            }
        }
        let at = number(get(Some(pos))).unwrap_or(u64::MAX);
        let c = (at, DiffColumnType { name: n, data_type: t });
        match which.as_str() {
            "dev" => dev.push(c),
            "prod" => prod.push(c),
            _ => {}
        }
    }
    dev.sort_by_key(|c| c.0);
    prod.sort_by_key(|c| c.0);
    s.dev = dev.into_iter().map(|c| c.1).collect();
    s.prod = prod.into_iter().map(|c| c.1).collect();
    Ok(s)
}

/// Columns on both sides (in dev order), and what was added, removed or retyped.
#[derive(Debug, Default, PartialEq)]
pub struct SchemaDiff {
    pub shared: Vec<Col>,
    /// Aligned with `shared`: the normalised types are equal.
    pub same_type: Vec<bool>,
    pub added: Vec<DiffColumnType>,
    pub removed: Vec<DiffColumnType>,
    pub retyped: Vec<DiffRetyped>,
}

/// Pairs dev and prod columns: exact names first, then names equal up to case where that is
/// unambiguous (one unpaired candidate on each side). Snowflake's quoted identifiers are
/// case-sensitive, so `"Amount"` and `AMOUNT` can both exist; no prod column is used twice.
/// Returns, per dev column, the index of its prod column.
fn pair(dev: &[&str], prod: &[&str]) -> Vec<Option<usize>> {
    let mut out: Vec<Option<usize>> = dev
        .iter()
        .map(|c| prod.iter().position(|p| p == c))
        .collect();
    let taken = |out: &[Option<usize>], j: usize| out.contains(&Some(j));
    for i in 0..dev.len() {
        if out[i].is_some() {
            continue;
        }
        let unpaired_dev = |name: &str, out: &[Option<usize>]| {
            (0..dev.len())
                .filter(|&k| out[k].is_none() && dev[k].eq_ignore_ascii_case(name))
                .count()
        };
        let cands: Vec<usize> = (0..prod.len())
            .filter(|&j| !taken(&out, j) && prod[j].eq_ignore_ascii_case(dev[i]))
            .collect();
        if cands.len() == 1 && unpaired_dev(dev[i], &out) == 1 {
            out[i] = Some(cands[0]);
        }
    }
    out
}

pub fn schema_diff(d: &dyn Dialect, s: &Schema) -> SchemaDiff {
    let mut out = SchemaDiff::default();
    let dev_names: Vec<&str> = s.dev.iter().map(|c| c.name.as_str()).collect();
    let prod_names: Vec<&str> = s.prod.iter().map(|c| c.name.as_str()).collect();
    let pairs = pair(&dev_names, &prod_names);
    for (c, j) in s.dev.iter().zip(&pairs) {
        match j.map(|j| &s.prod[j]) {
            None => out.added.push(c.clone()),
            Some(p) => {
                let same = d.normalise_type(&c.data_type) == d.normalise_type(&p.data_type);
                if !same {
                    out.retyped.push(DiffRetyped {
                        name: c.name.clone(),
                        dev_type: c.data_type.clone(),
                        prod_type: p.data_type.clone(),
                    });
                }
                out.shared.push(Col {
                    dev: c.name.clone(),
                    prod: p.name.clone(),
                });
                out.same_type.push(same);
            }
        }
    }
    for (j, p) in s.prod.iter().enumerate() {
        if !pairs.contains(&Some(j)) {
            out.removed.push(p.clone());
        }
    }
    out
}

/// A name from the manifest among warehouse columns: the exact name, else the one column equal
/// up to case. None when missing or ambiguous.
fn lookup<'a, T>(items: &'a [T], name: &str, of: impl Fn(&T) -> &str) -> Option<&'a T> {
    if let Some(x) = items.iter().find(|x| of(x) == name) {
        return Some(x);
    }
    let mut ci = items.iter().filter(|x| of(x).eq_ignore_ascii_case(name));
    match (ci.next(), ci.next()) {
        (Some(x), None) => Some(x),
        _ => None,
    }
}

/// Ignored columns (by the user's names) as dev column names.
pub fn ignored_dev_names(ignored: &[String], s: &SchemaDiff) -> Vec<String> {
    ignored
        .iter()
        .filter_map(|n| lookup(&s.shared, n, |c| &c.dev).map(|c| c.dev.clone()))
        .collect()
}

/// The key's columns as both sides name them; Err with a note when one side lacks a key column.
pub fn resolve_key(key: &[String], s: &SchemaDiff, schema: &Schema) -> Result<Vec<Col>, String> {
    key.iter()
        .map(|k| {
            if let Some(c) = lookup(&s.shared, k, |c| &c.dev) {
                return Ok(c.clone());
            }
            let in_dev = schema.dev.iter().any(|c| c.name.eq_ignore_ascii_case(k));
            Err(format!(
                "The key column {k} is not in {}, so rows were not matched.",
                if in_dev { "prod" } else { "dev" }
            ))
        })
        .collect()
}

fn first_row(rows: &ShowRows) -> Result<&Vec<Value>, String> {
    rows.rows
        .first()
        .ok_or_else(|| "The compare query returned no rows.".to_string())
}

fn count(rows: &ShowRows, row: &[Value], name: &str) -> Result<u64, String> {
    find(rows, name)
        .and_then(|i| row.get(i))
        .and_then(number)
        .ok_or_else(|| format!("The compare query returned no count for {name}."))
}

/// What the keyed query returned.
#[derive(Debug, PartialEq)]
pub struct KeyedCounts {
    pub dev_rows: u64,
    pub prod_rows: u64,
    /// Rows with a NULL in a key column, left out of the join.
    pub dev_null_keys: u64,
    pub prod_null_keys: u64,
    /// Keys that occur more than once (in the sample, when sampled).
    pub dev_duplicate_keys: u64,
    pub prod_duplicate_keys: u64,
    pub added: u64,
    pub removed: u64,
    pub matched: u64,
    pub changed: u64,
    /// Mismatches per compared column, aligned with `compare`.
    pub mismatches: Vec<u64>,
}

pub fn keyed(rows: &ShowRows, compare: &[Col]) -> Result<KeyedCounts, String> {
    let r = first_row(rows)?;
    let c = |n: &str| count(rows, r, n);
    Ok(KeyedCounts {
        dev_rows: c("dev_rows")?,
        prod_rows: c("prod_rows")?,
        dev_null_keys: c("dev_null_keys")?,
        prod_null_keys: c("prod_null_keys")?,
        dev_duplicate_keys: c("dev_duplicate_keys")?,
        prod_duplicate_keys: c("prod_duplicate_keys")?,
        added: c("added")?,
        removed: c("removed")?,
        matched: c("matched")?,
        changed: c("changed")?,
        mismatches: (0..compare.len())
            .map(|i| c(&format!("m{i}")))
            .collect::<Result<_, _>>()?,
    })
}

/// What the keyless query returned: row counts and per column nulls and distinct values.
pub fn profile(rows: &ShowRows, cols: &[Col]) -> Result<(u64, u64, Vec<DiffColumn>), String> {
    let r = first_row(rows)?;
    let c = |n: &str| count(rows, r, n);
    let columns = cols
        .iter()
        .enumerate()
        .map(|(i, col)| {
            Ok(DiffColumn {
                name: col.dev.clone(),
                prod_name: col.prod.clone(),
                mismatches: None,
                dev_nulls: Some(c(&format!("dev_nulls_{i}"))?),
                prod_nulls: Some(c(&format!("prod_nulls_{i}"))?),
                dev_distinct: Some(c(&format!("dev_distinct_{i}"))?),
                prod_distinct: Some(c(&format!("prod_distinct_{i}"))?),
            })
        })
        .collect::<Result<_, String>>()?;
    Ok((c("dev_rows")?, c("prod_rows")?, columns))
}

pub fn dev_count(rows: &ShowRows) -> Result<u64, String> {
    let r = first_row(rows)?;
    count(rows, r, "dev_rows")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::sql::{DuckDb, Snowflake};
    use serde_json::json;

    fn rows(columns: &[&str], rows: Vec<Vec<Value>>) -> ShowRows {
        ShowRows {
            columns: columns.iter().map(|c| c.to_string()).collect(),
            rows,
        }
    }

    fn schema_rows() -> ShowRows {
        let cols = ["side", "name", "type", "precision", "scale", "pos", "rows"];
        rows(
            &cols,
            vec![
                vec![json!("dev"), json!("ORDER_ID"), json!("NUMBER"), json!(38), json!(0), json!(1), Value::Null],
                vec![json!("dev"), json!("STATUS"), json!("TEXT"), Value::Null, Value::Null, json!(2), Value::Null],
                vec![json!("dev"), json!("EXTRA"), json!("NUMBER"), json!(38), json!(0), json!(4), Value::Null],
                vec![json!("dev"), json!("AMOUNT"), json!("NUMBER"), json!(38), json!(2), json!(3), Value::Null],
                vec![json!("prod"), json!("ORDER_ID"), json!("NUMBER"), json!(38), json!(0), json!(1), Value::Null],
                vec![json!("prod"), json!("STATUS"), json!("TEXT"), Value::Null, Value::Null, json!(2), Value::Null],
                vec![json!("prod"), json!("AMOUNT"), json!("NUMBER"), json!(38), json!(0), json!(3), Value::Null],
                vec![json!("prod"), json!("OLD"), json!("BOOLEAN"), Value::Null, Value::Null, json!(4), Value::Null],
                vec![json!("prod_rows"), Value::Null, Value::Null, Value::Null, Value::Null, Value::Null, json!("12000000")],
            ],
        )
    }

    #[test]
    fn schema_and_diff() {
        let s = schema(&schema_rows()).unwrap();
        let names: Vec<&str> = s.dev.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["ORDER_ID", "STATUS", "AMOUNT", "EXTRA"]);
        assert_eq!(s.dev[0].data_type, "NUMBER(38,0)");
        assert_eq!(s.dev[1].data_type, "TEXT");
        assert_eq!(s.prod_rows, Some(12_000_000));
        let d = schema_diff(&Snowflake, &s);
        assert_eq!(d.added.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["EXTRA"]);
        assert_eq!(d.removed.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["OLD"]);
        assert_eq!(
            d.retyped,
            vec![DiffRetyped {
                name: "AMOUNT".into(),
                dev_type: "NUMBER(38,2)".into(),
                prod_type: "NUMBER(38,0)".into()
            }]
        );
        assert_eq!(d.shared.len(), 3);
        assert_eq!(d.same_type, [true, true, false]);

        let key = resolve_key(&["order_id".into()], &d, &s).unwrap();
        assert_eq!(key, vec![Col::same("ORDER_ID")]);
        let e = resolve_key(&["extra".into()], &d, &s).unwrap_err();
        assert_eq!(e, "The key column extra is not in prod, so rows were not matched.");
        let e = resolve_key(&["old".into()], &d, &s).unwrap_err();
        assert!(e.contains("not in dev"), "{e}");
    }

    #[test]
    fn columns_pair_exactly_then_unambiguously_by_case() {
        let c = |n: &str| DiffColumnType { name: n.into(), data_type: "TEXT".into() };
        // Snowflake: "Amount" (quoted) and AMOUNT are two columns; each pairs with its own
        let s = Schema {
            dev: vec![c("ID"), c("Amount"), c("AMOUNT"), c("note")],
            prod: vec![c("ID"), c("AMOUNT"), c("Amount"), c("NOTE")],
            prod_rows: None,
        };
        let d = schema_diff(&Snowflake, &s);
        let pairs: Vec<(&str, &str)> = d.shared.iter().map(|c| (c.dev.as_str(), c.prod.as_str())).collect();
        assert_eq!(pairs, [("ID", "ID"), ("Amount", "Amount"), ("AMOUNT", "AMOUNT"), ("note", "NOTE")]);
        assert!(d.added.is_empty() && d.removed.is_empty());
        // ambiguous by case: never two dev columns on one prod column
        let s = Schema {
            dev: vec![c("Amount"), c("amount")],
            prod: vec![c("AMOUNT")],
            prod_rows: None,
        };
        let d = schema_diff(&Snowflake, &s);
        assert!(d.shared.is_empty());
        assert_eq!(d.added.len(), 2);
        assert_eq!(d.removed.len(), 1);
        // the key and ignored columns resolve the same way
        let s = Schema { dev: vec![c("ID"), c("Id"), c("X")], prod: vec![c("ID"), c("Id"), c("X")], prod_rows: None };
        let d = schema_diff(&Snowflake, &s);
        assert_eq!(resolve_key(&["Id".into()], &d, &s).unwrap(), vec![Col::same("Id")]);
        assert!(resolve_key(&["id".into()], &d, &s).is_err());
        assert_eq!(ignored_dev_names(&["x".into(), "nope".into()], &d), ["X"]);
    }

    #[test]
    fn missing_prod_side() {
        let r = rows(
            &["side", "name", "type", "precision", "scale", "pos", "rows"],
            vec![vec![json!("dev"), json!("id"), json!("INTEGER"), Value::Null, Value::Null, json!(1), Value::Null]],
        );
        let s = schema(&r).unwrap();
        assert!(s.prod.is_empty());
        assert_eq!(s.prod_rows, None);
        let d = schema_diff(&DuckDb, &s);
        assert_eq!(d.added.len(), 1);
    }

    #[test]
    fn keyed_counts_case_insensitive() {
        let r = rows(
            &["DEV_ROWS", "prod_rows", "dev_null_keys", "prod_null_keys", "dev_duplicate_keys", "prod_duplicate_keys", "added", "removed", "matched", "changed", "m0", "m1"],
            vec![vec![json!(4), json!(3), json!(1), json!(0), json!(0), json!(2), json!(1), json!(0), json!("3"), json!(1), json!(0), json!(1)]],
        );
        let k = keyed(&r, &[Col::same("a"), Col::same("b")]).unwrap();
        assert_eq!(
            k,
            KeyedCounts {
                dev_rows: 4,
                prod_rows: 3,
                dev_null_keys: 1,
                prod_null_keys: 0,
                dev_duplicate_keys: 0,
                prod_duplicate_keys: 2,
                added: 1,
                removed: 0,
                matched: 3,
                changed: 1,
                mismatches: vec![0, 1]
            }
        );
        let e = keyed(&r, &[Col::same("a"), Col::same("b"), Col::same("c")]).unwrap_err();
        assert!(e.contains("m2"), "{e}");
        assert!(keyed(&rows(&["dev_rows"], vec![]), &[]).is_err());
    }

    #[test]
    fn profile_and_count() {
        let r = rows(
            &["dev_rows", "prod_rows", "dev_nulls_0", "prod_nulls_0", "dev_distinct_0", "prod_distinct_0"],
            vec![vec![json!(10), json!(9), json!(1), json!(0), json!(8), json!(9)]],
        );
        let (d, p, cols) = profile(&r, &[Col::same("a")]).unwrap();
        assert_eq!((d, p), (10, 9));
        assert_eq!(cols[0].dev_nulls, Some(1));
        assert_eq!(cols[0].prod_distinct, Some(9));
        assert_eq!(cols[0].mismatches, None);
        assert_eq!(dev_count(&rows(&["dev_rows"], vec![vec![json!(7)]])).unwrap(), 7);
    }
}
