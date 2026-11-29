use alloc::string::String;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    host_ops, NodetreeDictIterFn, NodetreeErr, NodetreeResult, NodetreeTypeDef, NodetreeVal,
    NodetreeValTag,
};
use crate::orm::Document::NodetreeStr;

/// Owned reference to a host Python/MicroPython object (`PyObject*`).
pub struct HostRef {
    ptr: *mut c_void,
}

impl HostRef {
    /// Wraps a borrowed host pointer, incrementing its reference count.
    pub fn from_borrowed(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() {
            return None;
        }
        let ops = host_ops()?;
        let incref = ops.incref?;
        let p = unsafe { incref(ptr) };
        if p.is_null() {
            None
        } else {
            Some(Self { ptr: p })
        }
    }

    /// Wraps an already-owned host pointer (transfers ownership without incref).
    pub fn from_owned(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            Some(Self { ptr })
        }
    }

    /// Extracts a `HostRef` from a `NodetreeVal` (`PyObj` or `Obj`).
    pub fn from_val(val: &NodetreeVal) -> Option<Self> {
        match val.tag {
            NodetreeValTag::PyObj if !val.ptr.is_null() => {
                if val.cap != 0 {
                    Self::from_owned(val.ptr)
                } else {
                    Self::from_borrowed(val.ptr)
                }
            }
            NodetreeValTag::Obj if val.len != 0 => Self::from_borrowed(val.len as *mut c_void),
            _ => None,
        }
    }

    /// Returns the raw host pointer (borrowed).
    pub fn as_ptr(&self) -> *mut c_void {
        self.ptr
    }

    /// Returns a borrowed `NodetreeVal` for passing to host callbacks.
    pub fn as_val(&self) -> NodetreeVal {
        NodetreeVal::pyobj(self.ptr, false)
    }

    /// Returns an owned `NodetreeVal` (incref'd) for returning to Python.
    pub fn to_owned_val(&self) -> NodetreeVal {
        if let Some(ops) = host_ops() {
            if let Some(incref) = ops.incref {
                let p = unsafe { incref(self.ptr) };
                return NodetreeVal::pyobj(p, true);
            }
        }
        NodetreeVal::none()
    }
}

impl Clone for HostRef {
    fn clone(&self) -> Self {
        Self::from_borrowed(self.ptr).expect("host incref failed")
    }
}

impl Drop for HostRef {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            if let Some(ops) = host_ops() {
                if let Some(decref) = ops.decref {
                    unsafe { decref(self.ptr) };
                }
            }
            self.ptr = ptr::null_mut();
        }
    }
}

/// Converts a Rust `String` into an owned `NodetreeVal` (`Str`).
pub fn string_to_val(s: String) -> NodetreeVal {
    NodetreeVal::from_str(NodetreeStr::from_string(s))
}

/// Converts a `&str` into an owned `NodetreeVal` (`Str`).
pub fn str_to_val(s: &str) -> NodetreeVal {
    string_to_val(String::from(s))
}

/// Converts a `NodetreeResult` that holds a `PyObj` into a `Result<Option<HostRef>, NodetreeResult>`.
pub fn result_to_host_ref(res: NodetreeResult) -> Result<Option<HostRef>, NodetreeResult> {
    if res.err != NodetreeErr::Ok {
        return Err(res);
    }
    match res.val.tag {
        NodetreeValTag::None => Ok(None),
        NodetreeValTag::PyObj => Ok(HostRef::from_val(&res.val)),
        _ => Ok(None),
    }
}

/// Calls a method on a host object. `name` must be NUL-terminated.
pub fn call_method(
    obj: *mut c_void,
    name: &'static [u8],
    args: &[NodetreeVal],
) -> NodetreeResult {
    let Some(ops) = host_ops() else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"host ops not registered\0");
    };
    let Some(f) = ops.call_method else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"call_method not available\0");
    };
    unsafe { f(obj, name.as_ptr().cast::<c_char>(), args.len(), args.as_ptr()) }
}

/// Calls a callable host object.
pub fn call_obj(obj: *mut c_void, args: &[NodetreeVal]) -> NodetreeResult {
    let Some(ops) = host_ops() else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"host ops not registered\0");
    };
    let Some(f) = ops.call_obj else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"call_obj not available\0");
    };
    unsafe { f(obj, args.len(), args.as_ptr()) }
}

/// Checks if a host object has an attribute. `name` must be NUL-terminated.
pub fn has_attr(obj: *mut c_void, name: &'static [u8]) -> bool {
    let Some(ops) = host_ops() else {
        return false;
    };
    let Some(f) = ops.has_attr else {
        return false;
    };
    unsafe { f(obj, name.as_ptr().cast::<c_char>()) }
}

