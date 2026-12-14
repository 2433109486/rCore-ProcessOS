//! Implementation of [`MapArea`] and [`MemorySet`].

use super::{FrameTracker, frame_alloc};
use super::{PTEFlags, PageTable, PageTableEntry};
use super::{PhysAddr, PhysPageNum, VirtAddr, VirtPageNum};
use super::{SimpleRange, StepByOne, VPNRange};
use crate::config::{MEMORY_END, MMIO, PAGE_SIZE, TRAMPOLINE, TRAP_CONTEXT, USER_STACK_SIZE};
use crate::dymanic::{
    AddressRange, DynamicRegion, USER_MMAP_BASE, USER_MMAP_LIMIT, VirtualAddressAllocator,
    align_up, is_page_aligned,
};
use crate::sync::UPSafeCell;
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::arch::asm;
use lazy_static::*;
use riscv::register::satp;

unsafe extern "C" {
    safe fn stext();
    safe fn etext();
    safe fn srodata();
    safe fn erodata();
    safe fn sdata();
    safe fn edata();
    safe fn sbss_with_stack();
    safe fn ebss();
    safe fn ekernel();
    safe fn strampoline();
}

lazy_static! {
    /// a memory set instance through lazy_static! managing kernel space
    pub static ref KERNEL_SPACE: Arc<UPSafeCell<MemorySet>> =
        Arc::new(unsafe { UPSafeCell::new(MemorySet::new_kernel()) });
}
/// memory set structure, controls virtual-memory space
pub struct MemorySet {
    page_table: PageTable,
    areas: Vec<MapArea>,
    dynamic_allocator: VirtualAddressAllocator,
    dynamic_regions: Vec<DynamicRegion>,
}

impl MemorySet {
    ///Create an empty `MemorySet`
    pub fn new_bare() -> Self {
        Self {
            page_table: PageTable::new(),
            areas: Vec::new(),
            dynamic_allocator: VirtualAddressAllocator::new(),
            dynamic_regions: Vec::new(),
        }
    }
    ///Get pagetable `root_ppn`
    pub fn token(&self) -> usize {
        self.page_table.token()
    }
    /// Assume that no conflicts.
    pub fn insert_framed_area(
        &mut self,
        start_va: VirtAddr,
        end_va: VirtAddr,
        permission: MapPermission,
    ) {
        self.push(
            MapArea::new(start_va, end_va, MapType::Framed, permission),
            None,
        );
    }
    ///Remove `MapArea` that starts with `start_vpn`
    pub fn remove_area_with_start_vpn(&mut self, start_vpn: VirtPageNum) {
        if let Some((idx, area)) = self
            .areas
            .iter_mut()
            .enumerate()
            .find(|(_, area)| area.vpn_range.get_start() == start_vpn)
        {
            area.unmap(&mut self.page_table);
            self.areas.remove(idx);
        }
    }

    fn occupied_ranges(&self) -> Vec<AddressRange> {
        self.areas
            .iter()
            .filter_map(|area| {
                let start: VirtAddr = area.vpn_range.get_start().into();
                let end: VirtAddr = area.vpn_range.get_end().into();
                let start: usize = start.into();
                let end: usize = end.into();
                if end > USER_MMAP_BASE && start < USER_MMAP_LIMIT {
                    Some(AddressRange { start, end })
                } else {
                    None
                }
            })
            .collect()
    }

    fn flush_tlb() {
        unsafe {
            asm!("sfence.vma");
        }
    }

    /// Allocate and map zero-filled anonymous pages in this address space.
    ///
    /// A zero `addr_hint` lets the process-local dynamic allocator choose the
    /// address.  A non-zero hint is used as an exact address when it is free.
    pub fn mmap(
        &mut self,
        addr_hint: usize,
        len: usize,
        permission: MapPermission,
    ) -> Option<usize> {
        let len = align_up(len)?;
        if len == 0 {
            return None;
        }
        let occupied = self.occupied_ranges();
        let start = if addr_hint == 0 {
            self.dynamic_allocator.allocate(len, &occupied)?
        } else {
            if !is_page_aligned(addr_hint)
                || !self.dynamic_allocator.is_free(addr_hint, len, &occupied)
                || !self.dynamic_allocator.reserve(addr_hint, len)
            {
                return None;
            }
            addr_hint
        };
        let region = DynamicRegion::new(start, len, permission)?;
        let mut area = MapArea::new_dynamic(start.into(), (start + len).into(), permission);
        if !area.try_map(&mut self.page_table) {
            return None;
        }
        self.areas.push(area);
        self.dynamic_regions.push(region);
        Self::flush_tlb();
        Some(start)
    }

