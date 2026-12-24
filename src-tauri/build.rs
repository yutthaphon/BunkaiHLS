fn main() {
    println!("cargo:rerun-if-changed=../ui/dist");
    if std::env::var("CARGO_FEATURE_CUSTOM_PROTOCOL").is_ok() {
        let index = std::path::Path::new("../ui/dist/index.html");
        if !index.exists() {
            panic!(
                "Missing ../ui/dist/index.html while building with custom-protocol! \
                 Run `bun run build` in `ui/` BEFORE `cargo build` so the standalone .exe never fails with localhost refused to connect."
            );
        }
    }
    tauri_build::build();
}
