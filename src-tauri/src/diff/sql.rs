//! The SQL a compare sends (D5, D6, D8), behind a `Dialect` for Snowflake and DuckDB. Pure:
//! relations, key, columns and sample rate in, a read-only SELECT out.
//!
//! Every column name is quoted for the dialect, and every value that becomes a string literal
//! is escaped. Relation names come from the manifests, where dbt rendered them for the adapter;
//! they are parsed and rendered again, so an unquoted part must be a bare identifier.
//!
//! A compare is two `dbt show` calls: `schema_sql` (names and types of both sides, and the prod
//! row count from metadata), then one diff SELECT built from what it returned: `keyed_sql` with a
//! key, `profile_sql` without, `count_sql` when the model is not in prod yet.

use super::key::plain;

/// One SQL flavour. The default methods are what Snowflake and DuckDB share.
pub trait Dialect: Sync {
    /// "snowflake" or "duckdb", as stored with a result.
    fn name(&self) -> &'static str;

    /// An identifier, quoted: `"a""b"` for `a"b`.
    fn quote(&self, ident: &str) -> String {
        format!("\"{}\"", ident.replace('"', "\"\""))
    }

    /// A string literal: `'it''s'`.
    fn literal(&self, s: &str) -> String {
        format!("'{}'", s.replace('\'', "''"))
    }

    /// The sample filter's hash. Each key column is cast to text first, so a key retyped from
    /// int to bigint still hashes the same on both sides.
    fn hash(&self, cols: &[String]) -> String {
        let parts: Vec<String> = cols
            .iter()
            .map(|c| format!("cast({} as varchar)", self.quote(c)))
            .collect();
        format!("hash({})", parts.join(", "))
    }

    /// Names, types and positions of both sides' columns, and the prod row count from metadata
    /// (no scan). Rows: `side` ('dev', 'prod' or 'prod_rows'), `name`, `type`, `precision`,
    /// `scale`, `pos`, `rows`.
    fn schema_sql(&self, dev: &Relation, prod: Option<&Relation>) -> String;

    /// A type for comparing the two sides: lower case, aliases folded (`text` is `varchar`).
    fn normalise_type(&self, t: &str) -> String {
        common_type(t)
    }
}

pub struct Snowflake;
pub struct DuckDb;

/// The dialect for a manifest's `adapter_type`; None for the adapters Compare does not support.
pub fn dialect(adapter: &str) -> Option<&'static dyn Dialect> {
    match adapter.to_ascii_lowercase().as_str() {
        "snowflake" => Some(&Snowflake),
        "duckdb" => Some(&DuckDb),
        _ => None,
    }
}

/// dbt renders `--inline` SQL as Jinja; a name with Jinja delimiters would be rendered too.
pub fn jinja_free(sql: &str) -> Result<(), String> {
    if ["{{", "{%", "{#"].iter().any(|d| sql.contains(d)) {
        Err("A table or column name contains Jinja delimiters ({{, {% or {#), which dbt would \
             render. loupe does not compare it."
            .into())
    } else {
        Ok(())
    }
}

/// One part of a relation name and whether it was quoted.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub text: String,
    pub quoted: bool,
}

/// A relation as dbt renders it: `database.schema.identifier`, any part quoted or not.
#[derive(Debug, Clone, PartialEq)]
pub struct Relation {
    pub database: Option<Part>,
    pub schema: Option<Part>,
    pub name: Part,
}

impl Relation {
    pub fn parse(s: &str) -> Result<Relation, String> {
        let bad = || format!("loupe could not read the relation name {s}.");
        let mut parts: Vec<Part> = Vec::new();
        let mut chars = s.trim().chars().peekable();
        loop {
            let part = if chars.peek() == Some(&'"') {
                chars.next();
                let mut text = String::new();
                loop {
                    match chars.next() {
                        Some('"') if chars.peek() == Some(&'"') => {
                            chars.next();
                            text.push('"');
                        }
                        Some('"') => break,
                        Some(c) => text.push(c),
                        None => return Err(bad()),
                    }
                }
                Part { text, quoted: true }
            } else {
                let mut text = String::new();
                while let Some(&c) = chars.peek() {
                    if c == '.' {
                        break;
                    }
                    text.push(c);
                    chars.next();
                }
                if !plain(&text) {
                    return Err(bad());
                }
                Part {
                    text,
                    quoted: false,
                }
            };
            if part.text.is_empty() {
                return Err(bad());
            }
            parts.push(part);
            match chars.next() {
                Some('.') => continue,
                None => break,
                Some(_) => return Err(bad()),
            }
        }
        let mut it = parts.into_iter().rev();
        let name = it.next().ok_or_else(bad)?;
        let schema = it.next();
        let database = it.next();
        if it.next().is_some() {
            return Err(bad());
        }
        Ok(Relation {
            database,
            schema,
            name,
        })
    }

