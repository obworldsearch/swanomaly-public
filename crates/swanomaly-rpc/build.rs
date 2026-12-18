//! Compiles `proto/swanomaly/node/v1/node.proto` with a pure-Rust protobuf compiler (no `protoc`
//! in the build image) and generates the tonic client and server (ADR 0018).

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=proto");
    let fds = protox::compile(["swanomaly/node/v1/node.proto"], ["proto"])?;
    tonic_prost_build::configure().build_server(true).build_client(true).compile_fds(fds)?;
    Ok(())
}
