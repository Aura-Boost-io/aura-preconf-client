fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var_os("PROTOC").is_none() {
        match protoc_bin_vendored::protoc_bin_path() {
            // SAFETY: build scripts run on the main thread before any spawned work.
            Ok(path) => unsafe { std::env::set_var("PROTOC", path) },
            Err(e) => println!(
                "cargo:warning=no vendored protoc for this target ({e}); \
                 falling back to a system protoc on PATH"
            ),
        }
    }
    tonic_prost_build::configure()
        .build_server(false)
        .bytes(".")
        .compile_protos(&["proto/aura/preconfs/edge/v1/edge.proto"], &["proto"])?;
    println!("cargo:rerun-if-changed=proto");
    Ok(())
}
