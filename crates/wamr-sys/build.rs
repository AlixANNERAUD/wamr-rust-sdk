/*
 * Copyright (C) 2023 Liquid Reply GmbH. All rights reserved.
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */

extern crate bindgen;
extern crate cmake;

use cmake::Config;
use std::{
    env,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    path::PathBuf,
};

const LLVM_LIBRARIES: &[&str] = &[
    // keep alphabet order
    "LLVMOrcJIT",
    "LLVMOrcShared",
    "LLVMOrcTargetProcess",
    "LLVMPasses",
    "LLVMProfileData",
    "LLVMRuntimeDyld",
    "LLVMScalarOpts",
    "LLVMSelectionDAG",
    "LLVMSymbolize",
    "LLVMTarget",
    "LLVMTextAPI",
    "LLVMTransformUtils",
    "LLVMVectorize",
    "LLVMX86AsmParser",
    "LLVMX86CodeGen",
    "LLVMX86Desc",
    "LLVMX86Disassembler",
    "LLVMX86Info",
    "LLVMXRay",
    "LLVMipo",
];

fn check_is_espidf() -> bool {
    let is_espidf = env::var("CARGO_FEATURE_ESP_IDF").is_ok()
        && env::var("CARGO_CFG_TARGET_OS").unwrap() == "espidf";

    if is_espidf
        && (env::var("WAMR_BUILD_PLATFORM").is_ok()
            || env::var("WAMR_SHARED_PLATFORM_CONFIG").is_ok())
    {
        panic!("ESP-IDF build cannot use custom platform build (WAMR_BUILD_PLATFORM) or shared platform config (WAMR_SHARED_PLATFORM_CONFIG)");
    }

    is_espidf
}

fn get_feature_flags() -> (String, String, String, String, String, String) {
    let enable_custom_section = if cfg!(feature = "custom-section") {
        "1"
    } else {
        "0"
    };
    let enable_dump_call_stack = if cfg!(feature = "dump-call-stack") {
        "1"
    } else {
        "0"
    };
    let enable_llvm_jit = if cfg!(feature = "llvmjit") { "1" } else { "0" };
    let enable_multi_module = if cfg!(feature = "multi-module") {
        "1"
    } else {
        "0"
    };
    let enable_name_section = if cfg!(feature = "name-section") {
        "1"
    } else {
        "0"
    };
    let disable_hw_bound_check = if cfg!(feature = "hw-bound-check") {
        "0"
    } else {
        "1"
    };

    (
        enable_custom_section.to_string(),
        enable_dump_call_stack.to_string(),
        enable_llvm_jit.to_string(),
        enable_multi_module.to_string(),
        enable_name_section.to_string(),
        disable_hw_bound_check.to_string(),
    )
}

fn link_llvm_libraries(llvm_cfg_path: &String, enable_llvm_jit: &String) {
    if enable_llvm_jit == "0" {
        return;
    }

    let llvm_cfg_path = PathBuf::from(llvm_cfg_path);
    assert!(llvm_cfg_path.exists());

    let llvm_lib_path = llvm_cfg_path.join("../../../lib").canonicalize().unwrap();
    assert!(llvm_lib_path.exists());

    println!("cargo:rustc-link-lib=dylib=dl");
    println!("cargo:rustc-link-lib=dylib=m");
    println!("cargo:rustc-link-lib=dylib=rt");
    println!("cargo:rustc-link-lib=dylib=stdc++");
    println!("cargo:rustc-link-lib=dylib=z");
    println!("cargo:libdir={}", llvm_lib_path.display());
    println!("cargo:rustc-link-search=native={}", llvm_lib_path.display());

    for &llvm_lib in LLVM_LIBRARIES {
        println!("cargo:rustc-link-lib=static={}", llvm_lib);
    }
}

