/*
 * Copyright (C) 2023 Liquid Reply GmbH. All rights reserved.
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */

extern crate bindgen;
extern crate cmake;

use cmake::Config;
use std::{env, path::Path, path::PathBuf};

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
    if let Ok(bh_vprintf) = env::var("WAMR_BH_VPRINTF") {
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

    if cfg!(feature = "interpreter") {
        println!("cargo:rerun-if-env-changed=WAMR_C_COMPILER");
        println!("cargo:rerun-if-changed=interpreter");
        println!("cargo:rerun-if-changed=wasm-micro-runtime");
        build_interpreter(&wamr_root);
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

fn build_interpreter(wamr_root: &Path) {
    let target = env::var("TARGET").unwrap();
    let mut configuration = Config::new("interpreter");
    configuration
        .define("WAMR_ROOT_DIR", wamr_root)
        .define("CMAKE_TRY_COMPILE_TARGET_TYPE", "STATIC_LIBRARY")
        .no_default_flags(true);

    let cortex = [
        "-mcpu=cortex-m4",
        "-mthumb",
        "-mfpu=fpv4-sp-d16",
        "-mfloat-abi=hard",
    ];
    let toolchain = match target.as_str() {
        "xtensa-esp32-none-elf" => {
            configuration
                .define("CMAKE_SYSTEM_NAME", "Generic")
                .define("WAMR_BUILD_TARGET", "XTENSA")
                .define("WAMR_BARE_METAL", "1")
                .define("WAMR_XTENSA_ESP32", "1");
            Some((compiler_for("xtensa-esp32-elf-gcc"), &[][..]))
        }
        "thumbv7em-none-eabihf" => {
            configuration
                .define("CMAKE_SYSTEM_NAME", "Generic")
                .define("WAMR_BUILD_TARGET", "THUMB_VFP")
                .define("WAMR_BARE_METAL", "1")
                .define("WAMR_CORTEX_M4F", "1");
            Some((compiler_for("arm-none-eabi-gcc"), &cortex[..]))
        }
        "x86_64-unknown-linux-gnu" | "aarch64-unknown-linux-gnu" => None,
        _ => panic!("The classic interpreter profile does not support {target}"),
    };
    if let Some((compiler, _)) = &toolchain {
        configuration.define("CMAKE_C_COMPILER", compiler);
    }

    let output = configuration.build_target("wamr_interpreter").build();
    println!("cargo:rustc-link-search=native={}/build", output.display());
    println!("cargo:rustc-link-lib=static=wamr_interpreter");

    if let Some((compiler, flags)) = toolchain {
        link_bare_metal_libraries(&compiler, flags, &output, target.starts_with("xtensa"));
    } else {
        println!("cargo:rustc-link-lib=m");
        println!("cargo:rustc-link-lib=pthread");
    }
}

fn compiler_for(default: &str) -> PathBuf {
    cc::Build::new()
        .compiler(env::var("WAMR_C_COMPILER").unwrap_or_else(|_| default.into()))
        .get_compiler()
        .path()
        .to_owned()
}

fn compiler_location(compiler: &Path, flags: &[&str], option: &str) -> PathBuf {
    let output = std::process::Command::new(compiler)
        .args(flags)
        .arg(option)
        .output()
        .expect("run the target C compiler");
    assert!(output.status.success(), "C compiler failed on {option}");
    PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
}

fn link_bare_metal_libraries(compiler: &Path, flags: &[&str], output: &Path, xtensa: bool) {
    let libc = compiler_location(compiler, flags, "-print-file-name=libc.a");
    let math = compiler_location(compiler, flags, "-print-file-name=libm.a");
    assert!(
        libc.is_file() && math.is_file(),
        "the target GCC must provide newlib"
    );
    let archive = output.join("libwamr_c.a");
    std::fs::copy(&libc, &archive).expect("copy the target C library");
    let builtins = compiler_location(compiler, flags, "-print-libgcc-file-name");
    assert!(builtins.is_file(), "the target GCC must provide libgcc");
    let math_archive = output.join("libwamr_math.a");
    let builtins_archive = output.join("libwamr_gcc.a");
    std::fs::copy(&math, &math_archive).expect("copy the target math library");
    std::fs::copy(&builtins, &builtins_archive).expect("copy the target compiler library");
    if xtensa {
        // The firmware supplies the stack protector. Keep the rest of newlib
        // available for loader diagnostics and symbol lookup.
        let archiver = compiler_location(compiler, flags, "-print-prog-name=ar");
        assert!(std::process::Command::new(archiver)
            .arg("d")
            .arg(&archive)
            .arg("libc_a-stack_protector.o")
            .status()
            .expect("run the target archiver")
            .success());

        // The firmware linker places .literal.* next to each object's code.
        // Some newlib and libgcc assembly uses an unsuffixed .literal section.
        let objcopy = compiler_location(compiler, flags, "-print-prog-name=objcopy");
        for library in [&archive, &math_archive, &builtins_archive] {
            assert!(std::process::Command::new(&objcopy)
                .args(["--rename-section", ".literal=.literal.wamr"])
                .arg(library)
                .status()
                .expect("run the target object copier")
                .success());
        }
    }
    println!("cargo:rustc-link-search=native={}", output.display());
    println!("cargo:rustc-link-lib=static=wamr_c");
    println!("cargo:rustc-link-lib=static=wamr_math");
    println!("cargo:rustc-link-lib=static=wamr_gcc");
}
