//! Thin safe wrappers around the mmap/munmap system calls.

use super::{MAP_PRIVATE_ANONYMOUS, PROT_READ, PROT_WRITE};

/// Allocate `len` anonymous bytes and let the kernel choose the address.
///
/// Returns the page-aligned address on success and `-1` on failure.
pub fn anonymous(len: usize, prot: usize) -> isize {
    crate::mmap(0, len, prot, MAP_PRIVATE_ANONYMOUS, -1, 0)
}

/// Allocate `len` anonymous bytes at an exact page-aligned address hint.
pub fn anonymous_at(addr: usize, len: usize, prot: usize) -> isize {
    crate::mmap(addr, len, prot, MAP_PRIVATE_ANONYMOUS, -1, 0)
}

/// Release a mapping previously returned by [`anonymous`] or [`anonymous_at`].
pub fn release(addr: usize, len: usize) -> isize {
    crate::munmap(addr, len)
}

/// Return whether a mapping covers at least one writable/readable page.
pub fn is_common_access(prot: usize) -> bool {
    prot & (PROT_READ | PROT_WRITE) != 0
}
