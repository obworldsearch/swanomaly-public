//! With the `cuda` feature the engine embeds the SWX01 device-only fat binary (built by tools/build-cuda-fatbins.sh) from `SWN_CUDA_DIR` (see `cuda_driver_backend!`):
//! nothing is linked, this script only makes cargo rebuild when the variable or the file changes.
fn main() {
    println!("cargo:rerun-if-env-changed=SWN_CUDA_DIR");
    if std::env::var_os("CARGO_FEATURE_CUDA").is_none() {
        return;
    }
    let Some(dir) = std::env::var_os("SWN_CUDA_DIR") else {
        println!(
            "cargo:warning=feature `cuda` needs SWN_CUDA_DIR (crates/engine-cuda/out, from tools/build-cuda-fatbins.sh)"
        );
        return;
    };
    println!("cargo:rerun-if-changed={}", std::path::Path::new(&dir).join("swx01v2.fatbin").display());
}