    /// The relation for a FROM clause: quoted parts quoted again, bare ones as they were.
    pub fn render(&self, d: &dyn Dialect) -> String {
        [&self.database, &self.schema, &Some(self.name.clone())]
            .into_iter()
            .flatten()
            .map(|p| render_part(d, p))
            .collect::<Vec<_>>()
            .join(".")
    }
}

fn render_part(d: &dyn Dialect, p: &Part) -> String {
    if p.quoted {
        d.quote(&p.text)
    } else {
        p.text.clone()
    }
}

/// Lower case, with the aliases both dialects share folded together.
fn common_type(t: &str) -> String {
    let t = t.trim().to_ascii_lowercase();
    let base = t.split('(').next().unwrap_or("").trim();
    match base {
        "varchar" | "text" | "string" | "char" | "character" | "character varying" | "bpchar"
        | "nvarchar" | "nchar" => "varchar".into(),
        "int" | "int4" | "integer" | "signed" => "integer".into(),
        "int8" | "bigint" | "long" => "bigint".into(),
        "bool" | "boolean" | "logical" => "boolean".into(),
        "double" | "double precision" | "float8" => "double".into(),
        _ => t,
    }
}

impl Dialect for Snowflake {
    fn name(&self) -> &'static str {
        "snowflake"
    }

    /// Snowflake also reads a backslash in a string literal as an escape.
    fn literal(&self, s: &str) -> String {
        format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''"))
    }

    fn schema_sql(&self, dev: &Relation, prod: Option<&Relation>) -> String {
        // Unquoted names are stored upper case; quoted ones as written.
        let lit = |p: &Part| {
            self.literal(&if p.quoted {
                p.text.clone()
            } else {
                p.text.to_uppercase()
            })
        };
        let info = |r: &Relation, view: &str| match &r.database {
            Some(db) => format!("{}.information_schema.{view}", render_part(self, db)),
            None => format!("information_schema.{view}"),
        };
        let filter = |r: &Relation| {
            let mut w = Vec::new();
            if let Some(s) = &r.schema {
                w.push(format!("table_schema = {}", lit(s)));
            }
            w.push(format!("table_name = {}", lit(&r.name)));
            w.join(" and ")
        };
        let side = |r: &Relation, side: &str| {
            format!(
                "select {} as \"side\", column_name as \"name\", data_type as \"type\", \
                 numeric_precision as \"precision\", numeric_scale as \"scale\", \
                 ordinal_position as \"pos\", cast(null as number) as \"rows\"\n\
                 from {}\nwhere {}",
                self.literal(side),
                info(r, "columns"),
                filter(r)
            )
        };
        let mut parts = vec![side(dev, "dev")];
        if let Some(p) = prod {
            parts.push(side(p, "prod"));
            parts.push(format!(
                "select 'prod_rows', null, null, null, null, null, row_count\nfrom {}\nwhere {}",
                info(p, "tables"),
                filter(p)
            ));
        }
        format!("{}\norder by 1, 6", parts.join("\nunion all\n"))
    }

    fn normalise_type(&self, t: &str) -> String {
        // information_schema reports every integer column as NUMBER(38,0)
        let compact: String = t.split_whitespace().collect::<String>().to_ascii_lowercase();
        if compact == "number(38,0)" || compact == "decimal(38,0)" || compact == "numeric(38,0)" {
            return "bigint".into();
        }
        match common_type(t).as_str() {
            "float" | "float4" | "real" => "double".into(),
            other => other.into(),
        }
    }
}