    /// Unmap a range previously created by [`MemorySet::mmap`].
    ///
    /// Unmapping may split an existing region.  Physical frames belonging to
    /// the removed pages are returned to the global frame allocator.
    pub fn munmap(&mut self, start: usize, len: usize) -> bool {
        let len = match align_up(len) {
            Some(len) if len != 0 => len,
            _ => return false,
        };
        let end = match start.checked_add(len) {
            Some(end) => end,
            None => return false,
        };
        if start == 0 || !is_page_aligned(start) || end > USER_MMAP_LIMIT || end <= USER_MMAP_BASE {
            return false;
        }
        let from_vpn: VirtPageNum = VirtAddr::from(start).into();
        let to_vpn: VirtPageNum = VirtAddr::from(end).into();
        let mut removed = false;
        let old_areas = core::mem::take(&mut self.areas);
        for mut area in old_areas {
            let area_start = area.vpn_range.get_start();
            let area_end = area.vpn_range.get_end();
            if area.is_dynamic() && area_start < to_vpn && from_vpn < area_end {
                let (left, right) = area.split_unmap(&mut self.page_table, from_vpn, to_vpn);
                if let Some(left) = left {
                    self.areas.push(left);
                }
                if let Some(right) = right {
                    self.areas.push(right);
                }
                removed = true;
            } else {
                self.areas.push(area);
            }
        }
        if !removed {
            return true;
        }
        let old_regions = core::mem::take(&mut self.dynamic_regions);
        for region in old_regions {
            if region.overlaps(start, end) {
                let (left, right) = region.without_range(start, end);
                if let Some(left) = left {
                    self.dynamic_regions.push(left);
                }
                if let Some(right) = right {
                    self.dynamic_regions.push(right);
                }
            } else {
                self.dynamic_regions.push(region);
            }
        }
        Self::flush_tlb();
        true
    }

    /// Number of active dynamic regions in this address space.
    pub fn dynamic_region_count(&self) -> usize {
        self.dynamic_regions.len()
    }

    /// Number of resident user pages, including ELF, stack, and mmap pages.
    pub fn user_page_count(&self) -> usize {
        self.areas
            .iter()
            .filter(|area| area.is_user())
            .map(MapArea::page_count)
            .sum()
    }

