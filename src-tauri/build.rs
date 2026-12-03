fn main() {
    // EXPECTED_CLI_VERSION comes from upstream.lock, the one file that pins the OpenCode release.
    let lock = std::fs::read_to_string("../upstream.lock").expect("read ../upstream.lock");
    let version = lock
        .lines()
        .find_map(|l| l.strip_prefix("EXPECTED_CLI_VERSION="))
        .map(|v| v.trim().to_string())
        .expect("EXPECTED_CLI_VERSION in upstream.lock");
    println!("cargo:rustc-env=EXPECTED_CLI_VERSION={version}");
    println!("cargo:rerun-if-changed=../upstream.lock");
    tauri_build::build()
}
