//! Run a WebAssembly command with the classic interpreter and Rust allocator.

mod allocation;
mod data;
mod host;

use alloc::{borrow::Cow, string::String, vec::Vec};
use core::{ffi::CStr, fmt, marker::PhantomData, num::NonZeroU32, ptr::null_mut};
use data::HostData;
use portable_atomic::{AtomicBool, Ordering};
use wamr_sys::interpreter as raw;

pub use host::{signature, signature_text, Arguments, Caller, HostFunction, HostModule, Parameter};

const ERROR_CAPACITY: u32 = 256;

#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    Initialization,
    Registration,
    SourceSize,
    Load(String),
    /// A function import has no host function with its name and type.
    UnlinkedImport,
    /// The module imports a memory, a table or a global.
    UnsupportedImport,
    Instantiation(String),
    /// The memory declares no maximum, and the host gave none.
    UnboundedMemory,
    /// The host maximum is below the initial size the memory declares.
    MaximumBelowInitialMemory,
    ExecutionEnvironment,
    /// The export is missing or is not a function of type `() -> ()`.
    InvalidCommand,
    /// A call is suspended. Resume it, or drop the instance.
    Suspended,
    /// There is no suspended call to resume.
    NotSuspended,
    /// The call did not suspend in an import that returns an `i32`, so there
    /// is no import result to replace. The budget suspended it, or the import
    /// has no result.
    NoImportResult,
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

/// Serializes the writes to the global state of the interpreter: its user count
/// and its registry of native symbols.
static GLOBAL_LOCKED: AtomicBool = AtomicBool::new(false);

struct GlobalLock;

impl GlobalLock {
    fn acquire() -> Self {
        while GLOBAL_LOCKED.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
        Self
    }
}

impl Drop for GlobalLock {
    fn drop(&mut self) {
        GLOBAL_LOCKED.store(false, Ordering::Release);
    }
}

/// The native symbols of one host module, registered while this value lives.
struct Registration {
    name: &'static CStr,
    symbols: Vec<raw::NativeSymbol>,
}

impl Drop for Registration {
    fn drop(&mut self) {
        // SAFETY: This array is registered under this name, and the owner holds the lock.
        unsafe {
            raw::wasm_runtime_unregister_natives(self.name.as_ptr(), self.symbols.as_mut_ptr())
        };
    }
}

/// A set of host imports for the shared interpreter.
///
/// Several runtimes can be live. The first one initializes the interpreter and
/// the last one destroys it. A runtime links its modules to its own imports
/// only, so two runtimes can give one import name different functions and data
/// types.
///
/// Each instance has its own memory, host data, budget and suspended call.
/// Instances can be suspended at the same time and resumed in any order.
///
/// A runtime, its modules and its instances stay on the thread that created
/// them. [`Runtime::new`], [`Runtime::load`], `prepare_binary`, `load_read_only`
/// and the drop of a runtime take a spin lock. No guest code and no host import runs under it. Do not use these
/// operations in a context that can preempt another user of them on the same
/// core, such as an interrupt handler.
pub struct Runtime<T: 'static> {
    imports: &'static [HostModule<T>],
    marker: PhantomData<*mut T>,
}

impl<T> Runtime<T> {
    pub fn new(imports: &'static [HostModule<T>]) -> Result<Self, Error> {
        let _lock = GlobalLock::acquire();
        // SAFETY: The lock serializes this with destruction. The interpreter counts its users.
        if !unsafe { raw::wamr_sdk_initialize() } {
            return Err(Error::Initialization);
        }
        Ok(Self {
            imports,
            marker: PhantomData,
        })
    }

    /// Registers the imports. The caller must hold the lock until the result drops.
    fn register(&self) -> Result<Vec<Registration>, Error> {
        let mut registrations = Vec::with_capacity(self.imports.len());
        for module in self.imports {
            let mut symbols: Vec<_> = module.functions.iter().map(HostFunction::symbol).collect();
            if symbols.is_empty() {
                continue;
            }
            let count = u32::try_from(symbols.len()).map_err(|_| Error::Registration)?;
            // SAFETY: WAMR may sort this array. The registration keeps it until it
            // unregisters it. The module name and the signatures are static.
            if !unsafe {
                raw::wasm_runtime_register_natives_raw(
                    module.name.as_ptr(),
                    symbols.as_mut_ptr(),
                    count,
                )
            } {
                return Err(Error::Registration);
            }
            registrations.push(Registration {
                name: module.name,
                symbols,
            });
        }
        Ok(registrations)
    }

