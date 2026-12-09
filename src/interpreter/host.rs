use alloc::{ffi::CString, vec::Vec};
use core::{ffi::CStr, ptr::NonNull, slice};
use wamr_sys::interpreter as raw;

// A native argument is a 64-bit slot. The interpreter writes a 32-bit argument
// at the start of its slot, which holds the low bits only on little-endian.
#[cfg(target_endian = "big")]
compile_error!("the interpreter profile supports little-endian targets only");

#[derive(Clone, Copy)]
pub enum Parameter {
    I32,
    I64,
}

/// Scalar parameters of a native import, in guest order.
pub struct Arguments<'call> {
    types: &'static [Parameter],
    values: &'call [u64],
}

impl Arguments<'_> {
    pub fn i32(&self, index: usize) -> Option<i32> {
        match self.types.get(index)? {
            Parameter::I32 => Some(self.values[index] as i32),
            Parameter::I64 => None,
        }
    }

    pub fn i64(&self, index: usize) -> Option<i64> {
        match self.types.get(index)? {
            Parameter::I64 => Some(self.values[index] as i64),
            Parameter::I32 => None,
        }
    }
}

pub struct Caller<'call, T> {
    execution: raw::Execution,
    instance: raw::Instance,
    data: &'call mut T,
}

impl<T> Caller<'_, T> {
    pub fn data(&self) -> &T {
        self.data
    }

    pub fn data_mut(&mut self) -> &mut T {
        self.data
    }

    /// The current memory extent. Use slice methods to check guest offsets.
    pub fn data_and_memory(&mut self) -> Option<(&mut T, &mut [u8])> {
        // SAFETY: The import has the unique borrow, and guest execution is paused.
        let memory = unsafe { memory(self.instance) }?;
        Some((self.data, memory))
    }

    /// Stop the interpreter before the next instruction, after this import returns.
    pub fn suspend(&mut self) {
        // SAFETY: The interpreter is executing this import on this environment.
        unsafe { raw::wasm_runtime_set_instruction_count_limit(self.execution, 0) };
    }

    /// End the current call with the given trap message.
    pub fn trap(&mut self, message: &CStr) {
        // SAFETY: WAMR copies the message before returning.
        unsafe { raw::wasm_runtime_set_exception(self.instance, message.as_ptr()) };
    }
}

pub struct HostModule<T: 'static> {
    pub name: &'static CStr,
    pub functions: &'static [HostFunction<T>],
}

type Callback<T> = fn(Caller<'_, T>, Arguments<'_>) -> i32;

pub struct HostFunction<T> {
    name: &'static CStr,
    parameters: &'static [Parameter],
    returns_i32: bool,
    callback: Callback<T>,
}

impl<T> HostFunction<T> {
    /// Declare an import with scalar integer parameters and an optional i32 result.
    /// The callback result is ignored when the import has no result.
    ///
    /// A panic in the callback does not unwind into the interpreter: it aborts,
    /// because the callback runs behind an `extern "C"` function. Use
    /// [`Caller::trap`] to end the guest call.
    pub const fn new(
        name: &'static CStr,
        parameters: &'static [Parameter],
        returns_i32: bool,
        callback: Callback<T>,
    ) -> Self {
        Self {
            name,
            parameters,
            returns_i32,
            callback,
        }
    }

    pub(super) fn signature(&self) -> CString {
        let mut signature = Vec::with_capacity(self.parameters.len() + 3);
        signature.push(b'(');
        signature.extend(self.parameters.iter().map(|parameter| match parameter {
            Parameter::I32 => b'i',
            Parameter::I64 => b'I',
        }));
        signature.push(b')');
        if self.returns_i32 {
            signature.push(b'i');
        }
        CString::new(signature).unwrap()
    }

    pub(super) fn symbol(&'static self, signature: &CStr) -> raw::NativeSymbol {
        raw::NativeSymbol {
            name: self.name.as_ptr(),
            function: call::<T>,
            signature: signature.as_ptr(),
            attachment: (self as *const Self).cast(),
        }
    }
}

unsafe extern "C" fn call<T>(execution: raw::Execution, slots: *mut u64) {
    // SAFETY: WAMR calls this thunk with the attachment registered for the exact
    // import signature. A module links only to the symbols of the Runtime<T> that
    // loads it, so the data of its instances is a T. The supported profile permits
    // only synchronous imports and no guest threads or reentry.
    unsafe {
        let attachment = raw::wasm_runtime_get_function_attachment(execution);
        let function = &*attachment.cast::<HostFunction<T>>();
        let instance = raw::wasm_runtime_get_module_inst(execution);
        let data = &mut *raw::wasm_runtime_get_custom_data(instance).cast::<T>();
        let caller = Caller {
            execution,
            instance,
            data,
        };
        let arguments = Arguments {
            types: function.parameters,
            values: slice::from_raw_parts(slots, function.parameters.len()),
        };
        let result = (function.callback)(caller, arguments);
        if function.returns_i32 {
            slots.write(result as u32 as u64);
        }
    }
}

/// The caller must exclusively borrow the instance or its executing import.
pub(super) unsafe fn memory<'memory>(instance: raw::Instance) -> Option<&'memory mut [u8]> {
    let mut size = 0;
    // SAFETY: The caller guarantees that the instance is live and suspended in host code.
    let bytes = unsafe { raw::wamr_sdk_memory(instance, &mut size) };
    let length = usize::try_from(size).ok()?;
    if length > isize::MAX as usize {
        return None;
    }
    let pointer = NonNull::new(bytes)?;
    // SAFETY: WAMR supplies the current extent in its contiguous backing allocation.
    Some(unsafe { slice::from_raw_parts_mut(pointer.as_ptr(), length) })
}