fn setup_config(
    wamr_root: &PathBuf,
    feature_flags: (String, String, String, String, String, String),
) -> Config {
    let (
        enable_custom_section,
        enable_dump_call_stack,
        enable_llvm_jit,
        enable_multi_module,
        enable_name_section,
        disalbe_hw_bound_check,
    ) = feature_flags;

    let mut cfg = Config::new(wamr_root);
    cfg.define("WAMR_BUILD_AOT", "1")
        .define("WAMR_BUILD_INTERP", "1")
        .define("WAMR_BUILD_FAST_INTERP", "1")
        .define("WAMR_BUILD_JIT", &enable_llvm_jit)
        .define("WAMR_BUILD_BULK_MEMORY", "1")
        .define("WAMR_BUILD_REF_TYPES", "1")
        .define("WAMR_BUILD_SIMD", "1")
        .define("WAMR_BUILD_LIBC_WASI", "1")
        .define("WAMR_BUILD_LIBC_BUILTIN", "0")
        .define("WAMR_DISABLE_HW_BOUND_CHECK", &disalbe_hw_bound_check)
        .define("WAMR_BUILD_MULTI_MODULE", &enable_multi_module)
        .define("WAMR_BUILD_DUMP_CALL_STACK", &enable_dump_call_stack)
        .define("WAMR_BUILD_CUSTOM_NAME_SECTION", &enable_name_section)
        .define("WAMR_BUILD_LOAD_CUSTOM_SECTION", &enable_custom_section);

    // always assume non-empty strings for these environment variables

    if let Ok(platform_name) = env::var("WAMR_BUILD_PLATFORM") {
        cfg.define("WAMR_BUILD_PLATFORM", &platform_name);
    }

    if let Ok(target_name) = env::var("WAMR_BUILD_TARGET") {
        cfg.define("WAMR_BUILD_TARGET", &target_name);
    }

    if let Ok(platform_config) = env::var("WAMR_SHARED_PLATFORM_CONFIG") {
        cfg.define("SHARED_PLATFORM_CONFIG", &platform_config);
    }

    if let Ok(llvm_cfg_path) = env::var("LLVM_LIB_CFG_PATH") {
        link_llvm_libraries(&llvm_cfg_path, &enable_llvm_jit);
        cfg.define("LLVM_DIR", &llvm_cfg_path);
    }

    // STDIN/STDOUT/STDERR redirect
    if let Some(bh_vprintf) = host_output_function() {
        cfg.define("WAMR_BH_VPRINTF", &bh_vprintf);
    }

    cfg
}

fn build_wamr_libraries(wamr_root: &PathBuf) {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let vmbuild_path = out_dir.join("vmbuild");

    let feature_flags = get_feature_flags();
    let mut cfg = setup_config(wamr_root, feature_flags);
    let dst = cfg.out_dir(vmbuild_path).build_target("vmlib").build();

    println!("cargo:rustc-link-search=native={}/build", dst.display());
    println!("cargo:rustc-link-lib=static=iwasm");
}

fn build_wamrc(wamr_root: &Path) {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let wamrc_build_path = out_dir.join("wamrcbuild");

    let wamr_compiler_path = wamr_root.join("wamr-compiler");
    assert!(wamr_compiler_path.exists());

    Config::new(&wamr_compiler_path)
        .out_dir(wamrc_build_path)
        .define("WAMR_BUILD_WITH_CUSTOM_LLVM", "1")
        .define(
            "LLVM_DIR",
            env::var("LLVM_LIB_CFG_PATH")
                .expect("LLVM_LIB_CFG_PATH isn't specified in config.toml"),
        )
        .build();
}

fn generate_bindings(wamr_root: &Path) {
    let wamr_header = wamr_root.join("core/iwasm/include/wasm_export.h");
    assert!(wamr_header.exists());

    let bindings = bindgen::Builder::default()
        .ctypes_prefix("::core::ffi")
        .use_core()
        .header(wamr_header.into_os_string().into_string().unwrap())
        .derive_default(true)
        .generate()
        .expect("Unable to generate bindings");
    let out_path = PathBuf::from(env::var("OUT_DIR").unwrap());
    bindings
        .write_to_file(out_path.join("bindings.rs"))
        .expect("Couldn't write bindings");
}

fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_ESP_IDF");
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    println!("cargo:rerun-if-env-changed=WAMR_BUILD_PLATFORM");
    println!("cargo:rerun-if-env-changed=WAMR_SHARED_PLATFORM_CONFIG");
    println!("cargo:rerun-if-env-changed=LLVM_LIB_CFG_PATH");
    println!("cargo:rerun-if-env-changed=WAMR_BH_VPRINTF");

    let wamr_root = env::current_dir().unwrap();
    let wamr_root = wamr_root.join("wasm-micro-runtime");
    assert!(wamr_root.exists());

    if cfg!(any(feature = "interpreter", feature = "fast_interpreter")) {
        for name in [
            "WAMR_C_COMPILER",
            "WAMR_ESP_CLANG",
            "WAMR_CPU_FLAGS",
            "WAMR_THIN_LTO",
        ] {
            println!("cargo:rerun-if-env-changed={name}");
        }
        println!("cargo:rerun-if-changed=interpreter");
        println!("cargo:rerun-if-changed=wasm-micro-runtime");
        build_interpreter(&wamr_root, cfg!(feature = "fast_interpreter"));
        return;
    }

    if !check_is_espidf() {
        // because the ESP-IDF build procedure differs from the regular one
        // (build internally by esp-idf-sys),
        build_wamr_libraries(&wamr_root);
        build_wamrc(&wamr_root);
    }

    generate_bindings(&wamr_root);
}

