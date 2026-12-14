//! User-space API for dynamic virtual memory.
//!
//! [`region::VmRegion`] provides an RAII mapping and [`allocator::DynamicAllocator`]
//! manages several mappings owned by one user-space application.

pub mod allocator;
pub mod mapping;
pub mod region;

pub use allocator::DynamicAllocator;
pub use mapping::{anonymous, anonymous_at, release};
pub use region::VmRegion;

/// User mapping is readable.
pub const PROT_READ: usize = 1 << 0;
/// User mapping is writable (and implicitly readable on Sv39).
pub const PROT_WRITE: usize = 1 << 1;
/// User mapping is executable.
pub const PROT_EXEC: usize = 1 << 2;

/// Private mapping shared only by a forked snapshot.
pub const MAP_PRIVATE: usize = 0x02;
/// Zero-filled anonymous mapping with no backing file.
pub const MAP_ANONYMOUS: usize = 0x20;
/// Flags accepted by the rCore anonymous mapping subset.
pub const MAP_PRIVATE_ANONYMOUS: usize = MAP_PRIVATE | MAP_ANONYMOUS;
