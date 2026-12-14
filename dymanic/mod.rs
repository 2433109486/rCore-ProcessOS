//! Dynamic virtual-memory management for user processes.
//!
//! This module is shared by the kernel as `crate::dymanic`.  It contains the
//! address-space policy (range selection and region bookkeeping), while
//! [`crate::mm::MemorySet`] performs the page-table and physical-frame work.

mod allocator;
mod region;

pub use allocator::{AddressRange, VirtualAddressAllocator};
pub use region::DynamicRegion;

/// First address considered by the anonymous mapping allocator.
pub const USER_MMAP_BASE: usize = 0x1000_0000;
/// Exclusive upper bound of the anonymous mapping area.
pub const USER_MMAP_LIMIT: usize = 0x10_0000_0000;
/// Size of one RISC-V Sv39 page.
pub const PAGE_SIZE: usize = 0x1000;

/// User mapping is readable.
pub const PROT_READ: usize = 1 << 0;
/// User mapping is writable.
pub const PROT_WRITE: usize = 1 << 1;
/// User mapping is executable.
pub const PROT_EXEC: usize = 1 << 2;

/// Mapping changes are private to the calling process.
pub const MAP_PRIVATE: usize = 0x02;
/// Back the mapping with anonymous, zero-filled physical frames.
pub const MAP_ANONYMOUS: usize = 0x20;

/// Round `value` up to a page boundary, returning `None` on overflow.
pub fn align_up(value: usize) -> Option<usize> {
    value
        .checked_add(PAGE_SIZE - 1)
        .map(|v| v & !(PAGE_SIZE - 1))
}

/// Return whether `value` is page aligned.
pub fn is_page_aligned(value: usize) -> bool {
    value & (PAGE_SIZE - 1) == 0
}
