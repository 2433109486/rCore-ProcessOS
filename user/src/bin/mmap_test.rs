#![no_std]
#![no_main]

#[macro_use]
extern crate user_lib;

use user_lib::dymanic::{
    DynamicAllocator, PROT_READ, PROT_WRITE, VmRegion, anonymous, anonymous_at, release,
};
use user_lib::{exit, fork, waitpid};

const PAGE_SIZE: usize = 4096;

fn fill(address: usize, len: usize, value: u8) {
    let bytes = unsafe { core::slice::from_raw_parts_mut(address as *mut u8, len) };
    bytes.fill(value);
}

fn assert_filled(address: usize, len: usize, value: u8) {
    let bytes = unsafe { core::slice::from_raw_parts(address as *const u8, len) };
    assert!(bytes.iter().all(|byte| *byte == value));
}

fn test_dynamic_allocator() {
    let mut allocator = DynamicAllocator::new();
    let first = allocator
        .allocate(3 * PAGE_SIZE, PROT_READ | PROT_WRITE)
        .expect("allocate three pages");
    assert_filled(first, 3 * PAGE_SIZE, 0);
    fill(first, 3 * PAGE_SIZE, 0x35);
    assert_filled(first, 3 * PAGE_SIZE, 0x35);
    assert!(allocator.release(first));
    assert_eq!(allocator.region_count(), 0);

    let reused = allocator
        .allocate_at(first, 2 * PAGE_SIZE, PROT_READ | PROT_WRITE)
        .expect("reallocate at released address");
    assert_eq!(reused, first);
    assert_filled(reused, 2 * PAGE_SIZE, 0);

    let another = allocator
        .allocate(PAGE_SIZE, PROT_READ | PROT_WRITE)
        .expect("allocate another page");
    assert!(another != reused);
    assert_eq!(allocator.region_count(), 2);
    assert_eq!(allocator.total_bytes(), 3 * PAGE_SIZE);
    println!("[mmap_test] allocator allocate/release/reuse: ok");
}

fn test_raii_region() {
    let mut region = VmRegion::new(2 * PAGE_SIZE, PROT_READ | PROT_WRITE).expect("map region");
    let start = region.start();
    {
        let bytes = region.as_mut_slice().expect("writable region");
        bytes[0] = 11;
        bytes[PAGE_SIZE] = 22;
        bytes[2 * PAGE_SIZE - 1] = 33;
    }
    let bytes = region.as_slice().expect("readable region");
    assert_eq!(bytes[0], 11);
    assert_eq!(bytes[PAGE_SIZE], 22);
    assert_eq!(bytes[2 * PAGE_SIZE - 1], 33);
    assert_eq!(anonymous_at(start, PAGE_SIZE, PROT_READ | PROT_WRITE), -1);
    drop(region);

    let mapped = anonymous_at(start, PAGE_SIZE, PROT_READ | PROT_WRITE);
    assert_eq!(mapped, start as isize);
    assert_eq!(release(start, PAGE_SIZE), 0);
    println!("[mmap_test] RAII map/drop/conflict check: ok");
}

fn test_fork_isolation() {
    let region = VmRegion::new(PAGE_SIZE, PROT_READ | PROT_WRITE).expect("map fork page");
    let address = region.start();
    fill(address, PAGE_SIZE, 0x6a);

    let pid = fork();
    if pid == 0 {
        assert_filled(address, PAGE_SIZE, 0x6a);
        fill(address, PAGE_SIZE, 0x19);
        assert_filled(address, PAGE_SIZE, 0x19);
        exit(0);
    }
    assert!(pid > 0);
    let mut exit_code = 0;
    assert_eq!(waitpid(pid as usize, &mut exit_code), pid);
    assert_eq!(exit_code, 0);
    assert_filled(address, PAGE_SIZE, 0x6a);
    println!("[mmap_test] fork clones mappings and isolates pages: ok");
}

fn test_partial_unmap() {
    let base = anonymous(3 * PAGE_SIZE, PROT_READ | PROT_WRITE);
    assert!(base > 0);
    let base = base as usize;
    let bytes = unsafe { core::slice::from_raw_parts_mut(base as *mut u8, 3 * PAGE_SIZE) };
    bytes[0] = 0x11;
    bytes[PAGE_SIZE] = 0x22;
    bytes[2 * PAGE_SIZE] = 0x33;

    assert_eq!(release(base + PAGE_SIZE, PAGE_SIZE), 0);
    let bytes = unsafe { core::slice::from_raw_parts(base as *const u8, 3 * PAGE_SIZE) };
    assert_eq!(bytes[0], 0x11);
    assert_eq!(bytes[2 * PAGE_SIZE], 0x33);

    let hole = anonymous_at(base + PAGE_SIZE, PAGE_SIZE, PROT_READ | PROT_WRITE);
    assert_eq!(hole, (base + PAGE_SIZE) as isize);
    let hole_bytes = unsafe { core::slice::from_raw_parts(hole as usize as *const u8, PAGE_SIZE) };
    assert!(hole_bytes.iter().all(|byte| *byte == 0));

    assert_eq!(release(base, PAGE_SIZE), 0);
    assert_eq!(release(base + PAGE_SIZE, PAGE_SIZE), 0);
    assert_eq!(release(base + 2 * PAGE_SIZE, PAGE_SIZE), 0);
    println!("[mmap_test] partial munmap splits regions and reuses hole: ok");
}

#[unsafe(no_mangle)]
pub fn main() -> i32 {
    println!("mmap_test: checking dynamic virtual memory...");
    test_dynamic_allocator();
    test_raii_region();
    test_fork_isolation();
    test_partial_unmap();
    println!("mmap_test passed!");
    0
}