    /// Number of resident pages created by dynamic mappings.
    pub fn dynamic_page_count(&self) -> usize {
        self.areas
            .iter()
            .filter(|area| area.is_dynamic())
            .map(MapArea::page_count)
            .sum()
    }
    fn push(&mut self, mut map_area: MapArea, data: Option<&[u8]>) {
        map_area.map(&mut self.page_table);
        if let Some(data) = data {
            map_area.copy_data(&self.page_table, data);
        }
        self.areas.push(map_area);
    }
    /// Mention that trampoline is not collected by areas.
    fn map_trampoline(&mut self) {
        self.page_table.map(
            VirtAddr::from(TRAMPOLINE).into(),
            PhysAddr::from(linker_symbol_addr!(strampoline)).into(),
            PTEFlags::R | PTEFlags::X,
        );
    }
    /// Without kernel stacks.
    pub fn new_kernel() -> Self {
        let mut memory_set = Self::new_bare();
        // map trampoline
        memory_set.map_trampoline();
        // map kernel sections
        println!(
            ".text [{:#x}, {:#x})",
            linker_symbol_addr!(stext),
            linker_symbol_addr!(etext)
        );
        println!(
            ".rodata [{:#x}, {:#x})",
            linker_symbol_addr!(srodata),
            linker_symbol_addr!(erodata)
        );
        println!(
            ".data [{:#x}, {:#x})",
            linker_symbol_addr!(sdata),
            linker_symbol_addr!(edata)
        );
        println!(
            ".bss [{:#x}, {:#x})",
            linker_symbol_addr!(sbss_with_stack),
            linker_symbol_addr!(ebss)
        );
        println!("mapping .text section");
        memory_set.push(
            MapArea::new(
                (linker_symbol_addr!(stext)).into(),
                (linker_symbol_addr!(etext)).into(),
                MapType::Identical,
                MapPermission::R | MapPermission::X,
            ),
            None,
        );
        println!("mapping .rodata section");
        memory_set.push(
            MapArea::new(
                (linker_symbol_addr!(srodata)).into(),
                (linker_symbol_addr!(erodata)).into(),
                MapType::Identical,
                MapPermission::R,
            ),
            None,
        );
        println!("mapping .data section");
        memory_set.push(
            MapArea::new(
                (linker_symbol_addr!(sdata)).into(),
                (linker_symbol_addr!(edata)).into(),
                MapType::Identical,
                MapPermission::R | MapPermission::W,
            ),
            None,
        );
        println!("mapping .bss section");
        memory_set.push(
            MapArea::new(
                (linker_symbol_addr!(sbss_with_stack)).into(),
                (linker_symbol_addr!(ebss)).into(),
                MapType::Identical,
                MapPermission::R | MapPermission::W,
            ),
            None,
        );
        println!("mapping physical memory");
        memory_set.push(
            MapArea::new(
                (linker_symbol_addr!(ekernel)).into(),
                MEMORY_END.into(),
                MapType::Identical,
                MapPermission::R | MapPermission::W,
            ),
            None,
        );
        println!("mapping memory-mapped registers");
        for pair in MMIO {
            memory_set.push(
                MapArea::new(
                    (*pair).0.into(),
                    ((*pair).0 + (*pair).1).into(),
                    MapType::Identical,
                    MapPermission::R | MapPermission::W,
                ),
                None,
            );
        }
        memory_set
    }
    /// Include sections in elf and trampoline and TrapContext and user stack,
    /// also returns user_sp and entry point.
    pub fn from_elf(elf_data: &[u8]) -> (Self, usize, usize) {
        let mut memory_set = Self::new_bare();
        // map trampoline
        memory_set.map_trampoline();
        // map program headers of elf, with U flag
        let elf = xmas_elf::ElfFile::new(elf_data).unwrap();
        let elf_header = elf.header;
        let magic = elf_header.pt1.magic;
        assert_eq!(magic, [0x7f, 0x45, 0x4c, 0x46], "invalid elf!");
        let ph_count = elf_header.pt2.ph_count();
        let mut max_end_vpn = VirtPageNum(0);
        for i in 0..ph_count {
            let ph = elf.program_header(i).unwrap();
            if ph.get_type().unwrap() == xmas_elf::program::Type::Load {
                let start_va: VirtAddr = (ph.virtual_addr() as usize).into();
                let end_va: VirtAddr = ((ph.virtual_addr() + ph.mem_size()) as usize).into();
                let mut map_perm = MapPermission::U;
                let ph_flags = ph.flags();
                if ph_flags.is_read() {
                    map_perm |= MapPermission::R;
                }
                if ph_flags.is_write() {
                    map_perm |= MapPermission::W;
                }
                if ph_flags.is_execute() {
                    map_perm |= MapPermission::X;
                }
                let map_area = MapArea::new(start_va, end_va, MapType::Framed, map_perm);
                max_end_vpn = map_area.vpn_range.get_end();
                memory_set.push(
                    map_area,
                    Some(&elf.input[ph.offset() as usize..(ph.offset() + ph.file_size()) as usize]),
                );
            }
        }
        // map user stack with U flags
        let max_end_va: VirtAddr = max_end_vpn.into();
        let mut user_stack_bottom: usize = max_end_va.into();
        // guard page
        user_stack_bottom += PAGE_SIZE;
        let user_stack_top = user_stack_bottom + USER_STACK_SIZE;
        memory_set.push(
            MapArea::new(
                user_stack_bottom.into(),
                user_stack_top.into(),
                MapType::Framed,
                MapPermission::R | MapPermission::W | MapPermission::U,
            ),
            None,
        );
        // map TrapContext
        memory_set.push(
            MapArea::new(
                TRAP_CONTEXT.into(),
                TRAMPOLINE.into(),
                MapType::Framed,
                MapPermission::R | MapPermission::W,
            ),
            None,
        );
        (
            memory_set,
            user_stack_top,
            elf.header.pt2.entry_point() as usize,
        )
    }
    ///Clone a same `MemorySet`
    pub fn from_existed_user(user_space: &Self) -> Self {
        let mut memory_set = Self::new_bare();
        // map trampoline
        memory_set.map_trampoline();
        // copy data sections/trap_context/user_stack
        for area in user_space.areas.iter() {
            let new_area = MapArea::from_another(area);
            memory_set.push(new_area, None);
            // copy data from another space
            for vpn in area.vpn_range {
                let src_ppn = user_space.translate(vpn).unwrap().ppn();
                let dst_ppn = memory_set.translate(vpn).unwrap().ppn();
                dst_ppn
                    .get_bytes_array()
                    .copy_from_slice(src_ppn.get_bytes_array());
            }
        }
        memory_set.dynamic_allocator = user_space.dynamic_allocator.clone();
        memory_set.dynamic_regions = user_space.dynamic_regions.clone();
        memory_set
    }
    ///Refresh TLB with `sfence.vma`
    pub fn activate(&self) {
        let satp = self.page_table.token();
        unsafe {
            satp::write(satp::Satp::from_bits(satp));
            asm!("sfence.vma");
        }
    }
    ///Translate throuth pagetable
    pub fn translate(&self, vpn: VirtPageNum) -> Option<PageTableEntry> {
        self.page_table.translate(vpn)
    }
    ///Remove all `MapArea`
    pub fn recycle_data_pages(&mut self) {
        //*self = Self::new_bare();
        self.areas.clear();
        self.dynamic_regions.clear();
    }
}
/// map area structure, controls a contiguous piece of virtual memory
pub struct MapArea {
    vpn_range: VPNRange,
    data_frames: BTreeMap<VirtPageNum, FrameTracker>,
    map_type: MapType,
    map_perm: MapPermission,
    is_dynamic: bool,
}

