//! Low-level interface to the allocator-backed interpreter profile.

use core::ffi::{c_char, c_int, c_void};

pub type Module = *mut c_void;
pub type Instance = *mut c_void;
pub type Execution = *mut c_void;
pub type Function = *mut c_void;

/// Every import is a linked function.
pub const IMPORTS_LINKED: u32 = 0;
/// A function import has no matching native symbol.
pub const IMPORTS_UNLINKED: u32 = 1;
/// The module imports a memory, a table or a global.
pub const IMPORTS_UNSUPPORTED: u32 = 2;

#[repr(C)]
pub struct NativeSymbol {
    pub name: *const c_char,
    pub function: unsafe extern "C" fn(Execution, *mut u64),
    pub signature: *const c_char,
    pub attachment: *const c_void,
}

extern "C" {
    pub fn wamr_sdk_initialize() -> bool;
    pub fn wasm_runtime_destroy();
    pub fn wasm_runtime_register_natives_raw(
        module: *const c_char,
        symbols: *mut NativeSymbol,
        count: u32,
    ) -> bool;
    pub fn wasm_runtime_unregister_natives(
        module: *const c_char,
        symbols: *mut NativeSymbol,
    ) -> bool;
    #[cfg(feature = "read_only_binary")]
    pub fn wasm_runtime_prepare_binary(
        source: *mut u8,
        size: u32,
        error: *mut c_char,
        error_size: u32,
    ) -> bool;
    pub fn wasm_runtime_load(
        source: *mut u8,
        size: u32,
        error: *mut c_char,
        error_size: u32,
    ) -> Module;
    pub fn wamr_sdk_check_imports(module: Module) -> u32;
    pub fn wasm_runtime_unload(module: Module);
    pub fn wamr_sdk_memory_has_maximum(module: Module) -> bool;
    pub fn wamr_sdk_memory_initial_bytes(module: Module) -> u64;
    pub fn wamr_sdk_memory_declared_page_bytes(module: Module) -> u32;
    pub fn wamr_sdk_instantiate(
        module: Module,
        data: *mut c_void,
        stack_size: u32,
        maximum_pages: u32,
        error: *mut c_char,
        error_size: u32,
    ) -> Instance;
    pub fn wasm_runtime_deinstantiate(instance: Instance);
    pub fn wasm_runtime_create_exec_env(instance: Instance, stack_size: u32) -> Execution;
    pub fn wasm_runtime_destroy_exec_env(execution: Execution);
    pub fn wasm_runtime_get_module_inst(execution: Execution) -> Instance;
    pub fn wasm_runtime_get_custom_data(instance: Instance) -> *mut c_void;
    pub fn wasm_runtime_get_function_attachment(execution: Execution) -> *const c_void;
    pub fn wasm_runtime_set_native_stack_boundary(execution: Execution, boundary: *mut u8);
    pub fn wamr_sdk_find_command(instance: Instance, name: *const c_char) -> Function;
    pub fn wasm_runtime_call_wasm(
        execution: Execution,
        function: Function,
        count: u32,
        arguments: *mut u32,
    ) -> bool;
    pub fn wasm_runtime_set_instruction_count_limit(execution: Execution, limit: c_int);
    pub fn wasm_runtime_can_resume_wasm(execution: Execution) -> bool;
    pub fn wasm_runtime_resume_wasm(execution: Execution, count: u32, arguments: *mut u32) -> bool;
    pub fn wamr_sdk_set_import_result(execution: Execution, value: u32) -> bool;
    pub fn wasm_runtime_get_exception(instance: Instance) -> *const c_char;
    pub fn wasm_runtime_set_exception(instance: Instance, message: *const c_char);
    pub fn wamr_sdk_memory(instance: Instance, size: *mut u64) -> *mut u8;
}

#[cfg(target_os = "none")]
#[no_mangle]
extern "C" fn wamr_sdk_panic(
    expression: *const c_char,
    file: *const c_char,
    line: core::ffi::c_uint,
) -> ! {
    // The profile passes only null-terminated string literals.
    let expression = unsafe { core::ffi::CStr::from_ptr(expression) };
    let file = unsafe { core::ffi::CStr::from_ptr(file) };
    panic!("WAMR: {expression:?} at {file:?}:{line}");
}

/// The platform functions of the bare-metal profile. WAMR declares them in
/// `platform_api_vmcore.h` and `platform_api_extension.h`. The profile runs all
/// WAMR calls on one native thread, so the locks do nothing.
///
/// `os_malloc`, `os_realloc` and `os_free` are in the allocator of the SDK
/// crate. `os_printf` and `os_vprintf` are in C, because they use `va_list`.
#[cfg(target_os = "none")]
mod platform {
    use core::ffi::c_int;

    extern "C" {
        /// The lowest address of the stack that runs the guest calls. The linker
        /// script of the firmware defines it.
        static _stack_end: u8;
    }

    #[unsafe(no_mangle)]
    extern "C" fn bh_platform_init() -> c_int {
        0
    }

    #[unsafe(no_mangle)]
    extern "C" fn bh_platform_destroy() {}

    #[unsafe(no_mangle)]
    extern "C" fn os_thread_get_stack_boundary() -> *mut u8 {
        (&raw const _stack_end).cast_mut()
    }

    /// `korp_tid` is `int`.
    #[unsafe(no_mangle)]
    extern "C" fn os_self_thread() -> c_int {
        0
    }

    /// `korp_mutex` is `int`.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn os_mutex_init(mutex: *mut c_int) -> c_int {
        // SAFETY: WAMR passes a pointer to a mutex that it owns.
        unsafe { mutex.write(0) };
        0
    }

    #[unsafe(no_mangle)]
    extern "C" fn os_mutex_destroy(_mutex: *mut c_int) -> c_int {
        0
    }

    #[unsafe(no_mangle)]
    extern "C" fn os_mutex_lock(_mutex: *mut c_int) -> c_int {
        0
    }

    #[unsafe(no_mangle)]
    extern "C" fn os_mutex_unlock(_mutex: *mut c_int) -> c_int {
        0
    }

    #[unsafe(no_mangle)]
    extern "C" fn os_time_get_boot_us() -> u64 {
        0
    }
}
