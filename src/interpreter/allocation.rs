use alloc::alloc::{alloc, alloc_zeroed, dealloc, realloc, Layout};
use core::{ffi::c_void, ptr::null_mut};

/// The header before each allocation. Its alignment is the alignment of the
/// allocation: that of C `max_align_t` on the supported targets. `interpreter.c`
/// checks this against the C compiler.
#[cfg_attr(target_pointer_width = "64", repr(C, align(16)))]
#[cfg_attr(not(target_pointer_width = "64"), repr(C, align(8)))]
struct Header {
    capacity: usize,
}

impl Header {
    fn layout(capacity: usize) -> Option<Layout> {
        Layout::from_size_align(
            size_of::<Header>().checked_add(capacity)?,
            align_of::<Header>(),
        )
        .ok()
    }
}

#[no_mangle]
extern "C" fn wamr_sdk_allocate(linear: bool, size: u32) -> *mut c_void {
    let capacity = size as usize;
    let Some(layout) = Header::layout(capacity) else {
        return null_mut();
    };
    // SAFETY: The layout has space for the header and the requested bytes.
    unsafe {
        let pointer = if linear {
            alloc_zeroed(layout)
        } else {
            alloc(layout)
        };
        if pointer.is_null() {
            return null_mut();
        }
        let header = pointer.cast::<Header>();
        header.write(Header { capacity });
        header.add(1).cast()
    }
}

#[no_mangle]
unsafe extern "C" fn wamr_sdk_resize(linear: bool, pointer: *mut c_void, size: u32) -> *mut c_void {
    if pointer.is_null() {
        return wamr_sdk_allocate(linear, size);
    }
    // SAFETY: WAMR passes only live pointers from this allocator.
    let header = unsafe { pointer.cast::<Header>().sub(1) };
    let capacity = size as usize;
    if linear {
        // The engine reserves the limit at instantiation and zeros newly exposed bytes.
        return if capacity <= unsafe { (*header).capacity } {
            pointer
        } else {
            null_mut()
        };
    }
    let Some(layout) = Header::layout(capacity) else {
        return null_mut();
    };
    // SAFETY: The existing header stores the allocation's exact layout.
    unsafe {
        let old_layout = Header::layout((*header).capacity).unwrap();
        let new_pointer = realloc(header.cast(), old_layout, layout.size()).cast::<Header>();
        if new_pointer.is_null() {
            return null_mut();
        }
        new_pointer.write(Header { capacity });
        new_pointer.add(1).cast()
    }
}

#[no_mangle]
unsafe extern "C" fn wamr_sdk_free(pointer: *mut c_void) {
    if !pointer.is_null() {
        // SAFETY: WAMR passes only live pointers from this allocator.
        unsafe {
            let header = pointer.cast::<Header>().sub(1);
            let layout = Header::layout((*header).capacity).unwrap();
            dealloc(header.cast(), layout);
        }
    }
}

/// The platform memory functions of WAMR. The bare-metal profile uses the same
/// allocator for them as for the engine.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
extern "C" fn os_malloc(size: core::ffi::c_uint) -> *mut c_void {
    wamr_sdk_allocate(false, size)
}

/// # Safety
///
/// WAMR passes a null pointer or a live pointer from this allocator.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn os_realloc(pointer: *mut c_void, size: core::ffi::c_uint) -> *mut c_void {
    // SAFETY: The caller keeps the guarantee of this function.
    unsafe { wamr_sdk_resize(false, pointer, size) }
}

/// # Safety
///
/// WAMR passes a null pointer or a live pointer from this allocator.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn os_free(pointer: *mut c_void) {
    // SAFETY: The caller keeps the guarantee of this function.
    unsafe { wamr_sdk_free(pointer) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocations_and_reallocations_keep_the_alignment() {
        let aligned = |pointer: *mut c_void| {
            !pointer.is_null() && (pointer as usize).is_multiple_of(align_of::<Header>())
        };
        // The interpreter assumes 8 bytes for linear memory and its stacks.
        assert!(align_of::<Header>() >= 8);
        for linear in [false, true] {
            for size in [0, 1, 7, 8, 9, 17, 4096] {
                let pointer = wamr_sdk_allocate(linear, size);
                assert!(aligned(pointer));
                // SAFETY: The pointer is live and has room for `size` bytes.
                unsafe {
                    pointer.cast::<u8>().write_bytes(0x5a, size as usize);
                    // Linear memory never moves, so only other allocations grow.
                    let new_size = if linear { size } else { size * 3 + 1 };
                    let resized = wamr_sdk_resize(linear, pointer, new_size);
                    assert!(aligned(resized));
                    for offset in 0..size as usize {
                        assert_eq!(resized.cast::<u8>().add(offset).read(), 0x5a);
                    }
                    wamr_sdk_free(resized);
                }
            }
        }
    }
}
