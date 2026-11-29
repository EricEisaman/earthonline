//! C++ operator new/delete for wasm32-unknown-unknown.
//! meshopt clusterizer.cpp uses new/delete. wasm32 has no libstdc++
//! and no C malloc/free, so provide them on top of Rust's allocator.
//! Size is stored in a 16 byte header so delete without size can free.
//! Only compiled for wasm32, desktop keeps using libstdc++.

use std::alloc::{Layout, alloc, dealloc};

const HEADER: usize = 16;
const ALIGN: usize = 16;

fn alloc_new(size: usize) -> *mut u8 {
    let size = size.max(1);
    let total = size + HEADER;
    let layout = Layout::from_size_align(total, ALIGN).unwrap();
    unsafe {
        let base = alloc(layout);
        if base.is_null() {
            core::arch::wasm32::unreachable();
        }
        *(base as *mut usize) = size;
        base.add(HEADER)
    }
}

fn free_delete(ptr: *mut u8) {
    if ptr.is_null() {
        return;
    }
    unsafe {
        let base = ptr.sub(HEADER);
        let size = *(base as *const usize);
        let total = size + HEADER;
        let layout = Layout::from_size_align(total, ALIGN).unwrap();
        dealloc(base, layout);
    }
}

#[unsafe(export_name = "_Znwm")]
pub unsafe extern "C" fn operator_new(size: usize) -> *mut u8 {
    alloc_new(size)
}

#[unsafe(export_name = "_Znam")]
pub unsafe extern "C" fn operator_new_array(size: usize) -> *mut u8 {
    alloc_new(size)
}

#[unsafe(export_name = "_ZdlPv")]
pub unsafe extern "C" fn operator_delete(ptr: *mut u8) {
    free_delete(ptr)
}

#[unsafe(export_name = "_ZdaPv")]
pub unsafe extern "C" fn operator_delete_array(ptr: *mut u8) {
    free_delete(ptr)
}

#[unsafe(export_name = "_ZdlPvm")]
pub unsafe extern "C" fn operator_delete_sized(ptr: *mut u8, _size: usize) {
    free_delete(ptr)
}

#[unsafe(export_name = "_ZdaPvm")]
pub unsafe extern "C" fn operator_delete_array_sized(ptr: *mut u8, _size: usize) {
    free_delete(ptr)
}