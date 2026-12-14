//! RAII ownership for one anonymous mapping.

use super::mapping::{anonymous, anonymous_at, release};
use super::{PROT_READ, PROT_WRITE};

/// An owned anonymous mapping released automatically on drop.
pub struct VmRegion {
    start: usize,
    len: usize,
    prot: usize,
}

impl VmRegion {
    /// Allocate a new zero-filled mapping of `len` bytes.
    pub fn new(len: usize, prot: usize) -> Option<Self> {
        let start = anonymous(len, prot);
        if start <= 0 {
            None
        } else {
            Some(Self {
                start: start as usize,
                len,
                prot,
            })
        }
    }

    /// Allocate a new mapping at an exact page-aligned address.
    pub fn new_at(addr: usize, len: usize, prot: usize) -> Option<Self> {
        let start = anonymous_at(addr, len, prot);
        if start <= 0 {
            None
        } else {
            Some(Self {
                start: start as usize,
                len,
                prot,
            })
        }
    }

    /// First virtual address of the mapping.
    pub fn start(&self) -> usize {
        self.start
    }

    /// Requested length in bytes.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Mapping protection bits.
    pub fn prot(&self) -> usize {
        self.prot
    }

    /// Borrow the mapping as bytes when it is readable.
    pub fn as_slice(&self) -> Option<&[u8]> {
        if self.prot & PROT_READ == 0 {
            None
        } else {
            Some(unsafe { core::slice::from_raw_parts(self.start as *const u8, self.len) })
        }
    }

    /// Borrow the mapping as mutable bytes when it is writable.
    pub fn as_mut_slice(&mut self) -> Option<&mut [u8]> {
        if self.prot & PROT_WRITE == 0 {
            None
        } else {
            Some(unsafe { core::slice::from_raw_parts_mut(self.start as *mut u8, self.len) })
        }
    }
}

impl Drop for VmRegion {
    fn drop(&mut self) {
        let _ = release(self.start, self.len);
    }
}