impl Dialect for DuckDb {
    fn name(&self) -> &'static str {
        "duckdb"
    }

    fn schema_sql(&self, dev: &Relation, prod: Option<&Relation>) -> String {
        // DuckDB matches identifiers case-insensitively, quoted or not.
        let eq = |col: &str, p: &Part| format!("lower({col}) = {}", self.literal(&p.text.to_lowercase()));
        let filter = |r: &Relation, cols: [&str; 3]| {
            let mut w = Vec::new();
            if let Some(db) = &r.database {
                w.push(eq(cols[0], db));
            }
            if let Some(s) = &r.schema {
                w.push(eq(cols[1], s));
            }
            w.push(eq(cols[2], &r.name));
            w.join(" and ")
        };
        const COLUMNS: [&str; 3] = ["table_catalog", "table_schema", "table_name"];
        let side = |r: &Relation, side: &str| {
            format!(
                "select {} as \"side\", column_name as \"name\", data_type as \"type\", \
                 cast(null as integer) as \"precision\", cast(null as integer) as \"scale\", \
                 ordinal_position as \"pos\", cast(null as bigint) as \"rows\"\n\
                 from information_schema.columns\nwhere {}",
                self.literal(side),
                filter(r, COLUMNS)
            )
        };
        let mut parts = vec![side(dev, "dev")];
        if let Some(p) = prod {
            parts.push(side(p, "prod"));
            parts.push(format!(
                "select 'prod_rows', null, null, null, null, null, cast(estimated_size as bigint)\n\
                 from duckdb_tables()\nwhere {}",
                filter(p, ["database_name", "schema_name", "table_name"])
            ));
        }
        format!("{}\norder by 1, 6", parts.join("\nunion all\n"))
    }

    fn normalise_type(&self, t: &str) -> String {
        match common_type(t).as_str() {
            "float" | "float4" | "real" => "float".into(),
            other => other.into(),
        }
    }
}

/// A column both sides have, by its name on each side (matched case-insensitively).
#[derive(Debug, Clone, PartialEq)]
pub struct Col {
    pub dev: String,
    pub prod: String,
}

impl Col {
    pub fn same(name: &str) -> Self {
        Col {
            dev: name.into(),
            prod: name.into(),
        }
    }
}

/// A keyed compare (D6, ruling 27): full outer join on the key, added, removed, matched and
/// changed keys, and per compared column the matched keys whose values differ. Rows with a NULL
/// in any key column are counted per side and left out of the join (NULL never equals NULL, so
/// they would show as both added and removed). Keys that occur more than once on a side are
/// counted too; when there are any, the caller withholds the keyed counts.
pub struct Keyed<'a> {
    /// Rendered relations.
    pub dev: &'a str,
    pub prod: &'a str,
    pub key: &'a [Col],
    /// Shared non-key columns with the same type on both sides.
    pub compare: &'a [Col],
    /// Both sides keep the keys whose hash falls in this percentage (D5).
    pub sample_pct: Option<u32>,
}

/// `sum(...)` that is 0, not null, over no rows, as a bigint.
fn total(expr: &str) -> String {
    format!("cast(coalesce(sum({expr}), 0) as bigint)")
}

