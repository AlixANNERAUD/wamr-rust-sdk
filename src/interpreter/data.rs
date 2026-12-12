use alloc::boxed::Box;
use core::{ffi::c_void, ptr::NonNull};

/// The host data of an instance and the state that its imports share with it.
pub(super) struct Slot<T> {
    pub(super) data: T,
    /// An import that returns an `i32` suspended the call, and the call has
    /// not resumed since. The interpreter holds the import result in the
    /// suspended frame.
    pub(super) import_suspended: bool,
}

/// Owns the host data of an instance through a raw pointer.
///
/// The interpreter keeps the pointer for the life of the instance, and imports
/// write through it. A `Box<T>` field would claim unique access each time it
/// moves or is borrowed, which invalidates that pointer.
pub(super) struct HostData<T>(NonNull<Slot<T>>);

impl<T> HostData<T> {
    pub(super) fn new(data: T) -> Self {
        Self(NonNull::from(Box::leak(Box::new(Slot {
            data,
            import_suspended: false,
        }))))
    }

    /// The pointer to give to the interpreter.
    pub(super) fn pointer(&self) -> *mut c_void {
        self.0.as_ptr().cast()
    }

    pub(super) fn get(&self) -> &T {
        // SAFETY: The data is live, and imports run only during an exclusive borrow.
        unsafe { &self.0.as_ref().data }
    }

    pub(super) fn get_mut(&mut self) -> &mut T {
        // SAFETY: The data is live, and imports run only during an exclusive borrow.
        unsafe { &mut self.0.as_mut().data }
    }

    pub(super) fn import_suspended(&mut self) -> &mut bool {
        // SAFETY: The data is live, and imports run only during an exclusive borrow.
        unsafe { &mut self.0.as_mut().import_suspended }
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
        let pointer = data.pointer().cast::<super::Slot<u32>>();
        // Move the data into its owner, as the creation of an instance does.
        let mut owner = Owner { data };
        // SAFETY: No reference to the data is live, as during a guest call.
        unsafe { (*pointer).data += 1 };
        *owner.data.get_mut() += 1;
        // SAFETY: As above.
        unsafe { (*pointer).data += 1 };
        assert_eq!(*owner.data.get(), 3);
    }
}
