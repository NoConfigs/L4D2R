fn main() {
    println!("cargo:rerun-if-changed=vendor/squirrel");
    println!("cargo:rerun-if-changed=src/vscript/bridge.cpp");
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .warnings(false)
        .define("L4D2R_SQ32_VALUES", None)
        .include("vendor/squirrel/include")
        .include("vendor/squirrel/squirrel")
        .include("vendor/squirrel/sqstdlib")
        .flag_if_supported("/EHsc")
        .flag_if_supported("-std=c++11")
        .file("src/vscript/bridge.cpp");
    for entry in std::fs::read_dir("vendor/squirrel/squirrel").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|s| s == "cpp") {
            build.file(path);
        }
    }
    for file in ["sqstdmath.cpp", "sqstdstring.cpp", "sqstdrex.cpp"] {
        build.file(format!("vendor/squirrel/sqstdlib/{file}"));
    }
    build.compile("l4d2r_squirrel");
    steam_dll();
}

/// Windows refuses to start an exe whose DLLs are missing. Load steam_api64.dll
/// on first use instead (src/steam.rs finds it, or the game runs without
/// Steam), and put a copy beside the built exe.
fn steam_dll() {
    let env = |key: &str| std::env::var(key).unwrap_or_default();
    if env("CARGO_CFG_TARGET_OS") != "windows" || env("CARGO_CFG_TARGET_ENV") != "msvc" {
        return;
    }
    println!("cargo:rustc-link-arg-bin=l4d2-rewrite=/DELAYLOAD:steam_api64.dll");
    println!("cargo:rustc-link-arg-bin=l4d2-rewrite=delayimp.lib");
    // OUT_DIR is <profile folder>/build/<package>/out; the Steam crate's is beside it.
    let out = std::path::PathBuf::from(env("OUT_DIR"));
    let Some(profile) = out.ancestors().nth(3) else { return };
    let Ok(packages) = std::fs::read_dir(profile.join("build")) else { return };
    let found = packages
        .flatten()
        .filter(|p| p.file_name().to_string_lossy().starts_with("steamworks-sys-"))
        .map(|p| p.path().join("out/steam_api64.dll"))
        .find(|p| p.is_file());
    if let Some(dll) = found {
        let _ = std::fs::copy(dll, profile.join("steam_api64.dll"));
    }
}
