//! `run_results.json` (v6).

use serde::Deserialize;

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct RunResults {
    pub metadata: Metadata,
    pub results: Vec<Result_>,
    pub args: Args,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Metadata {
    pub generated_at: Option<String>,
    pub invocation_id: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Args {
    pub which: Option<String>,
    pub command: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Result_ {
    pub unique_id: String,
    pub status: String,
    pub thread_id: Option<String>,
    pub execution_time: Option<f64>,
    pub message: Option<String>,
    /// Tests: failing rows. Read leniently (number, numeric string, bool or null): one odd value
    /// must never drop the whole file.
    #[serde(deserialize_with = "lenient_count")]
    pub failures: Option<u32>,
    pub timing: Vec<Timing>,
    /// The adapter's own fields: `rows_affected`, Snowflake's `query_id`, BigQuery's
    /// `bytes_processed`.
    pub adapter_response: serde_json::Value,
}

impl Result_ {
    /// Query id, rows and bytes from `adapter_response`, where the adapter reports them.
    pub fn cost(&self) -> crate::types::NodeCost {
        let a = &self.adapter_response;
        let int = |k: &str| {
            a.get(k).and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_f64().map(|f| f as i64))
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            })
        };
        crate::types::NodeCost {
            query_id: a
                .get("query_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from),
            rows_affected: int("rows_affected").filter(|n| *n >= 0),
            bytes: int("bytes_processed")
                .or_else(|| int("bytes_billed"))
                .filter(|n| *n >= 0),
        }
    }
}

fn lenient_count<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    use serde_json::Value;
    let clamp = |f: f64| (f.is_finite() && f >= 0.0).then(|| f.min(u32::MAX as f64) as u32);
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_f64().and_then(clamp),
        Value::String(s) => s.trim().parse::<f64>().ok().and_then(clamp),
        Value::Bool(b) => Some(b as u32),
        _ => None,
    })
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Timing {
    pub name: String,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
}

impl Result_ {
    /// The `execute` timing (start, end), falling back to the widest span of any timing.
    pub fn execute_span(&self) -> (Option<String>, Option<String>) {
        if let Some(t) = self.timing.iter().find(|t| t.name == "execute") {
            return (t.started_at.clone(), t.completed_at.clone());
        }
        let start = self
            .timing
            .iter()
            .filter_map(|t| t.started_at.clone())
            .min();
        let end = self
            .timing
            .iter()
            .filter_map(|t| t.completed_at.clone())
            .max();
        (start, end)
    }
}

impl RunResults {
    pub fn from_slice(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fixture() {
        let rr = RunResults::from_slice(include_bytes!(
            "../../tests/fixtures/run_results_build.json"
        ))
        .unwrap();
        assert_eq!(rr.results.len(), 7);
        let a = rr
            .results
            .iter()
            .find(|r| r.unique_id == "model.v2demo.a")
            .unwrap();
        assert_eq!(a.status, "success");
        assert_eq!(a.thread_id.as_deref(), Some("Thread-2 (worker)"));
        let (s, e) = a.execute_span();
        assert!(s.is_some() && e.is_some());
        assert!(rr.metadata.invocation_id.is_some());
        assert_eq!(a.failures, None);
        let failing = rr
            .results
            .iter()
            .find(|r| r.unique_id == "test.v2demo.unique_c_id.549b5a6e6d")
            .unwrap();
        assert_eq!(failing.failures, Some(1));
    }

    #[test]
    fn odd_failures_values_never_drop_the_file() {
        let json = br#"{"metadata":{},"results":[
            {"unique_id":"t.a","status":"fail","failures":3},
            {"unique_id":"t.b","status":"fail","failures":"12"},
            {"unique_id":"t.c","status":"fail","failures":true},
            {"unique_id":"t.d","status":"pass","failures":null},
            {"unique_id":"t.e","status":"fail","failures":2.0},
            {"unique_id":"t.f","status":"fail","failures":-1},
            {"unique_id":"t.g","status":"fail","failures":"many"},
            {"unique_id":"t.h","status":"fail","failures":{"rows":1}}
        ]}"#;
        let rr = RunResults::from_slice(json).unwrap();
        let got: Vec<Option<u32>> = rr.results.iter().map(|r| r.failures).collect();
        assert_eq!(
            got,
            vec![Some(3), Some(12), Some(1), None, Some(2), None, None, None]
        );
    }
}
