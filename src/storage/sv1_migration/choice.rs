use crate::model::Project;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sv1ProjectHandling {
    NeverMigrate,
    AlwaysMigrate,
    #[default]
    AlwaysAsk,
}

const DECISION_KEY: &str = "rynthvSv1Migration";

pub fn has_remembered_decision(project: &Project) -> bool {
    matches!(
        project.extra.get(DECISION_KEY).and_then(serde_json::Value::as_str),
        Some("keep" | "migrated")
    )
}

pub fn remember_decision(project: &mut Project, migrated: bool) {
    project.extra.insert(
        DECISION_KEY.into(),
        serde_json::Value::String(if migrated { "migrated" } else { "keep" }.into()),
    );
}
