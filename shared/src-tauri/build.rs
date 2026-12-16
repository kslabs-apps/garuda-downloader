fn main() {
    // A DEV build shows its full version (DM-014): the release workflow sets this.
    println!("cargo:rerun-if-env-changed=KSDM_BUILD_VERSION");
    tauri_build::build()
}