pub fn keyed_sql(d: &dyn Dialect, k: &Keyed) -> String {
    let q = |c: &str| d.quote(c);
    let names = |dev: bool| -> Vec<String> {
        k.key
            .iter()
            .map(|c| if dev { c.dev.clone() } else { c.prod.clone() })
            .collect()
    };
    let null_key = |dev: bool| {
        names(dev)
            .iter()
            .map(|c| format!("{} is null", q(c)))
            .collect::<Vec<_>>()
            .join(" or ")
    };
    let side = |rel: &str, name: &str, dev: bool| {
        let pick = |c: &Col| q(if dev { &c.dev } else { &c.prod });
        let mut cols = vec![format!("1 as {}", q("__loupe_row"))];
        cols.extend(k.key.iter().chain(k.compare).map(pick));
        let mut s = format!(
            "{name} as (\n    select {}\n    from {rel}\n    where not ({})",
            cols.join(", "),
            null_key(dev)
        );
        if let Some(pct) = k.sample_pct {
            s.push_str(&format!("\n      and mod(abs({}), 100) < {pct}", d.hash(&names(dev))));
        }
        s.push_str("\n)");
        s
    };
    let dups = |cte: &str, dev: bool| {
        let cols: Vec<String> = names(dev).iter().map(|c| q(c)).collect();
        format!(
            "(select count(*) from (select {} from {cte} group by {} having count(*) > 1) x)",
            cols.join(", "),
            cols.join(", ")
        )
    };
    let on: Vec<String> = k
        .key
        .iter()
        .map(|c| format!("d.{} = p.{}", q(&c.dev), q(&c.prod)))
        .collect();
    let mut joined = vec![
        format!("d.{} as in_dev", q("__loupe_row")),
        format!("p.{} as in_prod", q("__loupe_row")),
    ];
    for (i, c) in k.compare.iter().enumerate() {
        joined.push(format!(
            "case when d.{} is distinct from p.{} then 1 else 0 end as m{i}",
            q(&c.dev),
            q(&c.prod)
        ));
    }
    let both = "in_dev is not null and in_prod is not null";
    let any_diff = if k.compare.is_empty() {
        "0 > 0".to_string()
    } else {
        let ms: Vec<String> = (0..k.compare.len()).map(|i| format!("m{i}")).collect();
        format!("({}) > 0", ms.join(" + "))
    };
    let mut out = vec![
        format!("(select count(*) from {}) as {}", k.dev, q("dev_rows")),
        format!("(select count(*) from {}) as {}", k.prod, q("prod_rows")),
        format!(
            "(select count(*) from {} where {}) as {}",
            k.dev,
            null_key(true),
            q("dev_null_keys")
        ),
        format!(
            "(select count(*) from {} where {}) as {}",
            k.prod,
            null_key(false),
            q("prod_null_keys")
        ),
        format!("{} as {}", dups("dev_side", true), q("dev_duplicate_keys")),
        format!("{} as {}", dups("prod_side", false), q("prod_duplicate_keys")),
        format!(
            "{} as {}",
            total("case when in_prod is null then 1 else 0 end"),
            q("added")
        ),
        format!(
            "{} as {}",
            total("case when in_dev is null then 1 else 0 end"),
            q("removed")
        ),
        format!(
            "{} as {}",
            total(&format!("case when {both} then 1 else 0 end")),
            q("matched")
        ),
        format!(
            "{} as {}",
            total(&format!("case when {both} and {any_diff} then 1 else 0 end")),
            q("changed")
        ),
    ];
    for i in 0..k.compare.len() {
        out.push(format!(
            "{} as {}",
            total(&format!("case when {both} then m{i} else 0 end")),
            q(&format!("m{i}"))
        ));
    }
    format!(
        "with\n{},\n{},\njoined as (\n    select\n        {}\n    from dev_side d\n    full outer join prod_side p on {}\n)\nselect\n    {}\nfrom joined",
        side(k.dev, "dev_side", true),
        side(k.prod, "prod_side", false),
        joined.join(",\n        "),
        on.join(" and "),
        out.join(",\n    ")
    )
}

/// A compare without a key (D4, D5): row counts, and per shared column the nulls and distinct
/// values on each side. `approx` counts distinct values with `approx_count_distinct`.
pub fn profile_sql(d: &dyn Dialect, dev: &str, prod: &str, cols: &[Col], approx: bool) -> String {
    let q = |c: &str| d.quote(c);
    let side = |rel: &str, dev_side: bool| {
        let mut s = vec![format!("count(*) as {}", q("rows"))];
        for (i, c) in cols.iter().enumerate() {
            let c = q(if dev_side { &c.dev } else { &c.prod });
            s.push(format!(
                "{} as {}",
                total(&format!("case when {c} is null then 1 else 0 end")),
                q(&format!("n{i}"))
            ));
            let distinct = if approx {
                format!("approx_count_distinct({c})")
            } else {
                format!("count(distinct {c})")
            };
            s.push(format!("{distinct} as {}", q(&format!("u{i}"))));
        }
        format!("(\n    select\n        {}\n    from {rel}\n)", s.join(",\n        "))
    };
    let mut out = vec![
        format!("d.{} as {}", q("rows"), q("dev_rows")),
        format!("p.{} as {}", q("rows"), q("prod_rows")),
    ];
    for i in 0..cols.len() {
        for (side, short, word) in [("d", "n", "dev_nulls"), ("p", "n", "prod_nulls")]
            .into_iter()
            .chain([("d", "u", "dev_distinct"), ("p", "u", "prod_distinct")])
        {
            out.push(format!(
                "{side}.{} as {}",
                q(&format!("{short}{i}")),
                q(&format!("{word}_{i}"))
            ));
        }
    }
    format!(
        "select\n    {}\nfrom {} d\ncross join {} p",
        out.join(",\n    "),
        side(dev, true),
        side(prod, false)
    )
}

