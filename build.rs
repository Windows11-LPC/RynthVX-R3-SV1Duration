use std::{
    env,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
#[path="native/build.rs"]
mod standard_native;
#[path="native/scripts/build.rs"]
mod script_native;

fn main() {
    build_info();
    script_native::build();
    standard_native::build();
    println!("cargo::rerun-if-changed=assets/branding/app-icon.ico");
    println!("cargo::rerun-if-changed=assets/branding/app-icon.rc");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let target = env::var("TARGET").expect("Cargo must provide TARGET");
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest directory"));
    let resource = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo build output directory"))
        .join("app-icon.res");
    let mut compiler = find_msvc_tools::find(&target, "rc.exe")
        .expect("building the Windows app icon requires the Windows SDK resource compiler");
    let output = compiler
        .current_dir(root)
        .arg("/nologo")
        .arg("/fo")
        .arg(&resource)
        .arg("assets/branding/app-icon.rc")
        .output()
        .expect("could not run the Windows SDK resource compiler");
    assert!(
        output.status.success(),
        "app icon resource compilation failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );

    println!("cargo::rustc-link-arg-bin=rynthvx={}", resource.display());
}

/// Records the build time and commit for the About dialog. Reruns when the checked-out commit
/// or the index changes, so the native libraries are not rebuilt on every source edit.
fn build_info() {
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    let commit = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_default();
    let built = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is before 1970")
        .as_secs();
    println!("cargo::rustc-env=RYNTHVX_COMMIT={commit}");
    println!("cargo::rustc-env=RYNTHVX_BUILD_TIME={}", utc_timestamp(built));
    if let Some(git_dir) = git(&["rev-parse", "--git-dir"]) {
        let git_dir = PathBuf::from(git_dir);
        println!("cargo::rerun-if-changed={}", git_dir.join("HEAD").display());
        println!("cargo::rerun-if-changed={}", git_dir.join("index").display());
        if let Some(reference) = git(&["symbolic-ref", "-q", "HEAD"]) {
            println!("cargo::rerun-if-changed={}", git_dir.join(reference).display());
        }
    }
}

/// Formats seconds since the Unix epoch as `YYYY-MM-DD HH:MM UTC` (civil-from-days algorithm).
fn utc_timestamp(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let minutes = seconds % 86_400 / 60;
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02} UTC", minutes / 60, minutes % 60)
}