    pub fn load(&self, source: Vec<u8>) -> Result<Module<'_, T>, Error> {
        #[cfg(feature = "read_only_binary")]
        let source = {
            let mut bytes = source;
            self.prepare_binary(&mut bytes)?;
            bytes
        };
        self.load_source(Cow::Owned(source))
    }

    /// Validate a standard binary and encode wide operands in place.
    /// Discard the buffer on error. Keep the resulting bytes separate
    /// from standard WebAssembly files and identify the runtime format.
    #[cfg(feature = "read_only_binary")]
    pub fn prepare_binary(&self, source: &mut [u8]) -> Result<(), Error> {
        let size = u32::try_from(source.len()).map_err(|_| Error::SourceSize)?;
        let mut error = [0; ERROR_CAPACITY as usize];
        let _lock = GlobalLock::acquire();
        // SAFETY: Preparation borrows the entire writable buffer for this
        // call only. The runtime is live and no import can run.
        if unsafe {
            raw::wasm_runtime_prepare_binary(
                source.as_mut_ptr(),
                size,
                error.as_mut_ptr(),
                ERROR_CAPACITY,
            )
        } {
            Ok(())
        } else {
            Err(Error::Load(error_message(&error)))
        }
    }

    /// Borrow the output of [`Self::prepare_binary`] until unload.
    /// Loading validates the prepared bytes again.
    /// The classic interpreter keeps references to code and data segments.
    #[cfg(feature = "read_only_binary")]
    pub fn load_read_only<'a>(&'a self, source: &'a [u8]) -> Result<Module<'a, T>, Error> {
        self.load_source(Cow::Borrowed(source))
    }

    fn load_source<'a>(&'a self, source: Cow<'a, [u8]>) -> Result<Module<'a, T>, Error> {
        let size = u32::try_from(source.len()).map_err(|_| Error::SourceSize)?;
        #[cfg(not(feature = "read_only_binary"))]
        let mut source = source;
        #[cfg(not(feature = "read_only_binary"))]
        let bytes = source.to_mut().as_mut_ptr();
        #[cfg(feature = "read_only_binary")]
        let bytes = source.as_ptr().cast_mut();
        let mut error = [0; ERROR_CAPACITY as usize];
        let module = {
            // The interpreter links the imports while it loads. The symbols of this
            // runtime are the only ones registered during that time.
            let _lock = GlobalLock::acquire();
            let _registrations = self.register()?;
            // SAFETY: The module keeps the source until unload. A borrowed
            // source requires the read-only loader. Its C signature still
            // takes a mutable pointer, but it never writes through it.
            unsafe { raw::wasm_runtime_load(bytes, size, error.as_mut_ptr(), ERROR_CAPACITY) }
        };
        if module.is_null() {
            return Err(Error::Load(error_message(&error)));
        }
        let loaded = Module {
            module,
            _source: source,
            _runtime: self,
        };
        // SAFETY: The loaded module is live.
        match unsafe { raw::wamr_sdk_check_imports(module) } {
            raw::IMPORTS_LINKED => Ok(loaded),
            raw::IMPORTS_UNSUPPORTED => Err(Error::UnsupportedImport),
            _ => Err(Error::UnlinkedImport),
        }
    }
}

impl<T> Drop for Runtime<T> {
    fn drop(&mut self) {
        let _lock = GlobalLock::acquire();
        // SAFETY: The modules and instances of this runtime borrow it and have dropped.
        // The interpreter destroys its state when the last user leaves.
        unsafe { raw::wasm_runtime_destroy() };
    }
}

pub struct Module<'runtime, T: 'static> {
    module: raw::Module,
    _source: Cow<'runtime, [u8]>,
    _runtime: &'runtime Runtime<T>,
}