/// The dev row count of a model that is not in prod yet.
pub fn count_sql(d: &dyn Dialect, dev: &str) -> String {
    format!("select count(*) as {} from {dev}", d.quote("dev_rows"))
}

/// What a drill-down lists (D8).
#[derive(Debug, Clone, PartialEq)]
pub enum Drill {
    /// Matched keys whose value of this column differs, dev and prod values side by side.
    Column(Col),
    /// Keys only in dev.
    Added,
    /// Keys only in prod.
    Removed,
}

/// D8: a query for the SQL workbench, where the user can edit it before running. Each side's
/// columns by that side's own names. No limit of its own: the workbench's limit field applies.
pub fn drill_sql(d: &dyn Dialect, dev: &str, prod: &str, key: &[Col], what: &Drill) -> String {
    let q = |c: &str| d.quote(c);
    let on: Vec<String> = key
        .iter()
        .map(|k| format!("d.{} = p.{}", q(&k.dev), q(&k.prod)))
        .collect();
    let on = on.join(" and ");
    let keys = |alias: &str, dev_side: bool| -> Vec<String> {
        key.iter()
            .map(|k| format!("{alias}.{}", q(if dev_side { &k.dev } else { &k.prod })))
            .collect()
    };
    let not_null = |alias: &str, dev_side: bool| {
        keys(alias, dev_side)
            .iter()
            .map(|k| format!("{k} is not null"))
            .collect::<Vec<_>>()
            .join(" and ")
    };
    match what {
        Drill::Column(column) => {
            let mut cols = keys("d", true);
            cols.push(format!("d.{} as {}", q(&column.dev), q(&format!("dev_{}", column.dev))));
            cols.push(format!("p.{} as {}", q(&column.prod), q(&format!("prod_{}", column.prod))));
            format!(
                "select\n    {}\nfrom {dev} d\njoin {prod} p on {on}\nwhere d.{} is distinct from p.{}\norder by {}",
                cols.join(",\n    "),
                q(&column.dev),
                q(&column.prod),
                keys("d", true).join(", ")
            )
        }
        Drill::Added | Drill::Removed => {
            let added = matches!(what, Drill::Added);
            let (from, other, a, b) = if added { (dev, prod, "d", "p") } else { (prod, dev, "p", "d") };
            format!(
                "select\n    {}.*\nfrom {from} {a}\nwhere {}\n  and not exists (select 1 from {other} {b} where {on})\norder by {}",
                a,
                not_null(a, added),
                keys(a, added).join(", ")
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(s: &str) -> Relation {
        Relation::parse(s).unwrap()
    }

    #[test]
    fn relations_parse_and_render() {
        let r = rel(r#""fixture"."main"."orders""#);
        assert_eq!(r.database.as_ref().unwrap().text, "fixture");
        assert!(r.name.quoted);
        assert_eq!(r.render(&DuckDb), r#""fixture"."main"."orders""#);
        let r = rel("ANALYTICS.DBT_DEV.ORDERS");
        assert!(!r.schema.as_ref().unwrap().quoted);
        assert_eq!(r.render(&Snowflake), "ANALYTICS.DBT_DEV.ORDERS");
        let r = rel(r#"main."we""ird.name""#);
        assert_eq!(r.database, None);
        assert_eq!(r.name.text, r#"we"ird.name"#);
        assert_eq!(r.render(&DuckDb), r#"main."we""ird.name""#);
        assert_eq!(rel("orders").schema, None);
        for bad in [
            "",
            "a..b",
            "a.b.c.d",
            "\"open",
            "a; drop table x",
            "a.b c",
            "\"a\"x",
            "a.\"\"",
        ] {
            assert!(Relation::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn quoting_and_literals() {
        assert_eq!(DuckDb.quote(r#"a"b"#), r#""a""b""#);
        assert_eq!(DuckDb.literal("it's"), "'it''s'");
        // DuckDB strings take a backslash as it is; Snowflake reads it as an escape
        assert_eq!(DuckDb.literal(r"a\'b"), r"'a\''b'");
        assert_eq!(Snowflake.literal(r"a\'b"), r"'a\\''b'");
        assert!(jinja_free("select 1").is_ok());
        assert!(jinja_free("select \"{{ x }}\"").is_err());
        assert_eq!(
            DuckDb.hash(&["id".into(), "day".into()]),
            r#"hash(cast("id" as varchar), cast("day" as varchar))"#
        );
        assert!(dialect("Snowflake").is_some());
        assert!(dialect("bigquery").is_none());
    }

    #[test]
    fn types_normalise() {
        let s = &Snowflake;
        assert_eq!(s.normalise_type("NUMBER(38,0)"), "bigint");
        assert_eq!(s.normalise_type("TEXT"), s.normalise_type("varchar(100)"));
        assert_eq!(s.normalise_type("STRING"), "varchar");
        assert_eq!(s.normalise_type("NUMBER(38,2)"), "number(38,2)");
        assert_eq!(s.normalise_type("FLOAT"), "double");
        let d = &DuckDb;
        assert_eq!(d.normalise_type("INTEGER"), d.normalise_type("int4"));
        assert_eq!(d.normalise_type("TEXT"), "varchar");
        assert_ne!(d.normalise_type("INTEGER"), d.normalise_type("BIGINT"));
        assert_eq!(d.normalise_type("DECIMAL(18,3)"), "decimal(18,3)");
    }

    #[test]
    fn schema_snowflake() {
        let dev = rel("ANALYTICS.DBT_DEV.ORDERS");
        let prod = rel(r#""ANALYTICS"."Prod"."orders""#);
        assert_eq!(
            Snowflake.schema_sql(&dev, Some(&prod)),
            r#"select 'dev' as "side", column_name as "name", data_type as "type", numeric_precision as "precision", numeric_scale as "scale", ordinal_position as "pos", cast(null as number) as "rows"
from ANALYTICS.information_schema.columns
where table_schema = 'DBT_DEV' and table_name = 'ORDERS'
union all
select 'prod' as "side", column_name as "name", data_type as "type", numeric_precision as "precision", numeric_scale as "scale", ordinal_position as "pos", cast(null as number) as "rows"
from "ANALYTICS".information_schema.columns
where table_schema = 'Prod' and table_name = 'orders'
union all
select 'prod_rows', null, null, null, null, null, row_count
from "ANALYTICS".information_schema.tables
where table_schema = 'Prod' and table_name = 'orders'
order by 1, 6"#
        );
        assert_eq!(
            Snowflake.schema_sql(&rel("ORDERS"), None),
            r#"select 'dev' as "side", column_name as "name", data_type as "type", numeric_precision as "precision", numeric_scale as "scale", ordinal_position as "pos", cast(null as number) as "rows"
from information_schema.columns
where table_name = 'ORDERS'
order by 1, 6"#
        );
    }

    #[test]
    fn schema_duckdb() {
        let dev = rel(r#""fixture"."main"."orders""#);
        let prod = rel(r#""fixture"."Prod"."o'rders""#);
        assert_eq!(
            DuckDb.schema_sql(&dev, Some(&prod)),
            r#"select 'dev' as "side", column_name as "name", data_type as "type", cast(null as integer) as "precision", cast(null as integer) as "scale", ordinal_position as "pos", cast(null as bigint) as "rows"
from information_schema.columns
where lower(table_catalog) = 'fixture' and lower(table_schema) = 'main' and lower(table_name) = 'orders'
union all
select 'prod' as "side", column_name as "name", data_type as "type", cast(null as integer) as "precision", cast(null as integer) as "scale", ordinal_position as "pos", cast(null as bigint) as "rows"
from information_schema.columns
where lower(table_catalog) = 'fixture' and lower(table_schema) = 'prod' and lower(table_name) = 'o''rders'
union all
select 'prod_rows', null, null, null, null, null, cast(estimated_size as bigint)
from duckdb_tables()
where lower(database_name) = 'fixture' and lower(schema_name) = 'prod' and lower(table_name) = 'o''rders'
order by 1, 6"#
        );
    }

    #[test]
    fn keyed_sampled() {
        let key = [Col::same("order_id")];
        let compare = [Col::same("status"), Col { dev: "Amount".into(), prod: "AMOUNT".into() }];
        let sql = keyed_sql(
            &Snowflake,
            &Keyed {
                dev: "DB.DEV.ORDERS",
                prod: "DB.PROD.ORDERS",
                key: &key,
                compare: &compare,
                sample_pct: Some(10),
            },
        );
        assert_eq!(
            sql,
            r#"with
dev_side as (
    select 1 as "__loupe_row", "order_id", "status", "Amount"
    from DB.DEV.ORDERS
    where not ("order_id" is null)
      and mod(abs(hash(cast("order_id" as varchar))), 100) < 10
),
prod_side as (
    select 1 as "__loupe_row", "order_id", "status", "AMOUNT"
    from DB.PROD.ORDERS
    where not ("order_id" is null)
      and mod(abs(hash(cast("order_id" as varchar))), 100) < 10
),
joined as (
    select
        d."__loupe_row" as in_dev,
        p."__loupe_row" as in_prod,
        case when d."status" is distinct from p."status" then 1 else 0 end as m0,
        case when d."Amount" is distinct from p."AMOUNT" then 1 else 0 end as m1
    from dev_side d
    full outer join prod_side p on d."order_id" = p."order_id"
)
select
    (select count(*) from DB.DEV.ORDERS) as "dev_rows",
    (select count(*) from DB.PROD.ORDERS) as "prod_rows",
    (select count(*) from DB.DEV.ORDERS where "order_id" is null) as "dev_null_keys",
    (select count(*) from DB.PROD.ORDERS where "order_id" is null) as "prod_null_keys",
    (select count(*) from (select "order_id" from dev_side group by "order_id" having count(*) > 1) x) as "dev_duplicate_keys",
    (select count(*) from (select "order_id" from prod_side group by "order_id" having count(*) > 1) x) as "prod_duplicate_keys",
    cast(coalesce(sum(case when in_prod is null then 1 else 0 end), 0) as bigint) as "added",
    cast(coalesce(sum(case when in_dev is null then 1 else 0 end), 0) as bigint) as "removed",
    cast(coalesce(sum(case when in_dev is not null and in_prod is not null then 1 else 0 end), 0) as bigint) as "matched",
    cast(coalesce(sum(case when in_dev is not null and in_prod is not null and (m0 + m1) > 0 then 1 else 0 end), 0) as bigint) as "changed",
    cast(coalesce(sum(case when in_dev is not null and in_prod is not null then m0 else 0 end), 0) as bigint) as "m0",
    cast(coalesce(sum(case when in_dev is not null and in_prod is not null then m1 else 0 end), 0) as bigint) as "m1"
from joined"#
        );
    }

    #[test]
    fn keyed_composite_unsampled_and_no_columns() {
        let key = [Col::same("id"), Col::same("day")];
        let sql = keyed_sql(
            &DuckDb,
            &Keyed {
                dev: r#""db"."dev"."t""#,
                prod: r#""db"."prod"."t""#,
                key: &key,
                compare: &[],
                sample_pct: None,
            },
        );
        assert_eq!(
            sql,
            r#"with
dev_side as (
    select 1 as "__loupe_row", "id", "day"
    from "db"."dev"."t"
    where not ("id" is null or "day" is null)
),
prod_side as (
    select 1 as "__loupe_row", "id", "day"
    from "db"."prod"."t"
    where not ("id" is null or "day" is null)
),
joined as (
    select
        d."__loupe_row" as in_dev,
        p."__loupe_row" as in_prod
    from dev_side d
    full outer join prod_side p on d."id" = p."id" and d."day" = p."day"
)
select
    (select count(*) from "db"."dev"."t") as "dev_rows",
    (select count(*) from "db"."prod"."t") as "prod_rows",
    (select count(*) from "db"."dev"."t" where "id" is null or "day" is null) as "dev_null_keys",
    (select count(*) from "db"."prod"."t" where "id" is null or "day" is null) as "prod_null_keys",
    (select count(*) from (select "id", "day" from dev_side group by "id", "day" having count(*) > 1) x) as "dev_duplicate_keys",
    (select count(*) from (select "id", "day" from prod_side group by "id", "day" having count(*) > 1) x) as "prod_duplicate_keys",
    cast(coalesce(sum(case when in_prod is null then 1 else 0 end), 0) as bigint) as "added",
    cast(coalesce(sum(case when in_dev is null then 1 else 0 end), 0) as bigint) as "removed",
    cast(coalesce(sum(case when in_dev is not null and in_prod is not null then 1 else 0 end), 0) as bigint) as "matched",
    cast(coalesce(sum(case when in_dev is not null and in_prod is not null and 0 > 0 then 1 else 0 end), 0) as bigint) as "changed"
from joined"#
        );
    }

    #[test]
    fn profile_both_dialects() {
        let cols = [Col::same("a"), Col::same("b")];
        assert_eq!(
            profile_sql(&DuckDb, r#""db"."dev"."t""#, r#""db"."prod"."t""#, &cols[..1], false),
            r#"select
    d."rows" as "dev_rows",
    p."rows" as "prod_rows",
    d."n0" as "dev_nulls_0",
    p."n0" as "prod_nulls_0",
    d."u0" as "dev_distinct_0",
    p."u0" as "prod_distinct_0"
from (
    select
        count(*) as "rows",
        cast(coalesce(sum(case when "a" is null then 1 else 0 end), 0) as bigint) as "n0",
        count(distinct "a") as "u0"
    from "db"."dev"."t"
) d
cross join (
    select
        count(*) as "rows",
        cast(coalesce(sum(case when "a" is null then 1 else 0 end), 0) as bigint) as "n0",
        count(distinct "a") as "u0"
    from "db"."prod"."t"
) p"#
        );
        let sql = profile_sql(&Snowflake, "D.DEV.T", "D.PROD.T", &cols, true);
        assert_eq!(sql.matches("approx_count_distinct(\"b\") as \"u1\"").count(), 2);
        assert!(sql.contains("p.\"u1\" as \"prod_distinct_1\""));
    }

    #[test]
    fn count_and_drill() {
        assert_eq!(
            count_sql(&DuckDb, r#""db"."dev"."t""#),
            r#"select count(*) as "dev_rows" from "db"."dev"."t""#
        );
        // each side by its own names
        let key = [Col { dev: "order_id".into(), prod: "ORDER_ID".into() }];
        let (dev, prod) = (r#""fixture"."main"."orders""#, r#""fixture"."prod"."orders""#);
        let status = Col { dev: "status".into(), prod: "Status".into() };
        assert_eq!(
            drill_sql(&DuckDb, dev, prod, &key, &Drill::Column(status)),
            r#"select
    d."order_id",
    d."status" as "dev_status",
    p."Status" as "prod_Status"
from "fixture"."main"."orders" d
join "fixture"."prod"."orders" p on d."order_id" = p."ORDER_ID"
where d."status" is distinct from p."Status"
order by d."order_id""#
        );
        assert_eq!(
            drill_sql(&DuckDb, dev, prod, &key, &Drill::Added),
            r#"select
    d.*
from "fixture"."main"."orders" d
where d."order_id" is not null
  and not exists (select 1 from "fixture"."prod"."orders" p where d."order_id" = p."ORDER_ID")
order by d."order_id""#
        );
        assert_eq!(
            drill_sql(&DuckDb, dev, prod, &key, &Drill::Removed),
            r#"select
    p.*
from "fixture"."prod"."orders" p
where p."ORDER_ID" is not null
  and not exists (select 1 from "fixture"."main"."orders" d where d."order_id" = p."ORDER_ID")
order by p."ORDER_ID""#
        );
    }
}
