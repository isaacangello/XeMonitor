//! Metadados de versão do bridge — mesma fonte única do build.zig:
//! VERSION (raiz do repo) + contador de build (XM_BRIDGE_BUILD ou arquivo).
use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());

    // Fonte única da versão: ../../VERSION (uma linha).
    let version = fs::read_to_string(manifest.join("../../VERSION"))
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "0.0.0".to_string());
    println!("cargo:rustc-env=XEMONITOR_VERSION={}", version);
    println!("cargo:rustc-env=XEMONITOR_BRIDGE_VERSION={}", version);
    println!("cargo:rerun-if-changed={}", manifest.join("../../VERSION").display());

    // Contador de build: env XM_BRIDGE_BUILD -> arquivo target/.bridge_build.
    let build = match env::var("XM_BRIDGE_BUILD") {
        Ok(b) if !b.is_empty() => b,
        _ => bump_counter(&manifest.join("../../target")),
    };
    println!("cargo:rustc-env=XEMONITOR_BRIDGE_BUILD={}", build);
    println!("cargo:rerun-if-env-changed=XM_BRIDGE_BUILD");

    let arch = env::var("TARGET").unwrap_or_default();
    println!("cargo:rustc-env=XEMONITOR_BRIDGE_ARCH={}", arch);
}

/// Incrementa target/.bridge_build (3+ dígitos) — paridade com o auto-bump do
/// build.zig (que usava zig-out/.bridge_build).
fn bump_counter(target_dir: &PathBuf) -> String {
    let path = target_dir.join(".bridge_build");
    let n: u32 = fs::read_to_string(&path)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
        + 1;
    let _ = fs::create_dir_all(target_dir);
    let s = format!("{:03}", n);
    let _ = fs::write(&path, &s);
    s
}
