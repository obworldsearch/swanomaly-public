//! Windows (MinGW) only: link the C++ runtime of `RocksDB` statically into the node. With `libstdc++-6.dll` next to a statically
//! linked `libgcc` the two copies of the thread-local support disagree, and the node dies with an access violation as soon as
//! it opens its database. Build with the `-posix` MinGW compilers (`tools/windows-node-cross.sh` sets them).

use std::error::Error;
use std::path::PathBuf;
use std::process::Command;
use std::{env, fs};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS")? != "windows" || env::var("CARGO_CFG_TARGET_ENV")? != "gnu" {
        return Ok(());
    }
    println!("cargo:rerun-if-env-changed=CXX_x86_64_pc_windows_gnu");
    let cxx = env::var("CXX_x86_64_pc_windows_gnu").unwrap_or_else(|_| "x86_64-w64-mingw32-g++-posix".to_owned());
    let found = Command::new(&cxx).arg("-print-file-name=libstdc++.a").output()?;
    let library = PathBuf::from(String::from_utf8(found.stdout)?.trim());
    if !library.is_file() {
        return Err(format!("{cxx} has no static libstdc++.a").into());
    }
    // A directory that holds the static library only, so that the linker cannot pick the DLL's import library.
    let dir = PathBuf::from(env::var("OUT_DIR")?).join("cxx");
    fs::create_dir_all(&dir)?;
    fs::copy(&library, dir.join("libstdc++.a"))?;
    println!("cargo:rustc-link-arg-bins=-L{}", dir.display());
    println!("cargo:rustc-link-arg-bins=-lstdc++");
    println!("cargo:rustc-link-arg-bins=-lpthread");
    Ok(())
}
