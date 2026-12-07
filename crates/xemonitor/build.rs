//! Versão do cliente a partir de VERSION (raiz do repo) — fonte única.
use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let version = fs::read_to_string(manifest.join("../../VERSION"))
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "0.0.0".to_string());
    println!("cargo:rustc-env=XEMONITOR_VERSION={}", version);
    println!("cargo:rerun-if-changed={}", manifest.join("../../VERSION").display());
    // Guarda de sincronia: Cargo.toml [workspace.package] version == VERSION.
    let manifest_toml =
        fs::read_to_string(manifest.join("../../Cargo.toml")).unwrap_or_default();
    let cargo_ver = manifest_toml
        .split("[workspace.package]")
        .nth(1)
        .and_then(|sec| {
            sec.lines().find_map(|l| {
                l.trim().strip_prefix("version = \"").map(|r| {
                    r.trim_end_matches('"').trim_end().to_string()
                })
            })
        })
        .unwrap_or_default();
    if !cargo_ver.is_empty() && cargo_ver != version {
        panic!(
            "VERSION ({version}) != Cargo.toml version ({cargo_ver}) — edite os dois juntos (fonte única: VERSION)"
        );
    }

}
