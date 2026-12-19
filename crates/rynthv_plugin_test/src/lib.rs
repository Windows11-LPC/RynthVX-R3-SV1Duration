pub fn locate_plugin_binary(stem: &str) -> std::path::PathBuf {
    let exe = std::env::current_exe().expect("current_exe");
    let target_profile_dir = exe
        .parent()
        .and_then(|p| p.parent())
        .expect("target profile dir");

    let bundle_name = match stem {
        "rynthv_plugin_vst3" => "RynthVX Plugin.vst3",
        "rynthv_ara_vst3" => "RynthVX ARA.vst3",
        other => other,
    };
    let workspace_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");
    let bundled = workspace_root
        .join("target")
        .join("vst3")
        .join(bundle_name)
        .join("Contents")
        .join("x86_64-win")
        .join(bundle_name);
    if bundled.exists() {
        return bundled;
    }

    target_profile_dir.join(format!("{stem}.dll"))
}
