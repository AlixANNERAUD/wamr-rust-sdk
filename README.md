# wamr-rust-sdk

## WAMR Rust SDK

### Overview

WAMR Rust SDK provides Rust language bindings for WAMR. It is the wrapper
of [*wasm_export.h*](../../../core/iwasm/include/wasm_export.h) but with Rust style.
It is more convenient to use WAMR in Rust with this crate.

This crate contains API used to interact with Wasm modules. You can compile
modules, instantiate modules, call their export functions, etc.
Plus, as an embedded of Wasm, you can provide Wasm module functionality by
creating host-defined functions.

WAMR Rust SDK includes a [*wamr-sys*](../crates/wamr-sys) crate. It will search for
the WAMR runtime source in the path *../..*. And then uses `rust-bindgen` durning
the build process to make a .so.

This crate has similar concepts to the
[WebAssembly specification](https://webassembly.github.io/spec/core/).

#### Core concepts

- *Runtime*. It is the environment that hosts all the wasm modules. Each process has one runtime instance.
- *Module*. It is the compiled .wasm or .aot. It can be loaded into runtime and instantiated into instance.
- *Instance*. It is the running instance of a module. It can be used to call export functions.
- *Function*. It is the exported function.

#### WASI concepts

- *WASIArgs*. It is used to configure the WASI environment.
  - *pre-open*. All files and directories in the list will be opened before the .wasm or .aot loaded.
  - *allowed address*. All ip addresses in the *allowed address* list will be allowed to connect with a socket.
  - *allowed DNS*.

#### WAMR private concepts

- *loading linking* instead of *instantiation linking*. *instantiation linking* is
used in Wasm JS API and Wasm C API. It means that every instance has its own, maybe
variant, imports. But *loading linking* means that all instances share the same *imports*.

- *RuntimeArg*. Control runtime behavior.
  - *running mode*.
  - *allocator*.

- *NativeFunction*.

- *WasmValues*.

### Examples

#### Example: to run a wasm32-wasip1 .wasm

*wasm32-wasip1* is a most common target for Wasm. It means that the .wasm is compiled with
`cargo build --target wasm32-wasip1` or `wasi-sdk/bin/clang --target wasm32-wasip1`.

Say there is a gcd_wasm32_wasi.wasm which includes a function named *gcd*. It returns the GCD
of two parameters.

The rust code to call the function would be:

```rust
use wamr_rust_sdk::{
    runtime::Runtime, module::Module, instance::Instance, function::Function,
    value::WasmValue, RuntimeError
};
use std::path::PathBuf;

fn main() -> Result<(), RuntimeError> {
    let runtime = Runtime::new()?;

    let mut d = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    d.push("resources/test");
    d.push("gcd_wasm32_wasi.wasm");

    let module = Module::from_file(&runtime, d.as_path())?;

    let instance = Instance::new(&runtime, &module, 1024 * 64)?;

    let function = Function::find_export_func(&instance, "gcd")?;

    let params: Vec<WasmValue> = vec![WasmValue::I32(9), WasmValue::I32(27)];
    let result = function.call(&instance, &params)?;
    assert_eq!(result, WasmValue::I32(9));

    Ok(())
}
```

#### Example: more configuration for runtime

With more configuration, runtime is capable to run .wasm with variant features, like

- Wasm without WASI requirement. Usually, it means that the .wasm is compiled with `-nostdlib`
  or `--target wasm32-unknown-unknown`
- Configure runtime.
- Provides host-defined functions to meet import requirements.

Say there is an add_extra_wasm32_wasi.wasm. Its exported function, `add()`,
requires an imported function, `extra()`, during the execution. The `add()`
adds two parameters and the result of `extra()` . It is like `a + b + extra()`.

The rust code to call the *add* function is like this:

```rust
use wamr_rust_sdk::{
    runtime::Runtime, module::Module, instance::Instance, function::Function,
    value::WasmValue, RuntimeError
};
use std::path::PathBuf;
use std::ffi::c_void;

extern "C" fn extra() -> i32 {
    100
}

fn main() -> Result<(), RuntimeError> {
    let runtime = Runtime::builder()
        .use_system_allocator()
        .register_host_function("extra", extra as *mut c_void)
        .build()?;

    let mut d = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    d.push("resources/test");
    d.push("add_extra_wasm32_wasi.wasm");
    let module = Module::from_file(&runtime, d.as_path())?;

    let instance = Instance::new(&runtime, &module, 1024 * 64)?;

    let function = Function::find_export_func(&instance, "add")?;

    let params: Vec<WasmValue> = vec![WasmValue::I32(9), WasmValue::I32(27)];
    let result = function.call(&instance, &params)?;
    assert_eq!(result, WasmValue::I32(136));

    Ok(())
}
```

### Build Instructions

#### Building `wamr-sys` and `wamr-rust-sdk`

To build the `wamr-sys` and `wamr-rust-sdk` crates, follow these steps:

1. Ensure you have the Rust toolchain installed.
2. Clone the repository:

   ```sh
   git clone https://github.com/bytecodealliance/wamr-rust-sdk.git
   cd wamr-rust-sdk
   ```

3. Build the `wamr-sys` crate:

   ```sh
   cargo build -p wamr-sys
   ```

4. Build the `wamr-rust-sdk` crate:

   ```sh
   cargo build
   ```

#### Preparing a Development and Building Environment

##### For non-espidf targets

1. Prepare the Rust toolchain

2. If targeting a non-linux platform, set `WAMR_BUILD_TARGET` and `WAMR_BUILD_PLATFORM` in the `.cargo/config.toml`:

   ```toml
   [env]
   WAMR_BUILD_PLATFORM = "OS name"
   WAMR_BUILD_TARGET = "CPU architecture"
   ```

3. If targeting a platform not supplied by WAMR, refer to the [WAMR porting guide](https://github.com/bytecodealliance/wasm-micro-runtime/blob/main/doc/port_wamr.md#wamr-porting-guide) and set `WAMR_BUILD_TARGET`, `WAMR_BUILD_PLATFORM` and `WAMR_SHARED_PLATFORM_CONFIG` in the `.cargo/config.toml` properly.

##### For espidf targets

1. Get the latest information from [The Rust on ESP Book](https://docs.esp-rs.org/book/writing-your-own-application/index.html).
2. Please make sure you have installed all [prerequisites](https://github.com/esp-rs/esp-idf-template?tab=readme-ov-file#prerequisites) first!
3. Generate projects from templates following the instructions in [The Rust on ESP Book](https://docs.esp-rs.org/book/writing-your-own-application/generate-project/index.html).

   ``` sh
   $ cargo generate esp-rs/esp-idf-template cargo
   # follow prompts from the command
   ```

4. Add the following configuration to your project's `Cargo.toml`:

   ```toml
   wamr-rust-sdk = { git = "https://github.com/bytecodealliance/wamr-rust-sdk", features = ["esp-idf"] }


#### BKMs

- [Rust on ESP-IDF "Hello, World" template](https://github.com/esp-rs/esp-idf-template?tab=readme-ov-file#rust-on-esp-idf-hello-world-template) is a good example
- Ensure that `LIBCLANG_PATH` is correctly set (something like: */home/<user>/.rustup/toolchains/esp/xtensa-esp32-elf-clang/esp-<version>/esp-clang/lib*, if on a Mac). If not, there might be something wrong with your espup installation.

## Classic interpreter profile

Enable `interpreter` to build the classic interpreter and use
`wamr_rust_sdk::interpreter` with `alloc`. This profile disables the fast
interpreter, ahead-of-time compilation, SIMD, guest threads and built-in WASI.
It uses software bounds checks and reserves each guest's linear memory limit
in a contiguous allocation. The module retains its source until unload.

The profile uses clang on native x86-64 and AArch64 GNU/Linux and on
bare-metal ESP32, ESP32-S3 and Thumb targets with the hard-float ABI.
A GNU/Linux build can cross between x86-64 and AArch64. It needs the C
headers of the target, for example from the distribution's cross toolchain.
Set `WAMR_C_COMPILER` to an upstream clang executable if `clang` is
unavailable on the path. On Xtensa, set `WAMR_ESP_CLANG` to the Espressif
clang executable. The ESP32 build uses the PSRAM cache workaround. The build
refuses LTO on the ESP32, through `WAMR_THIN_LTO` or `WAMR_CPU_FLAGS`, because
bitcode does not keep the workaround options.
For Cortex-M4F, set the target CPU and ABI flags explicitly.

```sh
export WAMR_CPU_FLAGS="-mcpu=cortex-m4 -mthumb -mfpu=fpv4-sp-d16 -mfloat-abi=hard"
```

The build compiles the WAMR loader with `-Os` and the rest of the profile
with `-Oz`. The classic interpreter looks up block addresses in the loader at
run time, and clang makes that lookup slow at `-Oz`. The loader at `-Os` costs
536 bytes of flash and saves 25% of the evaluation cycles, compared with the
clang `-Oz` build. The build stays
smaller than the GCC build.

These results come from a Calculator evaluation of `2 + 3 =` in Espressif
QEMU for the ESP32, measured on 9 December 2026. Each build booted three
times with the same cycle count:

| WAMR C build | Evaluation cycles | ELF flash (bytes) |
| --- | ---: | ---: |
| GCC and newlib | 17,207,347 | 237,038 |
| Clang with `-Oz` | 19,119,114 | 235,972 |
| Clang with the loader at `-Os` | 14,415,053 | 236,508 |

These are emulator results. No physical ESP32 measurement exists.

The bare-metal link needs Rust's `compiler_builtins` and the embedding
program's global allocator. The linker must provide `_stack_end` for the
stack that runs guest calls. Assertions call the Rust panic handler.

The bare-metal link also needs a C library that defines these functions:

- `abort`, which must not return;
- `abs`, `strcmp`, `strtok_r`, `bsearch` and `qsort`;
- `snprintf` and `vsnprintf`;
- `memcpy`, `memmove`, `memset`, `memcmp` and `strlen`.

The profile does not contain a copy of them. Xila provides them from `c_support`
in Core (xila-project/core#1219). A firmware without a C library must link a
library that has these names. A hosted build uses the C library of the host.
The math functions have private names (`wamr_sdk_*`) and are in the profile.

`cargo test --workspace --features interpreter` runs the interpreter tests
and a host test of the host output function. The host test compiles the
function with `WAMR_C_COMPILER`, or `clang`, and links the C library of the host.

### Diagnostics

The interpreter profiles forward four features to the WAMR C options. All are
off by default, and the default build is unchanged.

| Feature | WAMR option |
| --- | --- |
| `dump-call-stack` | `WASM_ENABLE_DUMP_CALL_STACK`: WAMR dumps the guest call stack when a guest traps. A suspension at the instruction limit does not dump it |
| `name-section` | `WASM_ENABLE_CUSTOM_NAME_SECTION`: the call stack shows function names. It does not enable `WASM_ENABLE_LOAD_CUSTOM_SECTION` |
| `log` | `WASM_ENABLE_LOG`: WAMR emits its log messages |
| `host-output` | `BH_VPRINTF`: WAMR sends its messages and the call stack dump to the host |

Without `host-output`, the profile discards the output of WAMR. With it, the
profile defines the C function `wamr_sdk_vprintf`, which WAMR calls for every
message and for the call stack dump. The function formats the C format string
with `vsnprintf` of the C library into a 256-byte buffer on
the stack and truncates longer text. Then it calls this function, which the
embedding program must define:

```rust
#[no_mangle]
unsafe extern "C" fn wamr_sdk_write(text: *const c_char, length: usize)
```

The text is not NUL terminated. WAMR calls the function several times for one
message, for example once for the text and once for its newline, so the text can
be empty or end with a newline. No `va_list` crosses the language boundary: the
C compiler and the Rust compiler pass a `va_list` differently on Xtensa.

The messages of the interpreter profile use the conversions `%d`, `%u`, `%x`,
`%X`, `%c`, `%s` and `%p`, the length modifiers `l`, `ll` and `z`, and a width.
The `vsnprintf` of the firmware must support them. The profiling helper
`bh_print_time` (`%-48s`) needs a left alignment flag, but the interpreter does
not call it.

WAMR starts with the log level warning (`BH_LOG_LEVEL_WARNING`). The embedding
program changes it with `bh_log_set_verbose_level`.

## Fast interpreter profile

Enable `fast_interpreter` to build WAMR's fast interpreter and use
`wamr_rust_sdk::interpreter` with `alloc`. The fast interpreter translates each
module into an internal instruction representation in memory before execution.
It supports instruction metering, suspended calls and resume, custom page
sizes, fixed linear memory and `return_call`. It uses more memory and takes
longer to load than the classic interpreter.

The fast profile includes the interpreter feature and selects the fast
implementation. The default build does not enable either interpreter profile.

```sh
cargo test --workspace --features fast_interpreter
```

For cross-language ThinLTO, set `WAMR_THIN_LTO=1`, enable
`-Clinker-plugin-lto` for Rust and select a linker that supports the target
and the LLVM bitcode produced by both compilers. The build refuses
`WAMR_THIN_LTO=1` on the classic ESP32. Clang passes the PSRAM cache
workaround as backend options that the bitcode does not record, so
ThinLTO can drop the workaround without an error.

Declare your native imports in static `HostModule<T>` tables and create a
`Runtime<T>` for them. Several runtimes, modules and instances can be live. A
runtime links its modules to its own imports only. Imports receive an exclusive
`Caller<T>` and scalar arguments. `Caller::data_and_memory` borrows the
instance's host data and the current linear memory together. Use bounds-checked
slice operations to read and write guest ranges. A panic in an import aborts,
because it cannot unwind into the interpreter.

A runtime, its modules and its instances stay on the thread that created them.
`Runtime::new`, `Runtime::load` and the drop of a runtime take a spin lock. Do
not use them in a context that can preempt another user of them on the same
core.

A memory needs a maximum: declared by the module, or given to
`Module::instantiate`. Only functions can be imported. The profile supports
little-endian targets and requires Rust 1.97.

`Instance::call` runs an exported command with a nonzero instruction budget.
After `Call::Suspended`, use `Instance::resume` to continue the same
invocation. A host import can request suspension with `Caller::suspend`.
The import returns before suspension and the interpreter preserves its
return value. Each instance has its own suspended call, so a host can suspend
several instances and resume them in any order. `Instance::call` returns an
error while a call is suspended. Drop the instance to cancel a suspended call.

A host that runs guests on its own stacks, such as task stacks, must call
`Instance::set_native_stack_boundary` before it calls or resumes them. Start
functions run during instantiation, without a budget and with the default
stack boundary.

### Read a module from immutable memory

Enable `read_only_binary` for the classic interpreter. Call
`Runtime::prepare_binary` on a writable standard binary. Discard the
buffer on error. Store the result with a runtime format identifier.
Preparation changes only wide untyped `drop` and `select` opcodes.

Pass the prepared slice to `Runtime::load_read_only`. The loader checks
the widths again and borrows the slice until unload. `Runtime::load`
takes ownership of a standard binary and prepares it before loading. The option is off by default and excludes `fast_interpreter`.
