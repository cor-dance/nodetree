//! Table-driven C ABI descriptors for modules, types, methods, and properties.
//!
//! The `nodetree` module and each type it exposes (`Document`, `Element`, `Comment`,
//! `ProcessingInstruction`) export static `#[repr(C)]` metadata tables using these
//! types, so the CPython and MicroPython bindings stay thin, generic runtime adapters.

use core::ffi::{c_char, c_void};
use core::ptr;
use core::slice;

use crate::Document::NodetreeStr;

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
    AttrError = -7,
    /// Host already has an active Python/MicroPython exception set.
    PyException = -8,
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
    /// Opaque host object pointer (`PyObject*` in CPython). `cap == 1` if owned, `cap == 0` if borrowed.
    PyObj = 7,
    /// Omitted optional / keyword argument sentinel.
    Unset = 8,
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

    /// Wraps an opaque host object pointer (`PyObject*`).
    pub const fn pyobj(ptr: *mut c_void, owned: bool) -> Self {
        Self {
            tag: NodetreeValTag::PyObj,
            int_val: 0,
            ptr,
            len: 0,
            cap: if owned { 1 } else { 0 },
            type_def: ptr::null(),
        }
    }

    /// Returns an omitted optional argument sentinel.
    pub const fn unset() -> Self {
        Self {
            tag: NodetreeValTag::Unset,
            int_val: 0,
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
            type_def: ptr::null(),
        }
    }

    /// Wraps a borrowed static UTF-8 string (`cap == 0`).
    pub const fn static_str(s: &'static str) -> Self {
        Self {
            tag: NodetreeValTag::Str,
            int_val: 0,
            ptr: s.as_ptr() as *mut c_void,
            len: s.len(),
            cap: 0,
            type_def: ptr::null(),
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

/// Wrapper around `*const c_char` so null-terminated keyword name arrays can live in `static`.
#[repr(transparent)]
#[derive(Copy, Clone)]
pub struct NodetreeKwName(pub *const c_char);

impl NodetreeKwName {
    pub const NULL: Self = Self(ptr::null());

    pub const fn from_bytes(b: &'static [u8]) -> Self {
        Self(b.as_ptr().cast::<c_char>())
    }
}

unsafe impl Sync for NodetreeKwName {}

/// Descriptor for a method on a type or module (null-terminated by `name == null`).
#[repr(C)]
pub struct NodetreeMethodDef {
    pub name: *const c_char,
    pub doc: *const c_char,
    pub func: Option<NodetreeMethodFn>,
    pub kw_names: *const NodetreeKwName,
}

impl NodetreeMethodDef {
    pub const SENTINEL: Self = Self {
        name: ptr::null(),
        doc: ptr::null(),
        func: None,
        kw_names: ptr::null(),
    };

    pub const fn new(
        name: &'static [u8],
        doc: &'static [u8],
        func: NodetreeMethodFn,
    ) -> Self {
        Self {
            name: name.as_ptr().cast::<c_char>(),
            doc: doc.as_ptr().cast::<c_char>(),
            func: Some(func),
            kw_names: ptr::null(),
        }
    }

    pub const fn with_kwargs(
        name: &'static [u8],
        doc: &'static [u8],
        func: NodetreeMethodFn,
        kw_names: &'static [NodetreeKwName],
    ) -> Self {
        Self {
            name: name.as_ptr().cast::<c_char>(),
            doc: doc.as_ptr().cast::<c_char>(),
            func: Some(func),
            kw_names: kw_names.as_ptr(),
        }
    }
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

/// Descriptor for a module-level constant (null-terminated by `name == null`).
#[repr(C)]
pub struct NodetreeConstDef {
    pub name: *const c_char,
    pub val: NodetreeVal,
}

impl NodetreeConstDef {
    pub const SENTINEL: Self = Self {
        name: ptr::null(),
        val: NodetreeVal::none(),
    };
}

unsafe impl Sync for NodetreeConstDef {}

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
    pub base_type: *const NodetreeTypeDef,
    pub is_exception: bool,
    pub basetype: bool,
    pub init_fn: Option<NodetreeMethodFn>,
    pub new_kw_names: *const NodetreeKwName,
}

unsafe impl Sync for NodetreeTypeDef {}

/// Wrapper around `*const NodetreeTypeDef` so null-terminated pointer arrays can live in `static`.
#[repr(transparent)]
pub struct NodetreeTypePtr(pub *const NodetreeTypeDef);

impl NodetreeTypePtr {
    pub const NULL: Self = Self(ptr::null());
}

unsafe impl Sync for NodetreeTypePtr {}

/// Descriptor for a Python module.
#[repr(C)]
pub struct NodetreeModuleDef {
    pub name: *const c_char,
    pub full_name: *const c_char,
    pub doc: *const c_char,
    pub methods: *const NodetreeMethodDef,
    pub types: *const NodetreeTypePtr,
    pub constants: *const NodetreeConstDef,
}

unsafe impl Sync for NodetreeModuleDef {}
