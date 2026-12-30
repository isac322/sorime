//! With the feature `every-processor`, the library for the models consists of files that have to be
//! installed: collects them for `make install` and tells the program where they will be.

use std::{env, fs, io, os::unix::fs::symlink, path::Path};

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=DEP_TRANSCRIBE_CPP_RUNTIME_DIR");
    let Some(library) = env::var_os("DEP_TRANSCRIBE_CPP_RUNTIME_DIR") else {
        return Ok(());
    };
    println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN/../lib/sorime");
    let collected = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/lib-sorime");
    // Builds with other features collect here too. This script changes it, so it runs for each build.
    println!("cargo:rerun-if-changed={}", collected.display());
    if collected.exists() {
        fs::remove_dir_all(&collected)?;
    }
    fs::create_dir_all(&collected)?;
    for file in fs::read_dir(library)? {
        let file = file?;
        let name = file.file_name();
        // Versions follow the ending: libtranscribe.so.0
        if !name.to_string_lossy().contains(".so") {
            continue;
        }
        if file.file_type()?.is_symlink() {
            symlink(fs::read_link(file.path())?, collected.join(name))?;
        } else {
            fs::copy(file.path(), collected.join(name))?;
        }
    }
    Ok(())
}
