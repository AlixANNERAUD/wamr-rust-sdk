//! Run a WebAssembly command with the classic interpreter and Rust allocator.

mod allocation;
mod host;

use alloc::{boxed::Box, ffi::CString, string::String, vec::Vec};
use core::{ffi::CStr, fmt, marker::PhantomData, num::NonZeroU32, ptr::null_mut};
use portable_atomic::{AtomicBool, Ordering};
use wamr_sys::interpreter as raw;

pub use host::{Arguments, Caller, HostFunction, HostModule, Parameter};

static IN_USE: AtomicBool = AtomicBool::new(false);
const ERROR_CAPACITY: u32 = 256;

#[derive(Debug)]
pub enum Error {
    Busy,
    Initialization,
    Registration,
    SourceSize,
    Load(String),
    UnlinkedImport,
    Instantiation(String),
    ExecutionEnvironment,
    InvalidCommand,
    Trap(String),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(message) | Self::Instantiation(message) | Self::Trap(message) => {
                formatter.write_str(message)
            }
            error => write!(formatter, "{error:?}"),
        }
    }
}

impl core::error::Error for Error {}

/// Owns the interpreter and its native symbols. Only one runtime can be live.
///
/// The runtime and its instances stay on the thread that created them.
pub struct Runtime<T: 'static> {
    symbols: Vec<Vec<raw::NativeSymbol>>,
    signatures: Vec<CString>,
    marker: PhantomData<fn(&mut T)>,
}

impl<T> Runtime<T> {
    pub fn new(modules: &'static [HostModule<T>]) -> Result<Self, Error> {
        if IN_USE.swap(true, Ordering::Acquire) {
            return Err(Error::Busy);
        }
        // SAFETY: The exclusive runtime flag covers initialization through destruction.
        if !unsafe { raw::wamr_sdk_initialize() } {
            IN_USE.store(false, Ordering::Release);
            return Err(Error::Initialization);
        }
        let mut runtime = Self {
            symbols: Vec::new(),
            signatures: Vec::new(),
            marker: PhantomData,
        };
        for module in modules {
            let mut symbols = Vec::new();
            for function in module.functions {
                let signature = function.signature();
                symbols.push(function.symbol(&signature));
                runtime.signatures.push(signature);
            }
            if symbols.is_empty() {
                continue;
            }
            let count = u32::try_from(symbols.len()).map_err(|_| Error::Registration)?;
            runtime.symbols.push(symbols);
            let symbols = runtime.symbols.last_mut().unwrap();
            // SAFETY: WAMR may sort this array. The runtime keeps the names, signatures,
            // attachments, and array alive until it destroys the registry.
            if !unsafe {
                raw::wasm_runtime_register_natives_raw(
                    module.name.as_ptr(),
                    symbols.as_mut_ptr(),
                    count,
                )
            } {
                return Err(Error::Registration);
            }
        }
        Ok(runtime)
    }

    pub fn load(&self, mut source: Vec<u8>) -> Result<Module<'_, T>, Error> {
        let size = u32::try_from(source.len()).map_err(|_| Error::SourceSize)?;
        let mut error = [0; ERROR_CAPACITY as usize];
        // SAFETY: The interpreter validates and may edit the source. It keeps references
        // into the source until unload, so the returned module owns the source.
        let module = unsafe {
            raw::wasm_runtime_load(
                source.as_mut_ptr(),
                size,
                error.as_mut_ptr(),
                ERROR_CAPACITY,
            )
        };
        if module.is_null() {
            return Err(Error::Load(error_message(&error)));
        }
        let loaded = Module {
            module,
            _source: source,
            _runtime: self,
        };
        // SAFETY: The loaded module is live and the native registry is unchanged.
        if !unsafe { raw::wamr_sdk_imports_linked(module) } {
            return Err(Error::UnlinkedImport);
        }
        Ok(loaded)
    }
}

impl<T> Drop for Runtime<T> {
    fn drop(&mut self) {
        // SAFETY: All modules and instances borrow the runtime and have already dropped.
        unsafe { raw::wasm_runtime_destroy() };
        IN_USE.store(false, Ordering::Release);
    }
}

pub struct Module<'runtime, T: 'static> {
    module: raw::Module,
    _source: Vec<u8>,
    _runtime: &'runtime Runtime<T>,
}

