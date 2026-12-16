//! Environment variables and overrides: what the project reads, where each value comes from, and
//! loupe's per-project overrides. An override goes to every dbt command loupe starts (through
//! `Ctx`), never into `.env` or any other project file. Changing one re-parses the project.

use super::{blocking, Core, ProjectRt, R};
use crate::project::env::{loader_key, Environment};
use crate::project::env_vars::{self, EnvRef};
use crate::project::{profiles, DbtProjectFile};
use crate::store;
use crate::types::*;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Everything a resolve needs, read once.
struct Inputs {
    refs: BTreeMap<String, EnvRef>,
    dotenv: Vec<(String, String)>,
    dotenv_path: Option<String>,
    overrides: Vec<(String, String)>,
    process: HashMap<String, String>,
}

impl Core {
    async fn env_inputs(&self, rt: &ProjectRt) -> R<Inputs> {
        let id = rt.id;
        let overrides = self
            .store
            .call(move |c| store::env_overrides(c, id))
            .await?;
        let dir = rt.dir.clone();
        let (refs, env) = blocking(move || {
            let env = Environment::find(&dir);
            let source_paths = DbtProjectFile::read(&dir)
                .map(|f| f.source_paths)
                .unwrap_or_default();
            let profiles = profiles::profiles_path(&dir, &env.merged());
            let files = env_vars::project_files(&dir, &source_paths, profiles.as_deref());
            (env_vars::scan_files(&dir, &files), env)
        })
        .await?;
        Ok(Inputs {
            refs,
            dotenv_path: env.dotenv_path.as_ref().map(|p| p.display().to_string()),
            dotenv: env.dotenv,
            overrides,
            process: std::env::vars().collect(),
        })
    }

    /// The variables the project reads and loupe's overrides, values masked for secret names.
    pub async fn get_env(self: &Arc<Self>, id: ProjectId) -> R<EnvState> {
        let rt = self.rt(id).await?;
        let i = self.env_inputs(&rt).await?;
        Ok(env_vars::resolve(
            &i.refs,
            &i.dotenv,
            &i.overrides,
            &i.process,
            i.dotenv_path,
        ))
    }

    /// Sets (`Some`) or removes (`None`) an override, then re-parses so the manifest follows.
    pub async fn set_env_override(
        self: &Arc<Self>,
        id: ProjectId,
        name: String,
        value: Option<String>,
    ) -> R<EnvState> {
        let name = name.trim().to_string();
        if !env_vars::valid_name(&name) {
            return Err(format!(
                "{name} is not a variable name: use letters, digits and _, not starting with a digit."
            ));
        }
        if loader_key(&name) {
            return Err(format!(
                "{name} can't be overridden: it changes how dbt itself loads."
            ));
        }
        let rt = self.rt(id).await?;
        let n = name.clone();
        self.store
            .call(move |c| store::set_env_override(c, id, &n, value.as_deref()))
            .await?;
        rt.parse_dirty.store(true, Ordering::SeqCst);
        self.clone().drain_parse(rt.clone());
        self.get_env(id).await
    }

    /// The value dbt gets for one variable, secret or not: only on an explicit reveal.
    pub async fn reveal_env_var(
        self: &Arc<Self>,
        id: ProjectId,
        name: String,
    ) -> R<Option<String>> {
        let rt = self.rt(id).await?;
        let i = self.env_inputs(&rt).await?;
        Ok(env_vars::effective(
            &name,
            &i.refs,
            &i.dotenv,
            &i.overrides,
            &i.process,
        ))
    }
}
