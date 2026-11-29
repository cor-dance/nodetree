//! Table-driven C ABI descriptors for modules, types, methods, and properties.
//!
//! Each Python module (`nodetree`, `nodetree.sax`, `nodetree.dom`, `nodetree.orm`)
//! and each exposed type (`Document`, `Element`, `Comment`, `ProcessingInstruction`)
//! exports static `#[repr(C)]` metadata tables using these types so CPython and
//! MicroPython bindings remain thin, generic runtime adapters.

use core::ffi::{c_char, c_void};
use core::ptr;
use core::slice;

use crate::orm::Document::NodetreeStr;

/// Error / status codes mapped to Python exceptions by the runtime adapter.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum NodetreeErr {
    Ok = 0,
    TypeError = -1,
    ValueError = -2,
    KeyError = -3,
    IndexError = -4,
    MemoryError = -5,
    RuntimeError = -6,
}

/// Discriminant for [`NodetreeVal`].
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum NodetreeValTag {
    None = 0,
    Bool = 1,
    Int = 2,
    /// UTF-8 string. On input `cap == 0` (borrowed); on output `cap > 0` or freed via `nodetree_str_free`.
    Str = 3,
    /// Raw bytes slice (borrowed on input, `cap == 0`).
    Bytes = 4,
    /// Opaque Rust handle described by `type_def`.
    Obj = 5,
    /// Streaming reader marker (e.g. `asyncio.StreamReader`).
    Stream = 6,
}

/// Uniform C-ABI value passed across the Python/Rust boundary.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct NodetreeVal {
    pub tag: NodetreeValTag,
    pub int_val: isize,
    pub ptr: *mut c_void,
    pub len: usize,
    pub cap: usize,
    pub type_def: *const NodetreeTypeDef,
}

impl NodetreeVal {
    /// Returns a `None` value.
    pub const fn none() -> Self {
        Self {
            tag: NodetreeValTag::None,
            int_val: 0,
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
            type_def: ptr::null(),
        }
    }

    /// Returns a boolean value.
    pub const fn bool(v: bool) -> Self {
        Self {
            tag: NodetreeValTag::Bool,
            int_val: if v { 1 } else { 0 },
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
            type_def: ptr::null(),
        }
    }

    /// Returns an integer value.
    pub const fn int(v: isize) -> Self {
        Self {
            tag: NodetreeValTag::Int,
            int_val: v,
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
            type_def: ptr::null(),
        }
    }

    /// Wraps an owned [`NodetreeStr`] for return to C.
    pub fn from_str(s: NodetreeStr) -> Self {
        Self {
            tag: NodetreeValTag::Str,
            int_val: 0,
            ptr: s.ptr.cast::<c_void>(),
            len: s.len,
            cap: s.cap,
            type_def: ptr::null(),
        }
    }

    /// Wraps an owned Rust object handle with its [`NodetreeTypeDef`].
    pub const fn obj(ptr: *mut c_void, type_def: &'static NodetreeTypeDef) -> Self {
        Self {
            tag: NodetreeValTag::Obj,
            int_val: 0,
            ptr,
            len: 0,
            cap: 0,
            type_def: type_def as *const NodetreeTypeDef,
        }
    }

    /// Borrows a UTF-8 or byte slice from an input `Str` or `Bytes` value.
    ///
    /// # Safety
    ///
    /// Caller must ensure `self.ptr` is valid for `self.len` bytes if non-null.
    pub unsafe fn as_bytes(&self) -> Option<&[u8]> {
        match self.tag {
            NodetreeValTag::Str | NodetreeValTag::Bytes => {
                if self.len == 0 {
                    Some(&[])
                } else if self.ptr.is_null() {
                    None
                } else {
                    Some(slice::from_raw_parts(self.ptr.cast::<u8>(), self.len))
                }
            }
            _ => None,
        }
    }

    /// Borrows a `&str` if this value is `Str` or valid UTF-8 `Bytes`.
    ///
    /// # Safety
    ///
    /// Caller must ensure `self.ptr` is valid for `self.len` bytes if non-null.
    pub unsafe fn as_utf8(&self) -> Option<&str> {
        let bytes = self.as_bytes()?;
        core::str::from_utf8(bytes).ok()
    }
}

/// Uniform result returned by descriptor callbacks.
#[repr(C)]
pub struct NodetreeResult {
    pub err: NodetreeErr,
    pub msg: *const c_char,
    pub val: NodetreeVal,
}

impl NodetreeResult {
    /// Success with `None`.
    pub const fn ok_none() -> Self {
        Self {
            err: NodetreeErr::Ok,
            msg: ptr::null(),
            val: NodetreeVal::none(),
        }
    }

