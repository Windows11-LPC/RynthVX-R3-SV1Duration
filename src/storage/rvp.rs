use crate::model::{Project, RVP_VERSION, SVP_VERSION};
use serde::Deserialize;

#[derive(Deserialize)]
struct Header {
    format: String,
    version: i32,
}

pub(super) fn validate_version(project: &Project) -> Result<(), String> {
    let version = if let Some(header) = project.extra.get("rynthvProject") {
        let header: Header = serde_json::from_value(header.clone()).map_err(|_| {
            crate::i18n::t("This RVP project's format information is incomplete or damaged.")
                .to_owned()
        })?;
        if header.format != "RVP" {
            return Err(
                crate::i18n::t("This file does not identify itself as an RVP project.").into(),
            );
        }
        // Some writers retain the SVP data version and declare RVP separately.
        if project.version != RVP_VERSION && !(113..=SVP_VERSION).contains(&project.version) {
            return Err(crate::lformat!(
                "This project uses data version {}, which this version of RynthVX cannot open.",
                project.version
            ));
        }
        header.version
    } else {
        project.version
    };
    if version != RVP_VERSION {
        return Err(crate::lformat!(
            "This file uses RVP version {}. This version of RynthVX supports RVP version {}.",
            version,
            RVP_VERSION
        ));
    }
    Ok(())
}