impl<'runtime, T> Module<'runtime, T> {
    /// Set the maximum in guest pages. Pass zero to use the module's maximum.
    ///
    /// The instance reserves its whole maximum. A zero maximum therefore returns
    /// [`Error::UnboundedMemory`] if the memory of the module declares none.
    /// A nonzero maximum below the initial size of the memory returns
    /// [`Error::MaximumBelowInitialMemory`]: the runtime would otherwise raise
    /// the maximum to the initial size. The unit is the page size of the
    /// memory, so one byte for a memory with `(pagesize 1)`.
    pub fn instantiate(
        &self,
        data: T,
        stack_size: NonZeroU32,
        maximum_pages: u32,
    ) -> Result<Instance<'_, 'runtime, T>, Error> {
        // SAFETY: The module is live.
        if maximum_pages == 0 && !unsafe { raw::wamr_sdk_memory_has_maximum(self.module) } {
            return Err(Error::UnboundedMemory);
        }
        if maximum_pages != 0 {
            // SAFETY: The module is live.
            let (initial, page) = unsafe {
                (
                    raw::wamr_sdk_memory_initial_bytes(self.module),
                    raw::wamr_sdk_memory_declared_page_bytes(self.module),
                )
            };
            if u64::from(maximum_pages) * u64::from(page) < initial {
                return Err(Error::MaximumBelowInitialMemory);
            }
        }
        let data = HostData::new(data);
        let mut error = [0; ERROR_CAPACITY as usize];
        // SAFETY: The data stays at this address until after deinstantiation.
        let instance = unsafe {
            raw::wamr_sdk_instantiate(
                self.module,
                data.pointer(),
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
    data: HostData<T>,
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
        self.data.get()
    }

    pub fn data_mut(&mut self) -> &mut T {
        self.data.get_mut()
    }

    pub fn data_and_memory(&mut self) -> Option<(&mut T, &mut [u8])> {
        // SAFETY: The instance is exclusively borrowed and guest code is not running.
        let memory = unsafe { host::memory(self.instance) }?;
        Some((self.data.get_mut(), memory))
    }

    /// Sets the boundary of the native stack that the next calls and resumes
    /// of this instance may use. A null pointer restores the default.
    ///
    /// The interpreter compares the native stack with this address when it
    /// enters the guest and before each host import. A deeper stack traps with
    /// a native stack overflow. The default is the boundary of the platform:
    /// the stack of the current thread on Linux, and the `_stack_end` symbol on
    /// bare-metal targets. A host that runs guests on other stacks, such as
    /// task stacks, must set the boundary of the stack that runs them.
    ///
    /// The interpreter adds no margin to this address. Include room for the
    /// interpreter and for the deepest host import.
    ///
    /// A start function runs during [`Module::instantiate`], with the default.
    ///
    /// # Safety
    ///
    /// Unless it is null, the boundary must belong to the stack that runs each
    /// following call and resume. The interpreter assumes that this stack grows
    /// toward lower addresses, as on every target that this profile supports.
    /// It traps when a native local lies at a lower address than the boundary.
    /// The end of the stack is its lowest usable address. The boundary must lie
    /// above that end, by at least the stack that the interpreter and the
    /// deepest host import use after the check. A boundary that is closer to
    /// the end lets the stack overflow undetected.
    pub unsafe fn set_native_stack_boundary(&mut self, boundary: *const u8) {
        // SAFETY: The environment is live. The interpreter only compares the address.
        unsafe { raw::wasm_runtime_set_native_stack_boundary(self.execution, boundary.cast_mut()) };
    }

    /// Calls an exported function with type `() -> ()`.
    ///
    /// Returns [`Error::Suspended`] and keeps the suspended call if there is one.
    pub fn call(&mut self, name: &CStr, budget: NonZeroU32) -> Result<Call, Error> {
        if self.suspended {
            return Err(Error::Suspended);
        }
        // SAFETY: The function is used only with this instance.
        let function = unsafe { raw::wamr_sdk_find_command(self.instance, name.as_ptr()) };
        if function.is_null() {
            return Err(Error::InvalidCommand);
        }
        self.set_budget(budget);
        *self.data.import_suspended() = false;
        // SAFETY: The command has no parameters or results.
        let success =
            unsafe { raw::wasm_runtime_call_wasm(self.execution, function, 0, null_mut()) };
        self.finish_call(success)
    }

    /// Continues the suspended call.
    pub fn resume(&mut self, budget: NonZeroU32) -> Result<Call, Error> {
        if !self.suspended {
            return Err(Error::NotSuspended);
        }
        self.set_budget(budget);
        *self.data.import_suspended() = false;
        // SAFETY: The environment suspended a command with no parameters or results.
        let success = unsafe { raw::wasm_runtime_resume_wasm(self.execution, 0, null_mut()) };
        self.finish_call(success)
    }

    /// Replaces the result of the import that suspended the call, then
    /// continues the call.
    ///
    /// Use it when an import suspends before its result is known: the import
    /// returns a placeholder, and the host gives the real result here.
    ///
    /// Returns [`Error::NoImportResult`] and keeps the suspended call unless
    /// [`Caller::suspend`] suspended it in an import that returns an `i32`.
    /// After a suspension by the budget, the top of the operand stack is a
    /// guest value, not an import result.
    pub fn resume_with_result(&mut self, result: i32, budget: NonZeroU32) -> Result<Call, Error> {
        if !self.suspended {
            return Err(Error::NotSuspended);
        }
        if !*self.data.import_suspended() {
            return Err(Error::NoImportResult);
        }
        // SAFETY: The environment is live and suspended. The flag shows that
        // an import with one i32 result asked for the suspension, so the
        // interpreter stopped before the instruction after the call, with the
        // result in the suspended frame.
        if !unsafe { raw::wamr_sdk_set_import_result(self.execution, result as u32) } {
            return Err(Error::NoImportResult);
        }
        self.resume(budget)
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
            if !self.suspended {
                // An import can suspend as the last action of the call, such
                // as a tail call from the command. The call then ends.
                *self.data.import_suspended() = false;
            }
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
        // The data field drops after this.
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
mod tests;