impl MapArea {
    pub fn new(
        start_va: VirtAddr,
        end_va: VirtAddr,
        map_type: MapType,
        map_perm: MapPermission,
    ) -> Self {
        let start_vpn: VirtPageNum = start_va.floor();
        let end_vpn: VirtPageNum = end_va.ceil();
        Self {
            vpn_range: VPNRange::new(start_vpn, end_vpn),
            data_frames: BTreeMap::new(),
            map_type,
            map_perm,
            is_dynamic: false,
        }
    }
    /// Create a fresh anonymous area managed by the dynamic allocator.
    pub fn new_dynamic(start_va: VirtAddr, end_va: VirtAddr, map_perm: MapPermission) -> Self {
        let start_vpn: VirtPageNum = start_va.floor();
        let end_vpn: VirtPageNum = end_va.ceil();
        Self {
            vpn_range: VPNRange::new(start_vpn, end_vpn),
            data_frames: BTreeMap::new(),
            map_type: MapType::Framed,
            map_perm,
            is_dynamic: true,
        }
    }
    pub fn from_another(another: &Self) -> Self {
        Self {
            vpn_range: VPNRange::new(another.vpn_range.get_start(), another.vpn_range.get_end()),
            data_frames: BTreeMap::new(),
            map_type: another.map_type,
            map_perm: another.map_perm,
            is_dynamic: another.is_dynamic,
        }
    }
    /// Whether this area was created by `mmap`.
    pub fn is_dynamic(&self) -> bool {
        self.is_dynamic
    }
    /// Whether this area is mapped into user mode.
    pub fn is_user(&self) -> bool {
        self.map_perm.contains(MapPermission::U)
    }
    /// Number of resident pages held by this area.
    pub fn page_count(&self) -> usize {
        self.data_frames.len()
    }
    fn empty_metadata(&self, start: VirtPageNum, end: VirtPageNum) -> Self {
        Self {
            vpn_range: VPNRange::new(start, end),
            data_frames: BTreeMap::new(),
            map_type: self.map_type,
            map_perm: self.map_perm,
            is_dynamic: self.is_dynamic,
        }
    }
    pub fn map_one(&mut self, page_table: &mut PageTable, vpn: VirtPageNum) {
        let ppn: PhysPageNum;
        match self.map_type {
            MapType::Identical => {
                ppn = PhysPageNum(vpn.0);
            }
            MapType::Framed => {
                let frame = frame_alloc().unwrap();
                ppn = frame.ppn;
                self.data_frames.insert(vpn, frame);
            }
        }
        let pte_flags = PTEFlags::from_bits(self.map_perm.bits).unwrap();
        page_table.map(vpn, ppn, pte_flags);
    }
    pub fn unmap_one(&mut self, page_table: &mut PageTable, vpn: VirtPageNum) {
        if self.map_type == MapType::Framed {
            self.data_frames.remove(&vpn);
        }
        page_table.unmap(vpn);
    }
    pub fn map(&mut self, page_table: &mut PageTable) {
        for vpn in self.vpn_range {
            self.map_one(page_table, vpn);
        }
    }
    /// Map all pages, rolling back on allocation failure.
    pub fn try_map(&mut self, page_table: &mut PageTable) -> bool {
        let mut mapped = Vec::new();
        for vpn in self.vpn_range {
            let frame = match frame_alloc() {
                Some(frame) => frame,
                None => {
                    for mapped_vpn in mapped {
                        self.unmap_one(page_table, mapped_vpn);
                    }
                    return false;
                }
            };
            let ppn = frame.ppn;
            self.data_frames.insert(vpn, frame);
            let pte_flags = PTEFlags::from_bits(self.map_perm.bits).unwrap();
            page_table.map(vpn, ppn, pte_flags);
            mapped.push(vpn);
        }
        true
    }
    pub fn unmap(&mut self, page_table: &mut PageTable) {
        for vpn in self.vpn_range {
            self.unmap_one(page_table, vpn);
        }
    }
    /// Unmap `[from, to)` from this area and return the surviving left/right pieces.
    pub fn split_unmap(
        &mut self,
        page_table: &mut PageTable,
        from: VirtPageNum,
        to: VirtPageNum,
    ) -> (Option<Self>, Option<Self>) {
        let old_start = self.vpn_range.get_start();
        let old_end = self.vpn_range.get_end();
        let cut_start = if old_start.0 > from.0 {
            old_start
        } else {
            from
        };
        let cut_end = if old_end.0 < to.0 { old_end } else { to };
        if cut_start.0 >= cut_end.0 {
            return (Some(self.empty_metadata(old_start, old_end)), None);
        }
        for vpn in SimpleRange::new(cut_start, cut_end) {
            self.unmap_one(page_table, vpn);
        }
        let left_range = (old_start.0 < cut_start.0).then_some((old_start, cut_start));
        let right_range = (cut_end.0 < old_end.0).then_some((cut_end, old_end));
        let mut left = left_range.map(|(start, end)| self.empty_metadata(start, end));
        let mut right = right_range.map(|(start, end)| self.empty_metadata(start, end));
        let frames = core::mem::take(&mut self.data_frames);
        for (vpn, frame) in frames {
            if let Some(area) = left.as_mut() {
                if vpn.0 >= area.vpn_range.get_start().0 && vpn.0 < area.vpn_range.get_end().0 {
                    area.data_frames.insert(vpn, frame);
                    continue;
                }
            }
            if let Some(area) = right.as_mut() {
                if vpn.0 >= area.vpn_range.get_start().0 && vpn.0 < area.vpn_range.get_end().0 {
                    area.data_frames.insert(vpn, frame);
                }
            }
        }
        (left, right)
    }
    /// data: start-aligned but maybe with shorter length
    /// assume that all frames were cleared before
    pub fn copy_data(&mut self, page_table: &PageTable, data: &[u8]) {
        assert_eq!(self.map_type, MapType::Framed);
        let mut start: usize = 0;
        let mut current_vpn = self.vpn_range.get_start();
        let len = data.len();
        loop {
            let src = &data[start..len.min(start + PAGE_SIZE)];
            let dst = &mut page_table
                .translate(current_vpn)
                .unwrap()
                .ppn()
                .get_bytes_array()[..src.len()];
            dst.copy_from_slice(src);
            start += PAGE_SIZE;
            if start >= len {
                break;
            }
            current_vpn.step();
        }
    }
}

