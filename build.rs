use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=NODETREE_EXIG_PATH");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is always set by Cargo"));
    let dest_path = out_dir.join("compiled_schemas.rs");

    if let Ok(exig_paths) = env::var("NODETREE_EXIG_PATH") {
        for path in env::split_paths(&exig_paths) {
            if !path.as_os_str().is_empty() {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
        // TODO: Invoke exi-codegen / exig -> .rs processor to emit static grammar tables.
        fs::write(
            &dest_path,
            "// Placeholder for compiled .exig schema grammar tables.\n",
        )
        .expect("failed to write compiled_schemas.rs");
    } else {
        fs::write(
            &dest_path,
            "// No NODETREE_EXIG_PATH set; no pre-baked schemas compiled.\n",
        )
        .expect("failed to write compiled_schemas.rs");
    }
}
