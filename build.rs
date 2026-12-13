fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resources = winresource::WindowsResource::new();
        resources.set_icon("assets/icon.ico");
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
            && let Ok(prefix) = std::env::var("OPENWHISPR_MINGW_PREFIX")
        {
            resources.set_windres_path(&format!("{prefix}-windres"));
            resources.set_ar_path(&format!("{prefix}-ar"));
        }
        resources
            .compile()
            .expect("Không nhúng được biểu tượng OpenWhispr vào tệp EXE");
    }
}
