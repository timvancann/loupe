//! `dbt show` output (spec §5.6, ruling 3).

use super::log::{parse_line, Event};
use crate::util::clean_dbt_msg;
use serde_json::{Map, Value};

#[derive(Debug)]
pub struct ShowRows {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

/// Rows from a `dbt show --output json --log-format json` run. The `ShowNode` event is the source;
/// a bare JSON array line, or an array inside a log message, is the fallback. Errors come from
/// error-level events.
pub fn parse_output(lines: &[String], stderr: &[String]) -> Result<ShowRows, String> {
    let mut errors: Vec<String> = Vec::new();
    let mut fallback: Option<Vec<Map<String, Value>>> = None;
    for raw in lines {
        let t = raw.trim();
        if t.starts_with('[') {
            if let Ok(rows) = serde_json::from_str::<Vec<Map<String, Value>>>(t) {
                fallback.get_or_insert(rows);
            }
            continue;
        }
        let line = parse_line(t);
        match line.event {
            Event::ShowNode { columns, preview } => {
                let rows: Vec<Map<String, Value>> = serde_json::from_str(&preview)
                    .map_err(|e| format!("Could not read the rows dbt returned: {e}"))?;
                return Ok(build(columns, rows));
            }
            _ if line.level == "error" => errors.push(clean_dbt_msg(&line.msg)),
            _ if line.json && fallback.is_none() && line.msg.trim_start().starts_with('[') => {
                if let Ok(rows) = serde_json::from_str::<Vec<Map<String, Value>>>(line.msg.trim()) {
                    fallback = Some(rows);
                }
            }
            _ => {}
        }
    }
    if let Some(rows) = fallback {
        let columns = rows
            .first()
            .map(|r| r.keys().cloned().collect())
            .unwrap_or_default();
        return Ok(build(columns, rows));
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    let tail: Vec<&str> = stderr
        .iter()
        .rev()
        .take(20)
        .rev()
        .map(String::as_str)
        .collect();
    if tail.is_empty() {
        Err("dbt show finished without returning any rows.".into())
    } else {
        Err(format!(
            "dbt show finished without returning any rows.\n{}",
            tail.join("\n")
        ))
    }
}

/// The SQL from a `dbt compile --inline --log-format json` run: the `CompiledNode` event's
/// `data.compiled`. Errors come from error-level events, else the stderr tail.
pub fn parse_compiled(lines: &[String], stderr: &[String]) -> Result<String, String> {
    let mut errors: Vec<String> = Vec::new();
    for raw in lines {
        let Ok(v) = serde_json::from_str::<Value>(raw.trim()) else {
            continue;
        };
        if v["info"]["name"] == "CompiledNode" {
            if let Some(sql) = v["data"]["compiled"].as_str() {
                return Ok(sql.to_string());
            }
        }
        if v["info"]["level"] == "error" {
            if let Some(msg) = v["info"]["msg"].as_str() {
                errors.push(clean_dbt_msg(msg));
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    let tail: Vec<&str> = stderr
        .iter()
        .rev()
        .take(20)
        .rev()
        .map(String::as_str)
        .collect();
    Err(format!(
        "dbt compile finished without returning the compiled SQL.\n{}",
        tail.join("\n")
    )
    .trim_end()
    .to_string())
}

fn build(columns: Vec<String>, rows: Vec<Map<String, Value>>) -> ShowRows {
    let rows = rows
        .into_iter()
        .map(|mut r| {
            columns
                .iter()
                .map(|c| r.remove(c).unwrap_or(Value::Null))
                .collect()
        })
        .collect();
    ShowRows { columns, rows }
}

/// dbt appends its own LIMIT, so a trailing `limit N` (and `;`) is removed and N returned.
pub fn strip_limit(sql: &str) -> (String, Option<u32>) {
    let s = sql.trim().trim_end_matches(';').trim_end();
    let parts = s.rsplit_once(char::is_whitespace).and_then(|(head, n)| {
        let (rest, kw) = head.trim_end().rsplit_once(char::is_whitespace)?;
        let n = n.parse::<u32>().ok()?;
        (kw.eq_ignore_ascii_case("limit") && !rest.trim().is_empty())
            .then(|| (rest.trim_end().to_string(), n))
    });
    match parts {
        Some((rest, n)) => (rest, Some(n)),
        None => (s.to_string(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(String::from).collect()
    }

    #[test]
    fn show_node_event() {
        let r = parse_output(
            &lines(include_str!("../../tests/fixtures/show_select.log")),
            &[],
        )
        .unwrap();
        assert_eq!(r.columns, vec!["id"]);
        assert_eq!(r.rows, vec![vec![Value::from(1)]]);
    }

    #[test]
    fn column_order_from_event() {
        let ev = r#"{"data":{"columns":["b","a"],"preview":"[{\"a\":1,\"b\":\"x\"}]"},"info":{"name":"ShowNode","level":"info","msg":"","ts":""}}"#;
        let r = parse_output(&[ev.to_string()], &[]).unwrap();
        assert_eq!(r.columns, vec!["b", "a"]);
        assert_eq!(r.rows[0], vec![Value::from("x"), Value::from(1)]);
    }

    #[test]
    fn bare_array_and_msg_array_and_empty() {
        let r = parse_output(&lines("some log\n[{\"id\":1},{\"id\":2}]"), &[]).unwrap();
        assert_eq!(r.rows.len(), 2);
        let msg =
            r#"{"data":{},"info":{"name":"Generic","level":"info","msg":"[{\"x\":3}]","ts":""}}"#;
        let r = parse_output(&[msg.to_string()], &[]).unwrap();
        assert_eq!(r.columns, vec!["x"]);
        let r = parse_output(&lines("[]"), &[]).unwrap();
        assert!(r.rows.is_empty());
    }

    #[test]
    fn dbt_error_message() {
        let e = parse_output(
            &lines(include_str!("../../tests/fixtures/show_error.log")),
            &[],
        )
        .unwrap_err();
        assert!(
            e.starts_with("Internal: Catalog Error: Table with name nowhere does not exist!"),
            "{e}"
        );
    }

    #[test]
    fn compiled_inline_sql_and_errors() {
        let sql = parse_compiled(
            &lines(include_str!("../../tests/fixtures/compile_inline.log")),
            &[],
        )
        .unwrap();
        assert_eq!(
            sql,
            r#"select * from "fixture"."main"."stg_orders" o where o.id > 1"#
        );
        let e = parse_compiled(
            &lines(include_str!(
                "../../tests/fixtures/compile_inline_error.log"
            )),
            &[],
        )
        .unwrap_err();
        assert!(e.starts_with("Ref 'nope' not found in project."), "{e}");
        let e = parse_compiled(&[], &["boom".into()]).unwrap_err();
        assert!(e.ends_with("boom"), "{e}");
    }

    #[test]
    fn limits() {
        assert_eq!(
            strip_limit("select 1 limit 10;"),
            ("select 1".into(), Some(10))
        );
        assert_eq!(
            strip_limit("select 1\nLIMIT   5"),
            ("select 1".into(), Some(5))
        );
        assert_eq!(strip_limit("select 1;"), ("select 1".into(), None));
        assert_eq!(
            strip_limit("select limit_x from t"),
            ("select limit_x from t".into(), None)
        );
        assert_eq!(strip_limit("limit 3"), ("limit 3".into(), None));
    }
}
