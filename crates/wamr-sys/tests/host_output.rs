//! Build and run the host test of the host output function. The test uses the
//! C library of the host, as the firmware uses its own.

#![cfg(all(feature = "interpreter", unix))]

use std::{env, path::Path, process::Command};

#[test]
fn host_output() {
    let package = Path::new(env!("CARGO_MANIFEST_DIR"));
    let program = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wamr-host-output-test");
    let compiler = env::var("WAMR_C_COMPILER").unwrap_or_else(|_| "clang".into());

    let status = Command::new(&compiler)
        .args(["-std=c11", "-Wall", "-Wextra", "-O1"])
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
