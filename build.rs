//! Põe o ícone dentro do .exe. O .res é gerado a partir de assets/clutch-replay.ico.
fn main() {
    println!("cargo:rerun-if-changed=assets/clutch-replay.res");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bins={dir}/assets/clutch-replay.res");
    }
}
