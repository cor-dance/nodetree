//! Table-driven C ABI descriptors for modules, types, methods, and properties.
//!
//! The `nodetree` module and each type it exposes (`Document`, `Element`, `Comment`,
//! `ProcessingInstruction`) export static `#[repr(C)]` metadata tables using these
//! types, so the CPython and MicroPython bindings stay thin, generic runtime adapters.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::{c_char, c_void};
use core::mem::ManuallyDrop;
use core::ptr;
use core::slice;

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
    /// A float, in `float_val`.
    Float = 9,
    /// An integer too large for `int_val`, as decimal digits.
    BigInt = 10,
    /// `decimal.Decimal`, as text.
    Decimal = 11,
    /// `ptr` holds `len` values.
    Tuple = 12,
    /// As `Tuple`, a Python list.
    List = 13,
    /// `ptr` holds `len` keys, each followed by its value.
    Dict = 14,
    /// `range(start, stop)`: `ptr` holds the two integers.
    Range = 15,
    /// A Python type: `int_val` is a [`PyKind`].
    Type = 16,
}

/// The Python types a [`NodetreeValTag::Type`] value can name.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PyKind {
    Str = 0,
    Int = 1,
    Float = 2,
    Bool = 3,
    Bytes = 4,
    Decimal = 5,
    DateTime = 6,
    Date = 7,
    Time = 8,
}

impl PyKind {
    pub const ALL: [PyKind; 9] = [
        PyKind::Str,
        PyKind::Int,
        PyKind::Float,
        PyKind::Bool,
        PyKind::Bytes,
        PyKind::Decimal,
        PyKind::DateTime,
        PyKind::Date,
        PyKind::Time,
    ];
}

