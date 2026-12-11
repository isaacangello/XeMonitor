//! Versão da GUI a partir de VERSION (raiz do repo) — fonte única.
//! No Windows também embute o recurso do PE: **ícone do app + VERSIONINFO**.
//! É o ícone do PE que o Windows usa na barra de título e na barra de tarefas —
//! o lookup pelo tema do GTK (`set_icon_name`) não resolve nesta plataforma
//! (sintoma real 2026-12-11: janela com o ícone padrão do GTK mesmo com o
//! PNG instalado em %APPDATA%\xemonitor\icons\hicolor).
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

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

    println!(
        "cargo:rerun-if-changed={}",
        manifest.join("../../assets/xemonitor.ico").display()
    );

    #[cfg(windows)]
    embed_windows_resource(&manifest, &version);
}

/// Gera e compila o .rc (ícone do app + VERSIONINFO) e o entrega ao linker.
/// Mesma receita do cliente (`crates/xemonitor/build.rs`) — mantida em cópia
/// porque cada crate precisa do seu próprio build.rs.
#[cfg(windows)]
fn embed_windows_resource(manifest: &Path, version: &str) {
    use std::process::Command;

    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let ico = manifest.join("../../assets/xemonitor.ico");
    let ico = fs::canonicalize(&ico).unwrap_or(ico);
    // O pré-processador do .rc trata `\X` como escape sequence: use sempre `/`.
    let ico = ico.display().to_string().replace('\\', "/");

    let mut nums: Vec<String> = version.split('.').map(|s| s.trim().to_string()).collect();
    while nums.len() < 4 {
        nums.push("0".into());
    }
    let numeric = nums.join(",");

    let rc = format!(
        r#"// Gerado por crates/xemonitor-gui/build.rs a partir de VERSION.
1 ICON "{ico}"
1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "XeMonitor"
            VALUE "FileDescription", "XeMonitor GUI - barcode scanner keyboard injector"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "xemonitor-gui"
            VALUE "OriginalFilename", "xemonitor-gui.exe"
            VALUE "ProductName", "XeMonitor"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#,
        ico = ico,
        numeric = numeric,
        version = version
    );

    let rc_path = out.join("xemonitor-gui.rc");
    fs::write(&rc_path, rc).expect("nao foi possivel escrever o .rc do recurso Windows");

    // 1) GNU (msys2/mingw): windres -> objeto COFF, que entra no link.
    let obj = out.join("xemonitor-gui.res.o");
    match Command::new("windres")
        .arg(&rc_path)
        .arg("-O")
        .arg("coff")
        .arg("-o")
        .arg(&obj)
        .status()
    {
        Ok(st) if st.success() => {
            println!("cargo:rustc-link-arg={}", obj.display());
            return;
        }
        Ok(st) => panic!("windres falhou ({st}) ao compilar {}", rc_path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => panic!("erro ao executar windres: {e}"),
    }

    // 2) MSVC: rc.exe -> .res (o link.exe aceita .res como entrada).
    let res = out.join("xemonitor-gui.res");
    match Command::new("rc").arg("/fo").arg(&res).arg(&rc_path).status() {
        Ok(st) if st.success() => {
            println!("cargo:rustc-link-arg={}", res.display());
        }
        Ok(st) => panic!("rc.exe falhou ({st}) ao compilar {}", rc_path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            panic!(
                "recurso Windows nao compilado: nem windres (msys2 ucrt64/bin) nem rc.exe \
                 (Visual C++) encontrados — instale um dos dois (ver docs/windows-build.md)"
            )
        }
        Err(e) => panic!("erro ao executar rc.exe: {e}"),
    }
}