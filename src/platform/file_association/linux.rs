use super::{run, write_if_changed};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

const MIME: &str = "application/x-rynthvx-project";
const DESKTOP: &str = "io.github.rynthvx.RynthVX.desktop";
const MIME_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-rynthvx-project">
    <comment>RynthVX Project</comment><glob pattern="*.rvp"/>
  </mime-type>
</mime-info>
"#;

pub(super) fn register(executable: &Path) -> Result<(), String> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".local/share"))
        })
        .ok_or("Cannot locate an absolute XDG data directory")?;
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nName=RynthVX\nComment=Singing synthesis editor\nExec={} %f\nTerminal=false\nMimeType={MIME};\nCategories=AudioVideo;Audio;\nIcon=rynthvx\n",
        quote_exec(executable)?
    );
    let icon = data.join("icons/hicolor/256x256/apps/rynthvx.png");
    write_if_changed(
        &icon,
        include_bytes!("../../../assets/branding/app-icon.png"),
    )?;
    let mime_changed = write_if_changed(
        &data.join("mime/packages/rynthvx-project.xml"),
        MIME_XML.as_bytes(),
    )?;
    let desktop_changed =
        write_if_changed(&data.join("applications").join(DESKTOP), desktop.as_bytes())?;
    // Keep the stamp separate from installed files so interrupted or failed
    // database updates are retried on the next launch.
    let stamp = data.join("rynthvx/rvp-registration");
    let identity = format!("{MIME_XML}\n{desktop}");
    if !mime_changed
        && !desktop_changed
        && std::fs::read(&stamp).ok().as_deref() == Some(identity.as_bytes())
    {
        return Ok(());
    }
    run(Command::new("update-mime-database").arg(data.join("mime")))?;
    run(Command::new("update-desktop-database").arg(data.join("applications")))?;
    run(Command::new("xdg-mime").args(["default", DESKTOP, MIME]))?;
    let actual = Command::new("xdg-mime")
        .args(["query", "default", MIME])
        .output()
        .map_err(|error| error.to_string())?;
    if !actual.status.success() || String::from_utf8_lossy(&actual.stdout).trim() != DESKTOP {
        return Err("The desktop did not accept RynthVX as the default RVP handler.".into());
    }
    write_if_changed(&stamp, identity.as_bytes())?;
    Ok(())
}

fn quote_exec(path: &Path) -> Result<String, String> {
    let path = path.to_str().ok_or("Executable path is not UTF-8")?;
    let mut quoted = String::from("\"");
    for character in path.chars() {
        match character {
            // Desktop entry string escaping is applied before Exec unquoting.
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str(r"\\");
                quoted.push(character);
            }
            '%' => quoted.push_str("%%"),
            '\n' | '\r' => return Err("Desktop executable paths cannot contain newlines".into()),
            _ => quoted.push(character),
        }
    }
    quoted.push('"');
    Ok(quoted)
}