/// Gets an attribute from a host object. `name` must be NUL-terminated.
pub fn get_attr(obj: *mut c_void, name: &'static [u8]) -> NodetreeResult {
    let Some(ops) = host_ops() else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"host ops not registered\0");
    };
    let Some(f) = ops.get_attr else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"get_attr not available\0");
    };
    unsafe { f(obj, name.as_ptr().cast::<c_char>()) }
}

/// Sets an attribute on a host object. `name` must be NUL-terminated.
pub fn set_attr(obj: *mut c_void, name: &'static [u8], val: &NodetreeVal) -> NodetreeResult {
    let Some(ops) = host_ops() else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"host ops not registered\0");
    };
    let Some(f) = ops.set_attr else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"set_attr not available\0");
    };
    unsafe { f(obj, name.as_ptr().cast::<c_char>(), val) }
}

/// Creates a new empty Python `dict`.
pub fn new_dict() -> NodetreeResult {
    let Some(ops) = host_ops() else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"host ops not registered\0");
    };
    let Some(f) = ops.new_dict else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"new_dict not available\0");
    };
    unsafe { f() }
}

/// Sets `dict[key] = val`.
pub fn dict_set(dict: *mut c_void, key: &NodetreeVal, val: &NodetreeVal) -> NodetreeResult {
    let Some(ops) = host_ops() else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"host ops not registered\0");
    };
    let Some(f) = ops.dict_set else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"dict_set not available\0");
    };
    unsafe { f(dict, key, val) }
}

/// Iterates over a Python `dict`.
pub fn dict_foreach(
    dict: *mut c_void,
    cb: NodetreeDictIterFn,
    ctx: *mut c_void,
) -> NodetreeResult {
    let Some(ops) = host_ops() else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"host ops not registered\0");
    };
    let Some(f) = ops.dict_foreach else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"dict_foreach not available\0");
    };
    unsafe { f(dict, cb, ctx) }
}

/// Creates a 2-tuple `(a, b)`.
pub fn new_tuple2(a: &NodetreeVal, b: &NodetreeVal) -> NodetreeResult {
    let Some(ops) = host_ops() else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"host ops not registered\0");
    };
    let Some(f) = ops.new_tuple2 else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"new_tuple2 not available\0");
    };
    unsafe { f(a, b) }
}

/// Extracts `(a, b)` from a 2-tuple host object.
pub fn tuple2_parts(obj: *mut c_void) -> Option<(NodetreeVal, NodetreeVal)> {
    let ops = host_ops()?;
    let f = ops.tuple2_parts?;
    let mut a = NodetreeVal::none();
    let mut b = NodetreeVal::none();
    if unsafe { f(obj, &mut a, &mut b) } {
        Some((a, b))
    } else {
        None
    }
}

/// Returns `sys.stdout`.
pub fn get_stdout() -> NodetreeResult {
    let Some(ops) = host_ops() else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"host ops not registered\0");
    };
    let Some(f) = ops.get_stdout else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"get_stdout not available\0");
    };
    unsafe { f() }
}

/// Raises a host exception object.
pub fn raise_obj(obj: *mut c_void) -> NodetreeResult {
    let Some(ops) = host_ops() else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"host ops not registered\0");
    };
    let Some(f) = ops.raise_obj else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"raise_obj not available\0");
    };
    unsafe { f(obj) }
}

/// Instantiates a registered exception type.
pub fn new_exception(type_def: &'static NodetreeTypeDef, args: &[NodetreeVal]) -> NodetreeResult {
    let Some(ops) = host_ops() else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"host ops not registered\0");
    };
    let Some(f) = ops.new_exception else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"new_exception not available\0");
    };
    unsafe { f(type_def, args.len(), args.as_ptr()) }
}

/// Extracts a borrowed `Str` or `Bytes` `NodetreeVal` from a host `str`/`bytes` object.
pub fn as_bytes_val(obj: *mut c_void) -> Option<NodetreeVal> {
    let ops = host_ops()?;
    let f = ops.as_bytes?;
    let mut out = NodetreeVal::none();
    if unsafe { f(obj, &mut out) } {
        Some(out)
    } else {
        None
    }
}

/// Drops a `NodetreeResult`'s owned `PyObj` if present (ignoring return value).
pub fn discard_result(res: NodetreeResult) -> NodetreeResult {
    if res.err != NodetreeErr::Ok {
        return res;
    }
    if res.val.tag == NodetreeValTag::PyObj && res.val.cap != 0 && !res.val.ptr.is_null() {
        drop(HostRef::from_owned(res.val.ptr));
    } else if res.val.tag == NodetreeValTag::Str && res.val.cap > 0 && !res.val.ptr.is_null() {
        unsafe {
            crate::orm::Document::nodetree_str_free(NodetreeStr {
                ptr: res.val.ptr.cast::<u8>(),
                len: res.val.len,
                cap: res.val.cap,
            });
        }
    }
    NodetreeResult::ok_none()
}
