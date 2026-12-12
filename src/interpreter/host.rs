use super::data::Slot;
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

impl Parameter {
    const fn letter(self) -> u8 {
        match self {
            Self::I32 => b'i',
            Self::I64 => b'I',
        }
    }
}

/// Builds the native signature of an import, such as `(iI)i`, followed by NUL
/// bytes. `N` must be at least `parameters.len() + 4`. Use it in a constant,
/// then give the constant to [`signature_text`]:
///
/// ```ignore
/// const SIGNATURE: [u8; 6] = signature(&[Parameter::I32, Parameter::I64], true);
/// HostFunction::new(c"wait", signature_text(&SIGNATURE), wait)
/// ```
pub const fn signature<const N: usize>(parameters: &[Parameter], returns_i32: bool) -> [u8; N] {
    assert!(
        N >= parameters.len() + 4,
        "the signature array is too small"
    );
    let mut text = [0; N];
    text[0] = b'(';
    let mut index = 0;
    while index < parameters.len() {
        text[index + 1] = parameters[index].letter();
        index += 1;
    }
    text[index + 1] = b')';
    if returns_i32 {
        text[index + 2] = b'i';
    }
    text
}

/// The text of a signature that [`signature`] built.
pub const fn signature_text(signature: &'static [u8]) -> &'static CStr {
    match CStr::from_bytes_until_nul(signature) {
        Ok(text) => text,
        Err(_) => panic!("the signature has no NUL byte"),
    }
}

/// Scalar parameters of a native import, in guest order.
pub struct Arguments<'call> {
    /// The parameter letters of the signature.
    types: &'static [u8],
    values: &'call [u64],
}

impl Arguments<'_> {
    pub fn i32(&self, index: usize) -> Option<i32> {
        match self.types.get(index)? {
            b'i' => Some(self.values[index] as i32),
            _ => None,
        }
    }

    pub fn i64(&self, index: usize) -> Option<i64> {
        match self.types.get(index)? {
            b'I' => Some(self.values[index] as i64),
            _ => None,
        }
    }
}

pub struct Caller<'call, T> {
    execution: raw::Execution,
    instance: raw::Instance,
    data: &'call mut T,
    suspended: &'call mut bool,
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
    ///
    /// If the import returns an `i32`, [`Instance::resume_with_result`](super::Instance::resume_with_result)
    /// can replace its result when the call resumes.
    pub fn suspend(&mut self) {
        // SAFETY: The interpreter is executing this import on this environment.
        unsafe { raw::wasm_runtime_set_instruction_count_limit(self.execution, 0) };
        *self.suspended = true;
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
    /// The native signature, such as `(iI)i`. It stays in read-only data, so
    /// a runtime keeps no copy of it.
    signature: &'static CStr,
    /// The parameter letters of the signature.
    parameters: &'static [u8],
    returns_i32: bool,
    callback: Callback<T>,
}

impl<T> HostFunction<T> {
    /// Declare an import with scalar integer parameters and an optional i32 result.
    /// The callback result is ignored when the import has no result.
    ///
    /// The signature lists the parameters between parentheses, `i` for an
    /// `i32` and `I` for an `i64`, then `i` if the import returns an `i32`.
    /// Write it as a literal, such as `c"(iI)i"`, or build it with
    /// [`signature`]. Another signature fails at compile time in a constant.
    ///
    /// A panic in the callback does not unwind into the interpreter: it aborts,
    /// because the callback runs behind an `extern "C"` function. Use
    /// [`Caller::trap`] to end the guest call.
    pub const fn new(name: &'static CStr, signature: &'static CStr, callback: Callback<T>) -> Self {
        let text = signature.to_bytes();
        assert!(
            !text.is_empty() && text[0] == b'(',
            "the signature must start with '('"
        );
        let mut index = 1;
        while index < text.len() && text[index] != b')' {
            assert!(
                text[index] == b'i' || text[index] == b'I',
                "a parameter must be 'i' or 'I'"
            );
            index += 1;
        }
        assert!(index < text.len(), "the signature has no ')'");
        let (head, _) = text.split_at(index);
        let (_, parameters) = head.split_at(1);
        let returns_i32 = match text.len() - index {
            1 => false,
            2 if text[index + 1] == b'i' => true,
            _ => panic!("the result must be nothing or 'i'"),
        };
        Self {
            name,
            signature,
            parameters,
            returns_i32,
            callback,
        }
    }

    pub(super) fn symbol(&'static self) -> raw::NativeSymbol {
        raw::NativeSymbol {
            name: self.name.as_ptr(),
            function: call::<T>,
            signature: self.signature.as_ptr(),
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
        let slot = &mut *raw::wasm_runtime_get_custom_data(instance).cast::<Slot<T>>();
        let caller = Caller {
            execution,
            instance,
            data: &mut slot.data,
            suspended: &mut slot.import_suspended,
        };
        let arguments = Arguments {
            types: function.parameters,
            values: slice::from_raw_parts(slots, function.parameters.len()),
        };
        let result = (function.callback)(caller, arguments);
        if function.returns_i32 {
            slots.write(result as u32 as u64);
        } else {
            // The interpreter keeps no result to replace.
            slot.import_suspended = false;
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
