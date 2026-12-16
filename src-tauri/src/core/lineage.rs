//! The selector Lineage page (ruling 16): a dbt selector resolved with `dbt ls`, drawn as the
//! graph of the nodes it selects. The ls call writes only below the app cache dir, so it
//! needs no lock.

use super::{Core, LockExt, R};
use crate::changes::compute::{self, OUTPUT_KEYS};
use crate::dbt::log::parse_line;
use crate::dbt::runner;
use crate::project::profiles;
use crate::types::*;
use crate::util;
use std::path::Path;
use std::sync::Arc;

/// `dbt ls` args for a selector (before `final_args` adds `--log-format json` and `--target`).
/// `state`: the production manifest's folder, for `state:` selectors.
pub(crate) fn selector_ls_args(
    select: &str,
    target_path: &Path,
    log_dir: &Path,
    profiles_dir: Option<&Path>,
    state: Option<&Path>,
) -> Vec<String> {
    let mut a: Vec<String> = vec!["ls".into(), "--select".into()];
    a.extend(select.split_whitespace().map(String::from));
    a.extend(["--output".into(), "json".into(), "--output-keys".into()]);
    a.extend(OUTPUT_KEYS.iter().map(|k| k.to_string()));
    if let Some(s) = state.filter(|_| select.contains("state:")) {
        a.extend(["--state".into(), s.display().to_string()]);
    }
    a.extend([
        "--target-path".into(),
        target_path.display().to_string(),
        "--log-path".into(),
        log_dir.display().to_string(),
    ]);
    if let Some(p) = profiles_dir {
        a.extend(["--profiles-dir".into(), p.display().to_string()]);
    }
    a
}

/// The first error dbt printed, or its stderr, for a failed ls.
fn ls_error(cap: &runner::Captured) -> String {
    let first = cap
        .stdout
        .iter()
        .map(|l| parse_line(l))
        .find(|l| l.level == "error")
        .map(|l| util::clean_dbt_msg(&l.msg))
        .filter(|m| !m.is_empty())
        .or_else(|| cap.stderr.iter().find(|l| !l.trim().is_empty()).cloned());
    match first {
        Some(m) => format!("dbt ls failed: {m}"),
        None => "dbt ls failed.".into(),
    }
}

impl Core {
    pub async fn select_lineage(self: &Arc<Self>, id: ProjectId, select: String) -> R<Lineage> {
        let select = select.trim().to_string();
        if select.is_empty() {
            return Err("Type a selector, such as state:modified+ or tag:daily.".into());
        }
        let rt = self.rt(id).await?;
        let ix = self.index_or_err(&rt).await?;
        let ctx = self.ctx(&rt).await?;
        let info = self.dbt_info(&ctx.env, &rt.dir).await;
        if let Some(p) = info.problem {
            return Err(p);
        }
        let base = self.cache_dir.join("projects").join(id.to_string());
        let profiles_dir = profiles::profiles_path(&rt.dir, &ctx.env.merged())
            .and_then(|p| p.parent().map(Path::to_path_buf));
        let state = ctx.row.defer_path.as_ref().map(std::path::PathBuf::from);
        let args = selector_ls_args(
            &select,
            &base.join("lineage-target"),
            &base.join("lineage-logs"),
            profiles_dir.as_deref(),
            state.as_deref(),
        );
        let (args, _) = runner::final_args(&args, ctx.row.target.as_deref(), None, false);
        let cap = self.capture(&ctx, &rt.dir, &args).await?;
        if !cap.success {
            return Err(ls_error(&cap));
        }
        let ids: Vec<String> = compute::parse_ls_events(&cap.stdout)
            .into_iter()
            .map(|r| r.unique_id)
            .collect();
        let latest = rt.latest();
        let mut lineage = ix.subgraph(&ids, |u| latest.get(u).map(|l| l.status.status.clone()));
        let report = rt.score.l().report.clone();
        if let Some(r) = report {
            let threshold = self
                .score_declaration(&rt)
                .await
                .and_then(|d| d.fail_any_item_under);
            for n in &mut lineage.nodes {
                n.score_failing = r.evaluables.get(&n.unique_id).map(|e| e.failing(threshold));
            }
        }
        Ok(lineage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selector_args_split_words_and_add_state_only_for_state_selectors() {
        let t = Path::new("/c/t");
        let l = Path::new("/c/l");
        let s = Path::new("/prod");
        let a = selector_ls_args("tag:daily orders+", t, l, None, Some(s));
        assert_eq!(&a[..4], &["ls", "--select", "tag:daily", "orders+"]);
        assert!(!a.contains(&"--state".to_string()));
        assert!(a.windows(2).any(|w| w == ["--target-path", "/c/t"]));

        let a = selector_ls_args("state:modified+", t, l, Some(Path::new("/p")), Some(s));
        assert!(a.windows(2).any(|w| w == ["--state", "/prod"]));
        assert!(a.windows(2).any(|w| w == ["--profiles-dir", "/p"]));
    }

    #[test]
    fn subgraph_keeps_edges_inside_the_selection() {
        let ix = crate::index::testutil::fixture_index();
        let ids = [
            "model.loupe_fixture.stg_orders",
            "model.loupe_fixture.orders",
            "test.loupe_fixture.not_null_orders_order_id.cf6c17daed",
        ]
        .map(String::from);
        let l = ix.subgraph(&ids, |u| {
            (u == "test.loupe_fixture.not_null_orders_order_id.cf6c17daed")
                .then(|| "fail".to_string())
        });
        let names: Vec<_> = l.nodes.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["orders", "stg_orders"], "tests left out");
        assert_eq!(
            l.edges,
            vec![(
                "model.loupe_fixture.stg_orders".to_string(),
                "model.loupe_fixture.orders".to_string()
            )]
        );
        let orders = &l.nodes[0];
        assert!(orders.has_hidden_parents, "stg_payments is outside");
        assert_eq!(orders.tests.total, 3);
        assert_eq!(orders.tests.run, 1);
        assert_eq!(orders.tests.failing, 1);
    }
}