#[derive(Copy, Clone, PartialEq, Debug)]
/// map type for memory set: identical or framed
pub enum MapType {
    Identical,
    Framed,
}

bitflags! {
    /// map permission corresponding to that in pte: `R W X U`
    pub struct MapPermission: u8 {
        ///Readable
        const R = 1 << 1;
        ///Writable
        const W = 1 << 2;
        ///Excutable
        const X = 1 << 3;
        ///Accessible in U mode
        const U = 1 << 4;
    }
}

#[allow(unused)]
///Check PageTable running correctly
pub fn remap_test() {
    let mut kernel_space = KERNEL_SPACE.exclusive_access();
    let mid_text: VirtAddr = ((linker_symbol_addr!(stext) + linker_symbol_addr!(etext)) / 2).into();
    let mid_rodata: VirtAddr =
        ((linker_symbol_addr!(srodata) + linker_symbol_addr!(erodata)) / 2).into();
    let mid_data: VirtAddr = ((linker_symbol_addr!(sdata) + linker_symbol_addr!(edata)) / 2).into();
    assert!(
        !kernel_space
            .page_table
            .translate(mid_text.floor())
            .unwrap()
            .writable(),
    );
    assert!(
        !kernel_space
            .page_table
            .translate(mid_rodata.floor())
            .unwrap()
            .writable(),
    );
    assert!(
        !kernel_space
            .page_table
            .translate(mid_data.floor())
            .unwrap()
            .executable(),
    );
    println!("remap_test passed!");
}
