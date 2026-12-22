//! Handing freed memory back to the system.

/// Has the allocator return what the app frees, called once as it starts.
///
/// glibc asks the system for a block of its own from 128 KiB, and gives it
/// back when it is freed, but raises that size each time such a block is
/// freed: after one decoded photo, every later picture comes out of the heap
/// and stays with the process when it is let go. Setting the size, to the
/// value it starts with, keeps it there. In the demo that is 4 MB less at
/// rest.
///
/// The allocators of macOS and Windows return large blocks themselves, and
/// musl's has no such size.
pub fn return_freed() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: `mallopt` only sets a parameter of the allocator, which takes
    // its own lock, to a value it accepts.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 128 * 1024);
    }
}
