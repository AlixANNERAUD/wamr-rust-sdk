//! Build and run the host test of the private C library of the interpreter.
//! Bare-metal builds use that library. Hosted builds use the system library.

#![cfg(all(feature = "interpreter", unix))]

use std::{env, path::Path, process::Command};

#[test]
fn private_c_library() {
    let package = Path::new(env!("CARGO_MANIFEST_DIR"));
    let include = package.join("interpreter/include");
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wamr-c-library-test");
    let compiler = env::var("WAMR_C_COMPILER").unwrap_or_else(|_| "clang".into());

    let status = Command::new(&compiler)
        .args(["-std=c11", "-Wall", "-Wextra", "-O1", "-ffreestanding"])
        .arg("-I")
        .arg(&include)
        .arg(package.join("interpreter/c_library.c"))
        .arg(package.join("tests/c_library.c"))
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap_or_else(|error| panic!("cannot run the C compiler {compiler}: {error}"));
    assert!(status.success(), "the C library test does not compile");

    // The exit status is the line of the failed check in tests/c_library.c.
    let status = Command::new(&program).status().unwrap();
    assert!(status.success(), "the C library test failed: {status}");
}

#[test]
fn host_output_with_the_private_c_library() {
    let package = Path::new(env!("CARGO_MANIFEST_DIR"));
    let include = package.join("interpreter/include");
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wamr-host-output-test");
    let compiler = env::var("WAMR_C_COMPILER").unwrap_or_else(|_| "clang".into());

    let status = Command::new(&compiler)
        .args(["-std=c11", "-Wall", "-Wextra", "-O1", "-ffreestanding"])
        .arg("-I")
        .arg(&include)
        .arg(package.join("interpreter/c_library.c"))
        .arg(package.join("interpreter/host_output.c"))
        .arg(package.join("tests/host_output.c"))
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap_or_else(|error| panic!("cannot run the C compiler {compiler}: {error}"));
    assert!(status.success(), "the host output test does not compile");

    // The exit status is the line of the failed check in tests/host_output.c.
    let status = Command::new(&program).status().unwrap();
    assert!(status.success(), "the host output test failed: {status}");
}