impl<'runtime, T> Module<'runtime, T> {
    /// Set the maximum in guest pages. Pass zero to use the module's maximum.
    pub fn instantiate(
        &self,
        data: T,
        stack_size: NonZeroU32,
        maximum_pages: u32,
    ) -> Result<Instance<'_, 'runtime, T>, Error> {
        let mut data = Box::new(data);
        let mut error = [0; ERROR_CAPACITY as usize];
        // SAFETY: The boxed data stays at this address until deinstantiation.
        let instance = unsafe {
            raw::wamr_sdk_instantiate(
                self.module,
                (&mut *data as *mut T).cast(),
                stack_size.get(),
                maximum_pages,
                error.as_mut_ptr(),
                ERROR_CAPACITY,
            )
        };
        if instance.is_null() {
            return Err(Error::Instantiation(error_message(&error)));
        }
        // SAFETY: The instance is live and owned here.
        let execution = unsafe { raw::wasm_runtime_create_exec_env(instance, stack_size.get()) };
        if execution.is_null() {
            // SAFETY: There is no execution environment to destroy.
            unsafe { raw::wasm_runtime_deinstantiate(instance) };
            return Err(Error::ExecutionEnvironment);
        }
        Ok(Instance {
            instance,
            execution,
            data,
            suspended: false,
            _module: self,
        })
    }
}

impl<T> Drop for Module<'_, T> {
    fn drop(&mut self) {
        // SAFETY: All instances have dropped and the source and runtime are still live.
        unsafe { raw::wasm_runtime_unload(self.module) };
    }
}

pub struct Instance<'module, 'runtime, T: 'static> {
    instance: raw::Instance,
    execution: raw::Execution,
    data: Box<T>,
    suspended: bool,
    _module: &'module Module<'runtime, T>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Call {
    Complete,
    Suspended,
}

impl<T> Instance<'_, '_, T> {
    pub fn data(&self) -> &T {
        &self.data
    }

    pub fn data_mut(&mut self) -> &mut T {
        &mut self.data
    }

    pub fn data_and_memory(&mut self) -> Option<(&mut T, &mut [u8])> {
        // SAFETY: The instance is exclusively borrowed and guest code is not running.
        let memory = unsafe { host::memory(self.instance) }?;
        Some((&mut self.data, memory))
    }

    /// Calls an exported function with type `() -> ()`.
    pub fn call(&mut self, name: &CStr, budget: NonZeroU32) -> Result<Call, Error> {
        // SAFETY: The function is used only with this instance.
        let function = unsafe { raw::wamr_sdk_find_command(self.instance, name.as_ptr()) };
        if function.is_null() {
            return Err(Error::InvalidCommand);
        }
        self.set_budget(budget);
        // SAFETY: The command has no parameters or results.
        let success =
            unsafe { raw::wasm_runtime_call_wasm(self.execution, function, 0, null_mut()) };
        self.finish_call(success)
    }

    pub fn resume(&mut self, budget: NonZeroU32) -> Result<Call, Error> {
        if !self.suspended {
            return Err(Error::InvalidCommand);
        }
        self.set_budget(budget);
        // SAFETY: The environment suspended a command with no parameters or results.
        let success = unsafe { raw::wasm_runtime_resume_wasm(self.execution, 0, null_mut()) };
        self.finish_call(success)
    }

    fn set_budget(&mut self, budget: NonZeroU32) {
        let budget = i32::try_from(budget.get()).unwrap_or(i32::MAX);
        // SAFETY: The execution environment is live.
        unsafe { raw::wasm_runtime_set_instruction_count_limit(self.execution, budget) };
    }

    fn finish_call(&mut self, success: bool) -> Result<Call, Error> {
        // SAFETY: The instance and environment remain live while we read their status.
        unsafe {
            self.suspended = !success && raw::wasm_runtime_can_resume_wasm(self.execution);
            if success {
                Ok(Call::Complete)
            } else if self.suspended {
                Ok(Call::Suspended)
            } else {
                let message = raw::wasm_runtime_get_exception(self.instance);
                Err(Error::Trap(if message.is_null() {
                    String::from("unknown WebAssembly trap")
                } else {
                    CStr::from_ptr(message).to_string_lossy().into_owned()
                }))
            }
        }
    }
}