fn build_interpreter(wamr_root: &Path, fast_interpreter: bool) {
    let target = env::var("TARGET").unwrap();
    let architecture = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let operating_system = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let bare_metal = operating_system == "none";
    let cross = env::var("HOST").unwrap() != target;
    let thin_lto = env::var("WAMR_THIN_LTO").as_deref() == Ok("1");
    let mut configuration = Config::new("interpreter");
    configuration
        .define("WAMR_ROOT_DIR", wamr_root)
        .define("CMAKE_TRY_COMPILE_TARGET_TYPE", "STATIC_LIBRARY")
        .define(
            "WAMR_BUILD_DUMP_CALL_STACK",
            feature_flag(cfg!(feature = "dump-call-stack")),
        )
        .define(
            "WAMR_BUILD_CUSTOM_NAME_SECTION",
            feature_flag(cfg!(feature = "name-section")),
        )
        .define(
            "WAMR_BUILD_LOAD_CUSTOM_SECTION",
            feature_flag(cfg!(feature = "custom-section")),
        )
        .define("WAMR_BUILD_LOG", feature_flag(cfg!(feature = "log")))
        .no_default_flags(true);
    // The profile sends the WAMR messages and the call stack dump to a host
    // function only when the `host-output` feature or the environment asks.
    if let Some(sink) = host_output_function() {
        configuration.define("WAMR_BH_VPRINTF", sink);
    }

    let cpu_flags = env::var("WAMR_CPU_FLAGS").unwrap_or_default();
    let compiler = if architecture == "xtensa" && bare_metal {
        env::var("WAMR_ESP_CLANG").expect("set WAMR_ESP_CLANG to Espressif clang")
    } else {
        env::var("WAMR_C_COMPILER").unwrap_or_else(|_| "clang".into())
    };
    let mut compiler_configuration = cc::Build::new();
    compiler_configuration.compiler(&compiler);
    configuration
        .init_c_cfg(compiler_configuration.clone())
        .init_cxx_cfg(compiler_configuration)
        .define("CMAKE_C_COMPILER", &compiler)
        .define("CMAKE_ASM_COMPILER", &compiler);

    match (operating_system.as_str(), architecture.as_str()) {
        ("none", "xtensa") => {
            let cpu = match target.split('-').nth(1) {
                Some(cpu @ ("esp32" | "esp32s3")) => cpu,
                _ => panic!("The interpreter profile does not support {target}"),
            };
            configuration
                .define("WAMR_BUILD_TARGET", "XTENSA")
                .define("WAMR_XTENSA_CPU", cpu);
            if cpu == "esp32" {
                // Clang passes the PSRAM workaround as backend options. Bitcode
                // does not record them, so a link without them drops the fix.
                assert!(
                    !thin_lto,
                    "WAMR_THIN_LTO=1 is not supported on the esp32: ThinLTO can drop the PSRAM cache workaround. Unset WAMR_THIN_LTO"
                );
                // CMake removes quotes and backslashes when it splits the
                // flags, so remove them before the check.
                let unquoted_flags: String = cpu_flags
                    .chars()
                    .filter(|character| !matches!(character, '"' | '\'' | '\\'))
                    .collect();
                assert!(
                    !unquoted_flags.contains("-flto"),
                    "WAMR_CPU_FLAGS must not enable LTO on the esp32: LTO can drop the PSRAM cache workaround"
                );
                configuration.define("WAMR_XTENSA_ESP32", "1");
            }
        }
        ("none", "arm") => {
            let abi = env::var("CARGO_CFG_TARGET_ABI").unwrap_or_default();
            assert!(
                abi == "eabihf" && !cpu_flags.is_empty(),
                "set WAMR_CPU_FLAGS to the target Thumb CPU and hardware floating-point ABI flags"
            );
            configuration.define("WAMR_BUILD_TARGET", "THUMB_VFP");
        }
        ("linux", "x86_64" | "aarch64")
            if !cross
                || matches!(
                    target.as_str(),
                    "x86_64-unknown-linux-gnu" | "aarch64-unknown-linux-gnu"
                ) =>
        {
            if cross {
                // Clang builds for the host unless the target is explicit.
                configuration
                    .define("CMAKE_C_COMPILER_TARGET", &target)
                    .define("CMAKE_ASM_COMPILER_TARGET", &target);
            }
        }
        _ => panic!("The interpreter profile does not support {target}"),
    }

    if bare_metal {
        let clang_target = match architecture.as_str() {
            "xtensa" => "xtensa-esp-unknown-elf",
            _ => &target,
        };
        configuration
            .define("CMAKE_SYSTEM_NAME", "Generic")
            .define("CMAKE_C_COMPILER_TARGET", clang_target)
            .define("CMAKE_ASM_COMPILER_TARGET", clang_target)
            // The firmware may set CFLAGS for a different compiler.
            .define("CMAKE_C_FLAGS", "")
            .define("CMAKE_ASM_FLAGS", "")
            .define("WAMR_BARE_METAL", "1")
            .define("WAMR_CPU_FLAGS", cpu_flags);
    }
    let output = configuration
        .out_dir(
            PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(build_directory_name(&compiler)),
        )
        .define(
            "WAMR_BUILD_FAST_INTERP",
            if fast_interpreter { "1" } else { "0" },
        )
        .define("WAMR_THIN_LTO", if thin_lto { "1" } else { "0" })
        .build_target("wamr_interpreter")
        .build();
    println!("cargo:rustc-link-search=native={}/build", output.display());
    println!("cargo:rustc-link-lib=static=wamr_interpreter");

    if !bare_metal {
        println!("cargo:rustc-link-lib=m");
        println!("cargo:rustc-link-lib=pthread");
    }
}

fn feature_flag(enabled: bool) -> &'static str {
    if enabled {
        "1"
    } else {
        "0"
    }
}

/// The name of the host function that receives the WAMR output: the
/// `WAMR_BH_VPRINTF` environment variable, or `wamr_sdk_vprintf` with the
/// `host-output` feature.
fn host_output_function() -> Option<String> {
    match env::var("WAMR_BH_VPRINTF") {
        Ok(name) if !name.is_empty() => Some(name),
        _ if cfg!(feature = "host-output") => Some("wamr_sdk_vprintf".into()),
        _ => None,
    }
}

/// CMake discards its cache, including the definitions given to it, when the
/// compiler changes. Give each compiler a separate build directory.
fn build_directory_name(compiler: &str) -> String {
    let version = std::process::Command::new(compiler)
        .arg("--version")
        .output()
        .unwrap_or_else(|error| panic!("cannot run the C compiler {compiler}: {error}"));
    let mut identity = DefaultHasher::new();
    compiler.hash(&mut identity);
    version.stdout.hash(&mut identity);
    format!("interpreter-{:016x}", identity.finish())
}
