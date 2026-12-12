// Windows linkers normally reserve a smaller main-thread stack than the
// recursive compiler needs for larger projects, especially in debug builds.
// Reserve 8 MiB for the compiler CLI, not for generated Thorn executables.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
            Ok("msvc") => println!("cargo:rustc-link-arg-bin=thorn=/STACK:8388608"),
            Ok("gnu") => println!("cargo:rustc-link-arg-bin=thorn=-Wl,--stack,8388608"),
            _ => {}
        }
    }
}
