//! Virtual-address selection for dynamically created mappings.

use super::{USER_MMAP_BASE, USER_MMAP_LIMIT, align_up, is_page_aligned};

/// A half-open virtual-address interval `[start, end)`.
#[derive(Copy, Clone)]
pub struct AddressRange {
    /// First address in the interval.
    pub start: usize,
    /// First address after the interval.
    pub end: usize,
}

#[derive(Clone)]
/// Allocates page-aligned virtual-address ranges for a process.
pub struct VirtualAddressAllocator {
    next_hint: usize,
}

impl VirtualAddressAllocator {
    /// Create an allocator whose search starts at [`USER_MMAP_BASE`].
    pub fn new() -> Self {
        Self {
            next_hint: USER_MMAP_BASE,
        }
    }

    fn conflicts(candidate: usize, len: usize, occupied: &[AddressRange]) -> bool {
        let end = match candidate.checked_add(len) {
            Some(end) => end,
            None => return true,
        };
        occupied
            .iter()
            .any(|range| candidate < range.end && range.start < end)
    }

    fn in_user_window(start: usize, len: usize) -> bool {
        is_page_aligned(start)
            && len != 0
            && start >= USER_MMAP_BASE
            && start
                .checked_add(len)
                .map(|end| end <= USER_MMAP_LIMIT)
                .unwrap_or(false)
    }

    /// Return whether `[start, start + len)` is unused and inside the mmap window.
    pub fn is_free(&self, start: usize, len: usize, occupied: &[AddressRange]) -> bool {
        Self::in_user_window(start, len) && !Self::conflicts(start, len, occupied)
    }

    /// Find the first free range large enough for `len` bytes.
    pub fn allocate(&mut self, len: usize, occupied: &[AddressRange]) -> Option<usize> {
        let len = align_up(len)?;
        if len == 0 {
            return None;
        }
        let mut candidate = self.next_hint.max(USER_MMAP_BASE);
        loop {
            let end = candidate.checked_add(len)?;
            if end > USER_MMAP_LIMIT {
                return None;
            }
            let mut moved = false;
            for range in occupied {
                if candidate < range.end && range.start < end {
                    candidate = align_up(range.end)?;
                    moved = true;
                }
            }
            if !moved {
                self.next_hint = end;
                return Some(candidate);
            }
        }
    }

    /// Record an explicit address selected by the caller.
    pub fn reserve(&mut self, start: usize, len: usize) -> bool {
        match start.checked_add(len) {
            Some(end) => {
                if end > self.next_hint {
                    self.next_hint = end;
                }
                true
            }
            None => false,
        }
    }
}
