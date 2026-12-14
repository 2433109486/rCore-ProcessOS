//! Bookkeeping for one anonymous mapping.

use super::is_page_aligned;
use crate::mm::MapPermission;

/// Metadata for one active anonymous virtual-memory region.
#[derive(Copy, Clone)]
pub struct DynamicRegion {
    start: usize,
    len: usize,
    permission: MapPermission,
}

impl DynamicRegion {
    /// Construct a region after checking its alignment and non-empty length.
    pub fn new(start: usize, len: usize, permission: MapPermission) -> Option<Self> {
        if !is_page_aligned(start) || !is_page_aligned(len) || len == 0 {
            return None;
        }
        start.checked_add(len)?;
        Some(Self {
            start,
            len,
            permission,
        })
    }

    /// First virtual address covered by the region.
    pub fn start(&self) -> usize {
        self.start
    }

    /// First virtual address after the region.
    pub fn end(&self) -> usize {
        self.start + self.len
    }

    /// Mapping length in bytes.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Mapping permissions.
    pub fn permission(&self) -> MapPermission {
        self.permission
    }

    /// Whether this region overlaps `[start, end)`.
    pub fn overlaps(&self, start: usize, end: usize) -> bool {
        self.start < end && start < self.end()
    }

    /// Split this region around `[start, end)`, returning the surviving pieces.
    pub fn without_range(&self, start: usize, end: usize) -> (Option<Self>, Option<Self>) {
        if !self.overlaps(start, end) {
            return (Some(*self), None);
        }
        let left = if self.start < start {
            Self::new(self.start, start - self.start, self.permission)
        } else {
            None
        };
        let region_end = self.end();
        let right = if end < region_end {
            Self::new(end, region_end - end, self.permission)
        } else {
            None
        };
        (left, right)
    }
}
