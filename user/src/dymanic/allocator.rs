//! A user-space manager for several independent dynamic mappings.

use super::VmRegion;
use alloc::vec::Vec;

/// Tracks and releases all virtual regions owned by an application.
pub struct DynamicAllocator {
    regions: Vec<VmRegion>,
}

impl DynamicAllocator {
    /// Create an empty dynamic allocator.
    pub fn new() -> Self {
        Self {
            regions: Vec::new(),
        }
    }

    /// Allocate a region and retain ownership of it.
    pub fn allocate(&mut self, len: usize, prot: usize) -> Option<usize> {
        let region = VmRegion::new(len, prot)?;
        let start = region.start();
        self.regions.push(region);
        Some(start)
    }

    /// Allocate a region at an explicit address.
    pub fn allocate_at(&mut self, addr: usize, len: usize, prot: usize) -> Option<usize> {
        let region = VmRegion::new_at(addr, len, prot)?;
        let start = region.start();
        self.regions.push(region);
        Some(start)
    }

    /// Release the region starting at `addr`, returning whether it was found.
    pub fn release(&mut self, addr: usize) -> bool {
        let index = self
            .regions
            .iter()
            .position(|region| region.start() == addr);
        match index {
            Some(index) => {
                self.regions.remove(index);
                true
            }
            None => false,
        }
    }

    /// Number of currently owned regions.
    pub fn region_count(&self) -> usize {
        self.regions.len()
    }

    /// Sum of requested lengths of all owned regions.
    pub fn total_bytes(&self) -> usize {
        self.regions.iter().map(VmRegion::len).sum()
    }
}
