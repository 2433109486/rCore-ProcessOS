//! Anonymous virtual-memory system calls.

use crate::dymanic::{MAP_ANONYMOUS, MAP_PRIVATE, PROT_EXEC, PROT_READ, PROT_WRITE};
use crate::mm::MapPermission;
use crate::task::current_task;

fn prot_to_permission(prot: usize) -> Option<MapPermission> {
    if prot & !(PROT_READ | PROT_WRITE | PROT_EXEC) != 0 {
        return None;
    }
    let mut permission = MapPermission::U;
    if prot & PROT_READ != 0 {
        permission |= MapPermission::R;
    }
    if prot & PROT_WRITE != 0 {
        // Sv39 reserves W=1, R=0.  A writable anonymous mapping is therefore
        // readable as well, matching the useful subset of Linux mmap behavior.
        permission |= MapPermission::R | MapPermission::W;
    }
    if prot & PROT_EXEC != 0 {
        permission |= MapPermission::X;
    }
    if permission == MapPermission::U {
        None
    } else {
        Some(permission)
    }
}

/// Create a private anonymous mapping.
///
/// `addr_hint == 0` lets the kernel select a free virtual range.  Otherwise
/// the hint must be page aligned and free, and is used as the exact address.
pub fn sys_mmap(
    addr_hint: usize,
    len: usize,
    prot: usize,
    flags: usize,
    fd: usize,
    offset: usize,
) -> isize {
    if flags != MAP_PRIVATE | MAP_ANONYMOUS || fd as isize != -1 || offset != 0 {
        return -1;
    }
    let permission = match prot_to_permission(prot) {
        Some(permission) => permission,
        None => return -1,
    };
    let task = match current_task() {
        Some(task) => task,
        None => return -1,
    };
    let mut inner = task.inner_exclusive_access();
    match inner.memory_set.mmap(addr_hint, len, permission) {
        Some(addr) => addr as isize,
        None => -1,
    }
}

/// Remove dynamic mappings in `[addr, addr + len)` and release their frames.
pub fn sys_munmap(addr: usize, len: usize) -> isize {
    let task = match current_task() {
        Some(task) => task,
        None => return -1,
    };
    let mut inner = task.inner_exclusive_access();
    if inner.memory_set.munmap(addr, len) {
        0
    } else {
        -1
    }
}