/// Heap-allocated UTF-8 string returned across the C FFI boundary.
#[repr(C)]
pub struct NodetreeStr {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl NodetreeStr {
    pub(crate) fn from_bytes(bytes: Vec<u8>) -> Self {
        // `cap` 0 means borrowed, so an owned value always has an allocation.
        let mut bytes = bytes;
        if bytes.capacity() == 0 {
            bytes.reserve_exact(1);
        }
        let mut bytes = ManuallyDrop::new(bytes);
        Self {
            ptr: bytes.as_mut_ptr(),
            len: bytes.len(),
            cap: bytes.capacity(),
        }
    }
}

/// Frees a [`NodetreeStr`] previously returned by nodetree FFI functions.
///
/// # Safety
/// `s` must have been returned by a nodetree FFI function and not yet freed.
#[no_mangle]
pub unsafe extern "C" fn nodetree_str_free(s: NodetreeStr) {
    if !s.ptr.is_null() && s.cap > 0 {
        drop(Vec::from_raw_parts(s.ptr, s.len, s.cap));
    }
}

/// Frees the array of a returned `Tuple`, `List`, `Dict` or `Range`. The
/// adapter has converted, and so freed, the values in it.
///
/// # Safety
/// `val` must be such a value, returned by nodetree and not yet freed.
#[no_mangle]
pub unsafe extern "C" fn nodetree_array_free(val: NodetreeVal) {
    if !val.ptr.is_null() && val.cap > 0 {
        drop(Vec::from_raw_parts(
            val.ptr.cast::<NodetreeVal>(),
            0,
            val.cap,
        ));
    }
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
    pub float_val: f64,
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
            float_val: 0.0,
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
            float_val: 0.0,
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
            float_val: 0.0,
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
            float_val: 0.0,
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
            float_val: 0.0,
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
            float_val: 0.0,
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
            float_val: 0.0,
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
            float_val: 0.0,
        }
    }

    /// Owned text under any of the text tags.
    fn text(tag: NodetreeValTag, bytes: Vec<u8>) -> Self {
        let mut v = Self::from_str(NodetreeStr::from_bytes(bytes));
        v.tag = tag;
        v
    }

    /// An owned `str`.
    pub fn string(s: String) -> Self {
        Self::text(NodetreeValTag::Str, s.into_bytes())
    }

    /// Owned `bytes`.
    pub fn bytes(b: Vec<u8>) -> Self {
        Self::text(NodetreeValTag::Bytes, b)
    }

    /// An `int` of any size, from its decimal digits.
    pub fn digits(s: String) -> Self {
        match s.parse::<isize>() {
            Ok(i) => Self::int(i),
            Err(_) => Self::text(NodetreeValTag::BigInt, s.into_bytes()),
        }
    }

    /// A `decimal.Decimal`.
    pub fn decimal(s: String) -> Self {
        Self::text(NodetreeValTag::Decimal, s.into_bytes())
    }

    /// A `float`.
    pub fn float(f: f64) -> Self {
        let mut v = Self::none();
        v.tag = NodetreeValTag::Float;
        v.float_val = f;
        v
    }

    /// A Python type object.
    pub fn kind(k: PyKind) -> Self {
        let mut v = Self::int(k as isize);
        v.tag = NodetreeValTag::Type;
        v
    }

    /// Frees a value that will not reach Python after all.
    #[cfg(feature = "query")]
    pub(crate) fn release(self) {
        use NodetreeValTag as T;
        // SAFETY: values are made by the functions here, and owned.
        unsafe {
            match self.tag {
                T::Str | T::Bytes | T::BigInt | T::Decimal => nodetree_str_free(NodetreeStr {
                    ptr: self.ptr.cast(),
                    len: self.len,
                    cap: self.cap,
                }),
                T::Obj => {
                    if let Some(free) = (*self.type_def).free_fn {
                        free(self.ptr);
                    }
                }
                T::Tuple | T::List | T::Dict | T::Range if self.cap > 0 => {
                    let n = self.len * if self.tag == T::Dict { 2 } else { 1 };
                    for v in Vec::from_raw_parts(self.ptr.cast::<NodetreeVal>(), n, self.cap) {
                        v.release();
                    }
                }
                _ => {}
            }
        }
    }

    fn array(tag: NodetreeValTag, items: Vec<NodetreeVal>, len: usize) -> Self {
        let mut items = ManuallyDrop::new(items);
        let mut v = Self::none();
        v.tag = tag;
        v.ptr = items.as_mut_ptr().cast::<c_void>();
        v.len = len;
        v.cap = items.capacity();
        v
    }

    /// A `tuple`.
    pub fn tuple(items: Vec<NodetreeVal>) -> Self {
        let n = items.len();
        Self::array(NodetreeValTag::Tuple, items, n)
    }

    /// A `list`.
    pub fn list(items: Vec<NodetreeVal>) -> Self {
        let n = items.len();
        Self::array(NodetreeValTag::List, items, n)
    }

    /// A `dict`, from its keys and values.
    pub fn dict(pairs: Vec<(NodetreeVal, NodetreeVal)>) -> Self {
        let n = pairs.len();
        let flat = pairs.into_iter().flat_map(|(k, v)| [k, v]).collect();
        Self::array(NodetreeValTag::Dict, flat, n)
    }

    /// `range(start, stop)`.
    pub fn range(start: i128, stop: i128) -> Self {
        use alloc::string::ToString;
        let ends = alloc::vec![
            Self::digits(start.to_string()),
            Self::digits(stop.to_string())
        ];
        Self::array(NodetreeValTag::Range, ends, 2)
    }

    /// The values of a `Tuple`, `List` or `Range` argument.
    ///
    /// # Safety
    ///
    /// The adapter's array must still be alive.
    pub unsafe fn as_items(&self) -> Option<&[NodetreeVal]> {
        match self.tag {
            NodetreeValTag::Tuple | NodetreeValTag::List | NodetreeValTag::Range => {
                Some(raw_slice(self.ptr.cast(), self.len))
            }
            _ => None,
        }
    }

    /// The keys and values of a `Dict` argument.
    ///
    /// # Safety
    ///
    /// The adapter's array must still be alive.
    pub unsafe fn as_pairs(&self) -> Option<impl Iterator<Item = (&str, &NodetreeVal)>> {
        if self.tag != NodetreeValTag::Dict {
            return None;
        }
        let flat: &[NodetreeVal] = raw_slice(self.ptr.cast(), self.len * 2);
        Some(
            flat.chunks_exact(2)
                .map(|kv| (kv[0].as_utf8().unwrap_or(""), &kv[1])),
        )
    }

    /// The Rust object behind an argument of the type `def`.
    ///
    /// # Safety
    ///
    /// `T` must be the type `def` keeps behind its handles.
    pub unsafe fn as_obj<T>(&self, def: &NodetreeTypeDef) -> Option<&T> {
        if self.tag != NodetreeValTag::Obj || !ptr::eq(self.type_def, def) {
            return None;
        }
        self.ptr.cast::<T>().as_ref()
    }

    /// Whether the argument was left out or is `None`.
    pub fn is_none(&self) -> bool {
        matches!(self.tag, NodetreeValTag::None | NodetreeValTag::Unset)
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

/// `slice::from_raw_parts`, for C's idea of an empty array.
///
/// # Safety
///
/// `ptr` must hold `len` values, or `len` must be 0.
pub(crate) unsafe fn raw_slice<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

/// An exception to raise: its kind and message.
#[derive(Debug)]
pub struct Fail(pub NodetreeErr, pub Cow<'static, str>);

/// What the Rust side of a Python operation returns.
pub type Ret<T = NodetreeVal> = Result<T, Fail>;

/// `ValueError`.
pub(crate) fn value_err(msg: impl Into<Cow<'static, str>>) -> Fail {
    Fail(NodetreeErr::ValueError, msg.into())
}

/// `TypeError`.
pub(crate) fn type_err(msg: impl Into<Cow<'static, str>>) -> Fail {
    Fail(NodetreeErr::TypeError, msg.into())
}

/// `KeyError`.
pub(crate) fn key_err(msg: impl Into<Cow<'static, str>>) -> Fail {
    Fail(NodetreeErr::KeyError, msg.into())
}

/// `IndexError`.
pub(crate) fn index_err(msg: impl Into<Cow<'static, str>>) -> Fail {
    Fail(NodetreeErr::IndexError, msg.into())
}

impl From<exi::Error> for Fail {
    /// `MemoryError` or `ValueError`, with the place in the input when known.
    fn from(e: exi::Error) -> Self {
        use alloc::format;
        if e.kind() == exi::ErrorKind::NoMem {
            return Fail(NodetreeErr::MemoryError, "out of memory".into());
        }
        let at = e.position();
        value_err(if at.line > 0 {
            format!("{} (line {}, column {})", e.detail(), at.line, at.column)
        } else {
            String::from(e.detail())
        })
    }
}

#[cfg(feature = "query")]
impl From<exege::Error> for Fail {
    /// `ValueError`, starting with the W3C error code.
    fn from(e: exege::Error) -> Self {
        value_err(alloc::format!("{}: {}", e.code().as_str(), e.detail()))
    }
}

/// Runs the Rust side of a callback and packs its result for C.
///
/// With `std`, a panic becomes `RuntimeError`. Unwinding into C would
/// abort the interpreter.
pub(crate) fn finish(f: impl FnOnce() -> Ret) -> NodetreeResult {
    #[cfg(feature = "std")]
    let ret = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| {
        Err(Fail(
            NodetreeErr::RuntimeError,
            "internal error in nodetree's Rust code".into(),
        ))
    });
    #[cfg(not(feature = "std"))]
    let ret = f();
    match ret {
        Ok(val) => NodetreeResult::ok(val),
        Err(Fail(err, msg)) => NodetreeResult {
            err,
            msg: ptr::null(),
            val: NodetreeVal::string(msg.into_owned()),
        },
    }
}

/// Uniform result returned by descriptor callbacks. An error's message is
/// `msg`, or the text in `val` when it was made for the occasion.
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
pub type NodetreeEqFn = unsafe extern "C" fn(a: *const c_void, b: *const c_void) -> bool;
pub type NodetreeHashFn = unsafe extern "C" fn(handle: *const c_void) -> usize;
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

    pub const fn new(name: &'static [u8], doc: &'static [u8], func: NodetreeMethodFn) -> Self {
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

    pub const fn new(
        name: &'static [u8],
        doc: &'static [u8],
        get: NodetreeGetPropFn,
        set: Option<NodetreeSetPropFn>,
    ) -> Self {
        Self {
            name: name.as_ptr().cast::<c_char>(),
            doc: doc.as_ptr().cast::<c_char>(),
            get: Some(get),
            set,
        }
    }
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
    /// `repr()`, when it differs from `str()`.
    pub repr_fn: Option<NodetreeStrFn>,
    /// `obj(...)`.
    pub call_fn: Option<NodetreeMethodFn>,
    /// `==`, for two objects of this type.
    pub eq_fn: Option<NodetreeEqFn>,
    /// `hash()`. Set together with `eq_fn`.
    pub hash_fn: Option<NodetreeHashFn>,
    /// Calls take any keywords, as does construction without
    /// `new_kw_names`: the last argument is always a `Dict` of them.
    pub var_kwargs: bool,
}

impl NodetreeTypeDef {
    /// A type with a name and a docstring and no operations.
    pub const fn new(name: &'static [u8], full_name: &'static [u8], doc: &'static [u8]) -> Self {
        Self {
            name: name.as_ptr().cast::<c_char>(),
            full_name: full_name.as_ptr().cast::<c_char>(),
            doc: doc.as_ptr().cast::<c_char>(),
            accepts_stream: false,
            new_fn: None,
            free_fn: None,
            str_fn: None,
            len_fn: None,
            contains_fn: None,
            getitem_fn: None,
            setitem_fn: None,
            methods: ptr::null(),
            props: ptr::null(),
            base_type: ptr::null(),
            is_exception: false,
            basetype: false,
            init_fn: None,
            new_kw_names: ptr::null(),
            repr_fn: None,
            call_fn: None,
            eq_fn: None,
            hash_fn: None,
            var_kwargs: false,
        }
    }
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

/// Writes the C callbacks a [`NodetreeTypeDef`] points to, from functions
/// over the type behind the handle:
///
/// | Kind | Rust function |
/// |---|---|
/// | `new` | `fn(&[NodetreeVal]) -> Ret` |
/// | `get` | `fn(&T) -> Ret` |
/// | `set` | `fn(&T, Option<&NodetreeVal>) -> Ret<()>`, `None` to delete |
/// | `method` | `fn(&T, &[NodetreeVal]) -> Ret` |
/// | `item` | `fn(&T, &NodetreeVal) -> Ret` |
/// | `setitem` | `fn(&T, &NodetreeVal, Option<&NodetreeVal>) -> Ret<()>` |
macro_rules! callbacks {
    ($t:ty; $($kind:ident $name:ident = $f:path;)*) => {
        $(callbacks!(@$kind $t, $name, $f);)*
    };
    (@new $t:ty, $name:ident, $f:path) => {
        unsafe extern "C" fn $name(
            argc: usize,
            argv: *const $crate::ffi::NodetreeVal,
        ) -> $crate::ffi::NodetreeResult {
            $crate::ffi::finish(|| $f($crate::ffi::raw_slice(argv, argc)))
        }
    };
    (@get $t:ty, $name:ident, $f:path) => {
        unsafe extern "C" fn $name(
            handle: *const core::ffi::c_void,
        ) -> $crate::ffi::NodetreeResult {
            $crate::ffi::finish(|| $f(&*handle.cast::<$t>()))
        }
    };
    (@set $t:ty, $name:ident, $f:path) => {
        unsafe extern "C" fn $name(
            handle: *mut core::ffi::c_void,
            val: *const $crate::ffi::NodetreeVal,
        ) -> $crate::ffi::NodetreeResult {
            $crate::ffi::finish(|| {
                $f(&*handle.cast::<$t>(), val.as_ref())?;
                Ok($crate::ffi::NodetreeVal::none())
            })
        }
    };
    (@method $t:ty, $name:ident, $f:path) => {
        unsafe extern "C" fn $name(
            handle: *mut core::ffi::c_void,
            argc: usize,
            argv: *const $crate::ffi::NodetreeVal,
        ) -> $crate::ffi::NodetreeResult {
            $crate::ffi::finish(|| {
                $f(&*handle.cast::<$t>(), $crate::ffi::raw_slice(argv, argc))
            })
        }
    };
    (@item $t:ty, $name:ident, $f:path) => {
        unsafe extern "C" fn $name(
            handle: *const core::ffi::c_void,
            key: *const $crate::ffi::NodetreeVal,
        ) -> $crate::ffi::NodetreeResult {
            $crate::ffi::finish(|| $f(&*handle.cast::<$t>(), &*key))
        }
    };
    (@setitem $t:ty, $name:ident, $f:path) => {
        unsafe extern "C" fn $name(
            handle: *mut core::ffi::c_void,
            key: *const $crate::ffi::NodetreeVal,
            val: *const $crate::ffi::NodetreeVal,
        ) -> $crate::ffi::NodetreeResult {
            $crate::ffi::finish(|| {
                $f(&*handle.cast::<$t>(), &*key, val.as_ref())?;
                Ok($crate::ffi::NodetreeVal::none())
            })
        }
    };
    (@free $t:ty, $name:ident, $f:path) => {
        unsafe extern "C" fn $name(handle: *mut core::ffi::c_void) {
            if !handle.is_null() {
                $f(handle.cast::<$t>());
            }
        }
    };
}
pub(crate) use callbacks;

/// Checks a method's argument count.
pub(crate) fn arity(args: &[NodetreeVal], min: usize, max: usize, msg: &'static str) -> Ret<()> {
    if args.len() < min || args.len() > max {
        return Err(type_err(msg));
    }
    Ok(())
}