impl<T> Drop for Instance<'_, '_, T> {
    fn drop(&mut self) {
        // SAFETY: The execution refers to the instance, which refers to the module and data.
        unsafe {
            raw::wasm_runtime_destroy_exec_env(self.execution);
            raw::wasm_runtime_deinstantiate(self.instance);
        }
    }
}

fn error_message(error: &[core::ffi::c_char]) -> String {
    // SAFETY: A C char occupies one byte. The buffer may contain invalid UTF-8.
    let bytes = unsafe { core::slice::from_raw_parts(error.as_ptr().cast(), error.len()) };
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::num::NonZeroU32;

    #[test]
    fn native_pause_keeps_results_and_fixed_memory_keeps_its_address() {
        static IMPORTS: &[HostModule<u32>] = &[HostModule {
            name: c"host",
            functions: &[HostFunction::new(
                c"wait",
                &[Parameter::I32, Parameter::I64],
                true,
                wait,
            )],
        }];

        fn wait(mut caller: Caller<'_, u32>, arguments: Arguments<'_>) -> i32 {
            assert_eq!(arguments.i32(0), Some(7));
            assert_eq!(arguments.i64(1), Some(9));
            let (calls, memory) = caller.data_and_memory().unwrap();
            assert!(memory.get(65_536).is_none());
            *calls += 1;
            caller.suspend();
            45
        }

        let source = wat::parse_str(
            r#"(module
            (import "host" "wait" (func $wait (param i32 i64) (result i32)))
            (memory 1 4)
            (func (export "_start")
                (i32.store (i32.const 16) (call $wait (i32.const 7) (i64.const 9)))
                (if (i32.ne (memory.grow (i32.const 1)) (i32.const 1)) (then unreachable))
                (if (i32.ne (memory.grow (i32.const 1)) (i32.const -1)) (then unreachable)))
            (func (export "trap") unreachable)
        )"#,
        )
        .unwrap();
        let runtime = Runtime::new(IMPORTS).unwrap();
        assert!(matches!(Runtime::<()>::new(&[]), Err(Error::Busy)));
        let module = runtime.load(source).unwrap();
        let mut instance = module
            .instantiate(0, NonZeroU32::new(12 * 1024).unwrap(), 2)
            .unwrap();
        let address = instance.data_and_memory().unwrap().1.as_ptr();
        let budget = NonZeroU32::new(100).unwrap();
        assert_eq!(instance.call(c"_start", budget).unwrap(), Call::Suspended);
        assert_eq!(*instance.data(), 1);
        assert_eq!(&instance.data_and_memory().unwrap().1[16..20], &[0; 4]);
        assert_eq!(instance.resume(budget).unwrap(), Call::Complete);
        let memory = instance.data_and_memory().unwrap().1;
        assert_eq!(memory.as_ptr(), address);
        assert_eq!(memory.len(), 2 * 65_536);
        assert_eq!(&memory[16..20], &45u32.to_le_bytes());
        assert_eq!(memory[65_536], 0);
        assert!(matches!(
            instance.call(c"trap", budget),
            Err(Error::Trap(_))
        ));

        let source = wat::parse_str(
            r#"(module
            (memory 3 19 (pagesize 1))
            (func (export "_start")
                (if (i32.ne (memory.grow (i32.const 5)) (i32.const 3)) (then unreachable)))
            (func (export "trap") (drop (i32.load8_u (i32.const 8))))
        )"#,
        )
        .unwrap();
        let byte_module = runtime.load(source).unwrap();
        let mut byte_instance = byte_module
            .instantiate(0, NonZeroU32::new(12 * 1024).unwrap(), 9)
            .unwrap();
        let memory = byte_instance.data_and_memory().unwrap().1;
        assert_eq!(memory.len(), 3);
        let address = memory.as_ptr();
        assert_eq!(
            byte_instance.call(c"_start", budget).unwrap(),
            Call::Complete
        );
        let memory = byte_instance.data_and_memory().unwrap().1;
        assert_eq!(memory, &[0; 8]);
        assert_eq!(memory.as_ptr(), address);
        assert!(matches!(
            byte_instance.call(c"trap", budget),
            Err(Error::Trap(_))
        ));
    }
}
