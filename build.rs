use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=src/backend/ladybird_shim.h");
    println!("cargo:rerun-if-changed=src/backend/ladybird_shim.cpp");
    println!("cargo:rerun-if-env-changed=LADYBIRD_PREFIX");
    println!("cargo:rerun-if-env-changed=RWEB_GL_LIB_PATH");

    let prefix = env::var("LADYBIRD_PREFIX")
        .map(PathBuf::from)
        .expect("LADYBIRD_PREFIX must be set (run inside nix develop / direnv)");

    let include_dir = prefix.join("include");
    let lib_dir = prefix.join("lib");

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++23")
        .file("src/backend/ladybird_shim.cpp")
        .include("src/backend")
        .include("src/backend/compat")
        .include(&include_dir)
        .include(include_dir.join("Libraries"))
        .include(include_dir.join("Services"))
        .flag_if_supported("-Wno-unused-parameter")
        .flag_if_supported("-Wno-missing-field-initializers")
        .flag_if_supported("-Wno-deprecated-declarations")
        .flag_if_supported("-U_FORTIFY_SOURCE")
        .define("AK_OS_LINUX", None)
        .define("USE_VULKAN_DMABUF_IMAGES", None);
    build.compile("rweb_ladybird_shim");

    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib_dir.display());

    for lib in [
        "lagom-webview",
        "lagom-webcommon",
        "lagom-core",
        "lagom-gfx",
        "lagom-url",
        "lagom-ipc",
        "lagom-ak",
        "lagom-threading",
        "lagom-compositing",
        "lagom-requests",
        "lagom-http",
        "lagom-devtools",
        "lagom-audio",
        "lagom-database",
        "lagom-filesystem",
        "lagom-unicode",
        "lagom-textcodec",
        "lagom-crypto",
        "lagom-tls",
        "lagom-dns",
        "lagom-imagedecoderclient",
        "lagom-mediaclient",
        "lagom-sandbox",
        "lagom-wakelock",
    ] {
        println!("cargo:rustc-link-lib=dylib={lib}");
    }

    println!("cargo:rustc-env=RWEB_LADYBIRD_PREFIX={}", prefix.display());
    if let Ok(gl_path) = env::var("RWEB_GL_LIB_PATH")
        && !gl_path.is_empty()
    {
        println!("cargo:rustc-env=RWEB_GL_LIB_PATH={gl_path}");
    }
}
