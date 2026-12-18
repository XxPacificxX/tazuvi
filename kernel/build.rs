use std::path::PathBuf;
use std::process::Command;

fn main() {
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    println!("cargo:rustc-link-arg=-T{}/linker.ld", dir.display());
    println!("cargo:rerun-if-changed=linker.ld");

    // Build the user programs that ship inside the kernel image.
    let user = dir.join("../user");
    for path in [
        "src",
        "Cargo.toml",
        "linker.ld",
        "build.rs",
        ".cargo/config.toml",
    ] {
        println!("cargo:rerun-if-changed={}", user.join(path).display());
    }
    let target_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("user-target");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let status = Command::new(cargo)
        .current_dir(&user)
        .args(["build", "--release", "--target-dir"])
        .arg(&target_dir)
        // Don't leak the kernel's compiler settings into the user build.
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CARGO_TARGET_DIR")
        .status()
        .expect("failed to run cargo for the user programs");
    assert!(status.success(), "building the user programs failed");
    println!(
        "cargo:rustc-env=USER_PROGRAMS={}",
        target_dir.join("x86_64-unknown-none/release").display()
    );
}
