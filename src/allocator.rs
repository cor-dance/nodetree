//! Heap for `no_std` builds: Rust allocations go to the C library's heap.
//!
//! With `std`, Rust's own allocator is used. Without it (MicroPython on
//! ESP32 and other devices) nodetree is linked into a C program that
//! already has `malloc` and `free`, so Rust uses them too.
//!
//! The MicroPython GC heap (`m_malloc`) is not used: the collector does
//! not scan memory Rust owns, and would free blocks that are still in
//! use.
//!
//! `malloc` only promises alignment for basic C types (4 bytes on some
//! 32-bit targets, such as ESP-IDF's heap). `exi::dom` arena chunks need
//! 8, so larger alignments use C11 `aligned_alloc`, whose blocks are
//! released with the same `free`.
//!
//! The allocator also counts the bytes it holds ([`used`]). MicroPython's
//! garbage collector only sees its own heap, so it would not run while
//! unreachable nodetree objects fill the C heap; the MicroPython adapter
//! reads this count and collects when it has grown.

use core::alloc::{GlobalAlloc, Layout};
use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicUsize, Ordering};

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn aligned_alloc(align: usize, size: usize) -> *mut c_void;
    fn realloc(p: *mut c_void, size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
}

/// Alignment every `malloc` block has, on every target nodetree supports.
const MALLOC_ALIGN: usize = 4;

/// Bytes requested from the C heap and not yet freed.
static USED: AtomicUsize = AtomicUsize::new(0);

/// Returns the bytes Rust currently holds on the C heap.
pub fn used() -> usize {
    USED.load(Ordering::Relaxed)
}

/// [`GlobalAlloc`] over the C library's `malloc`, `aligned_alloc` and `free`.
pub struct CAlloc;

unsafe impl GlobalAlloc for CAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p: *mut u8 = if layout.align() <= MALLOC_ALIGN {
            malloc(layout.size()).cast()
        } else {
            // C11 asks for a size that is a multiple of the alignment.
            let size = layout.size().next_multiple_of(layout.align());
            aligned_alloc(layout.align(), size).cast()
        };
        if !p.is_null() {
            USED.fetch_add(layout.size(), Ordering::Relaxed);
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        free(p.cast());
        USED.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if layout.align() <= MALLOC_ALIGN {
            let q: *mut u8 = realloc(p.cast(), new_size).cast();
            if !q.is_null() {
                USED.fetch_add(new_size, Ordering::Relaxed);
                USED.fetch_sub(layout.size(), Ordering::Relaxed);
            }
            return q;
        }
        // `realloc` may lose the alignment: move the block by hand.
        let new_layout = Layout::from_size_align_unchecked(new_size, layout.align());
        let q = self.alloc(new_layout);
        if !q.is_null() {
            ptr::copy_nonoverlapping(p, q, layout.size().min(new_size));
            self.dealloc(p, layout);
        }
        q
    }
}

#[global_allocator]
static ALLOC: CAlloc = CAlloc;
