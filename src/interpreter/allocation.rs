use alloc::alloc::{alloc, alloc_zeroed, dealloc, realloc, Layout};
use core::{ffi::c_void, ptr::null_mut};

#[repr(C, align(16))]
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
