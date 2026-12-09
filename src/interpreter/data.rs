use alloc::boxed::Box;
use core::{ffi::c_void, ptr::NonNull};

/// Owns the host data of an instance through a raw pointer.
///
/// The interpreter keeps the pointer for the life of the instance, and imports
/// write through it. A `Box<T>` field would claim unique access each time it
/// moves or is borrowed, which invalidates that pointer.
pub(super) struct HostData<T>(NonNull<T>);

impl<T> HostData<T> {
    pub(super) fn new(data: T) -> Self {
        Self(NonNull::from(Box::leak(Box::new(data))))
    }

    /// The pointer to give to the interpreter.
    pub(super) fn pointer(&self) -> *mut c_void {
        self.0.as_ptr().cast()
    }

    pub(super) fn get(&self) -> &T {
        // SAFETY: The data is live, and imports run only during an exclusive borrow.
        unsafe { self.0.as_ref() }
    }

    pub(super) fn get_mut(&mut self) -> &mut T {
        // SAFETY: The data is live, and imports run only during an exclusive borrow.
        unsafe { self.0.as_mut() }
    }
}

impl<T> Drop for HostData<T> {
    fn drop(&mut self) {
        // SAFETY: The pointer comes from a box, and the owner has destroyed the instance.
        drop(unsafe { Box::from_raw(self.0.as_ptr()) });
    }
}

#[cfg(test)]
mod tests {
    use super::HostData;

    // This test calls no foreign function, so Miri can check the pointer use.
    #[test]
    fn the_interpreter_pointer_stays_valid_across_borrows() {
        struct Owner {
            data: HostData<u32>,
        }

        let data = HostData::new(0u32);
        let pointer = data.pointer().cast::<u32>();
        // Move the data into its owner, as the creation of an instance does.
        let mut owner = Owner { data };
        // SAFETY: No reference to the data is live, as during a guest call.
        unsafe { *pointer += 1 };
        *owner.data.get_mut() += 1;
        // SAFETY: As above.
        unsafe { *pointer += 1 };
        assert_eq!(*owner.data.get(), 3);
    }
}
