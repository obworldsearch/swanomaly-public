//! Embeds the graphics kernel of the science units when it has been built (`tools/build-science-fatbin.sh`, or `SWN_SCIENCE_FATBIN`).
//! Without it the program computes on the processor only and says so.

use std::path::PathBuf;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(science_gpu)");
    println!("cargo::rerun-if-env-changed=SWN_SCIENCE_FATBIN");
    let fatbin = std::env::var_os("SWN_SCIENCE_FATBIN")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("CARGO_MANIFEST_DIR").map(|d| PathBuf::from(d).join("cuda/out/science.fatbin")));
    let Some(fatbin) = fatbin else { return };
    println!("cargo::rerun-if-changed={}", fatbin.display());
    if fatbin.is_file() {
        println!("cargo::rustc-env=SCIENCE_FATBIN_PATH={}", fatbin.display());
        println!("cargo::rustc-cfg=science_gpu");
    }
}
