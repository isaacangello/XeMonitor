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
}
