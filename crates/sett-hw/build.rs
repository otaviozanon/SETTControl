//! Lets the release workflow stamp the tag version into the hardware report, without
//! changing the workspace version in `Cargo.toml` on every release.

fn main() {
    let version = std::env::var("SETT_VERSION")
        .unwrap_or_else(|_| std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION"));
    println!("cargo:rustc-env=SETT_VERSION={version}");
    println!("cargo:rerun-if-env-changed=SETT_VERSION");
}