    /// Success with a value.
    pub const fn ok(val: NodetreeVal) -> Self {
        Self {
            err: NodetreeErr::Ok,
            msg: ptr::null(),
            val,
        }
    }

    /// Error with a static NUL-terminated message (`b"...\0"`).
    pub const fn err(err: NodetreeErr, msg: &'static [u8]) -> Self {
        Self {
            err,
            msg: msg.as_ptr().cast::<c_char>(),
            val: NodetreeVal::none(),
        }
    }
}

pub type NodetreeNewFn =
    unsafe extern "C" fn(argc: usize, argv: *const NodetreeVal) -> NodetreeResult;
pub type NodetreeFreeFn = unsafe extern "C" fn(handle: *mut c_void);
pub type NodetreeStrFn = unsafe extern "C" fn(handle: *const c_void) -> NodetreeResult;
pub type NodetreeLenFn = unsafe extern "C" fn(handle: *const c_void) -> isize;
pub type NodetreeContainsFn =
    unsafe extern "C" fn(handle: *const c_void, key: *const NodetreeVal) -> NodetreeResult;
pub type NodetreeGetItemFn =
    unsafe extern "C" fn(handle: *const c_void, key: *const NodetreeVal) -> NodetreeResult;
pub type NodetreeSetItemFn = unsafe extern "C" fn(
    handle: *mut c_void,
    key: *const NodetreeVal,
    val: *const NodetreeVal,
) -> NodetreeResult;
pub type NodetreeMethodFn = unsafe extern "C" fn(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult;
pub type NodetreeGetPropFn = unsafe extern "C" fn(handle: *const c_void) -> NodetreeResult;
pub type NodetreeSetPropFn =
    unsafe extern "C" fn(handle: *mut c_void, val: *const NodetreeVal) -> NodetreeResult;

/// Descriptor for a method on a type or module (null-terminated by `name == null`).
#[repr(C)]
pub struct NodetreeMethodDef {
    pub name: *const c_char,
    pub doc: *const c_char,
    pub func: Option<NodetreeMethodFn>,
}

impl NodetreeMethodDef {
    pub const SENTINEL: Self = Self {
        name: ptr::null(),
        doc: ptr::null(),
        func: None,
    };
}

unsafe impl Sync for NodetreeMethodDef {}

/// Descriptor for a property on a type (null-terminated by `name == null`).
#[repr(C)]
pub struct NodetreePropDef {
    pub name: *const c_char,
    pub doc: *const c_char,
    pub get: Option<NodetreeGetPropFn>,
    pub set: Option<NodetreeSetPropFn>,
}

impl NodetreePropDef {
    pub const SENTINEL: Self = Self {
        name: ptr::null(),
        doc: ptr::null(),
        get: None,
        set: None,
    };
}

unsafe impl Sync for NodetreePropDef {}

/// Descriptor for a Python type exposed by a module.
#[repr(C)]
pub struct NodetreeTypeDef {
    pub name: *const c_char,
    pub full_name: *const c_char,
    pub doc: *const c_char,
    pub accepts_stream: bool,
    pub new_fn: Option<NodetreeNewFn>,
    pub free_fn: Option<NodetreeFreeFn>,
    pub str_fn: Option<NodetreeStrFn>,
    pub len_fn: Option<NodetreeLenFn>,
    pub contains_fn: Option<NodetreeContainsFn>,
    pub getitem_fn: Option<NodetreeGetItemFn>,
    pub setitem_fn: Option<NodetreeSetItemFn>,
    pub methods: *const NodetreeMethodDef,
    pub props: *const NodetreePropDef,
}

unsafe impl Sync for NodetreeTypeDef {}

/// Wrapper around `*const NodetreeTypeDef` so null-terminated pointer arrays can live in `static`.
#[repr(transparent)]
pub struct NodetreeTypePtr(pub *const NodetreeTypeDef);

impl NodetreeTypePtr {
    pub const NULL: Self = Self(ptr::null());
}

unsafe impl Sync for NodetreeTypePtr {}

/// Wrapper around `*const NodetreeModuleDef` so null-terminated pointer arrays can live in `static`.
#[repr(transparent)]
pub struct NodetreeModulePtr(pub *const NodetreeModuleDef);

impl NodetreeModulePtr {
    pub const NULL: Self = Self(ptr::null());
}

unsafe impl Sync for NodetreeModulePtr {}

/// Descriptor for a Python module or submodule.
#[repr(C)]
pub struct NodetreeModuleDef {
    pub name: *const c_char,
    pub full_name: *const c_char,
    pub doc: *const c_char,
    pub methods: *const NodetreeMethodDef,
    pub types: *const NodetreeTypePtr,
    pub submodules: *const NodetreeModulePtr,
}

unsafe impl Sync for NodetreeModuleDef {}
