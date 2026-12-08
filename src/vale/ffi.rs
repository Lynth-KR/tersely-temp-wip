// SPDX-License-Identifier: MIT
//! Isolates the C FFI boundary and raw buffer/session ownership for `tersely-vale`.

use std::ffi::c_int;
use std::slice;

use crate::error::{Error, Result};

#[expect(
    unsafe_code,
    reason = "Go c-archive functions are imported through an extern block and operate only on borrowed input slices and Go-allocated output buffers"
)]
unsafe extern "C" {
    fn tersely_vale_read(
        config_ptr: *const u8,
        config_len: usize,
        docs_ptr: *const u8,
        docs_len: usize,
        out_ptr: *mut *mut u8,
        out_len: *mut usize,
        err_ptr: *mut *mut u8,
        err_len: *mut usize,
    ) -> c_int;

    fn tersely_vale_structure(
        docs_ptr: *const u8,
        docs_len: usize,
        out_ptr: *mut *mut u8,
        out_len: *mut usize,
        err_ptr: *mut *mut u8,
        err_len: *mut usize,
    ) -> c_int;

    fn tersely_vale_open(
        config_ptr: *const u8,
        config_len: usize,
        handle_out: *mut u64,
        err_ptr: *mut *mut u8,
        err_len: *mut usize,
    ) -> c_int;

    fn tersely_vale_batch(
        handle: u64,
        docs_ptr: *const u8,
        docs_len: usize,
        out_ptr: *mut *mut u8,
        out_len: *mut usize,
        err_ptr: *mut *mut u8,
        err_len: *mut usize,
    ) -> c_int;

    fn tersely_vale_close(handle: u64);

    fn tersely_vale_free(ptr: *mut u8);
}

/// Owned C byte buffer allocated by Go (`C.CBytes`) and freed on drop.
pub(super) struct CBuffer {
    ptr: *mut u8,
    len: usize,
}

impl CBuffer {
    pub(super) fn as_slice(&self) -> &[u8] {
        if self.ptr.is_null() || self.len == 0 {
            &[]
        } else {
            // SAFETY: Go allocates `len` contiguous bytes via `C.CBytes` until `tersely_vale_free`.
            #[expect(unsafe_code, reason = "Go returns a valid C-allocated buffer pointer paired with its byte length")]
            unsafe {
                slice::from_raw_parts(self.ptr, self.len)
            }
        }
    }
}

impl Drop for CBuffer {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: `self.ptr` came from `C.CBytes` inside `tersely-vale-ffi`.
            #[expect(
                unsafe_code,
                reason = "Go allocates `self.ptr` and exports `tersely_vale_free` to release it once"
            )]
            unsafe {
                tersely_vale_free(self.ptr);
            }
        }
    }
}

fn read_ffi_error(context: &str, err_ptr: *mut u8, err_len: usize) -> Error {
    let err_buf = CBuffer { ptr: err_ptr, len: err_len };
    let msg = String::from_utf8_lossy(err_buf.as_slice()).trim().to_string();
    Error::vale(format!("{context}: {msg}"))
}

/// Owned opaque handle to an initialized Go `tersely-vale` session.
pub(super) struct RawSession {
    handle: u64,
}

impl RawSession {
    pub(super) fn open(ini_bytes: &[u8]) -> Result<Self> {
        let mut handle: u64 = 0;
        let mut err_ptr: *mut u8 = std::ptr::null_mut();
        let mut err_len: usize = 0;

        // SAFETY: `ini_bytes` and output pointers remain valid for the synchronous FFI call.
        #[expect(unsafe_code, reason = "borrowed config path bytes remain valid during the synchronous FFI call")]
        let rc = unsafe {
            tersely_vale_open(ini_bytes.as_ptr(), ini_bytes.len(), &raw mut handle, &raw mut err_ptr, &raw mut err_len)
        };
        if rc != 0 {
            return Err(read_ffi_error("tersely-vale failed", err_ptr, err_len));
        }
        drop(CBuffer { ptr: err_ptr, len: err_len });
        Ok(Self { handle })
    }

    pub(super) fn batch(&self, docs_json: &[u8]) -> Result<CBuffer> {
        let mut out_ptr: *mut u8 = std::ptr::null_mut();
        let mut out_len: usize = 0;
        let mut err_ptr: *mut u8 = std::ptr::null_mut();
        let mut err_len: usize = 0;

        // SAFETY: `docs_json` and output pointers address valid memory for the synchronous FFI call.
        #[expect(unsafe_code, reason = "borrowed input JSON slice remains valid during the synchronous FFI call")]
        let rc = unsafe {
            tersely_vale_batch(
                self.handle,
                docs_json.as_ptr(),
                docs_json.len(),
                &raw mut out_ptr,
                &raw mut out_len,
                &raw mut err_ptr,
                &raw mut err_len,
            )
        };
        let out_buf = CBuffer { ptr: out_ptr, len: out_len };
        if rc != 0 {
            return Err(read_ffi_error("tersely-vale failed", err_ptr, err_len));
        }
        drop(CBuffer { ptr: err_ptr, len: err_len });
        Ok(out_buf)
    }
}

impl Drop for RawSession {
    fn drop(&mut self) {
        // SAFETY: `tersely_vale_open` creates `self.handle`, and `Drop` closes it once.
        #[expect(unsafe_code, reason = "Go releases the session handle allocated by `tersely_vale_open`")]
        unsafe {
            tersely_vale_close(self.handle);
        }
    }
}

/// Runs a one-shot Vale batch read over `docs_json` using `ini_bytes`.
pub(super) fn read_once(ini_bytes: &[u8], docs_json: &[u8]) -> Result<CBuffer> {
    let mut out_ptr: *mut u8 = std::ptr::null_mut();
    let mut out_len: usize = 0;
    let mut err_ptr: *mut u8 = std::ptr::null_mut();
    let mut err_len: usize = 0;

    // SAFETY: Pointers and lengths address valid Rust slices for the duration of the FFI call.
    #[expect(unsafe_code, reason = "borrowed input byte slices remain valid during the synchronous FFI call")]
    let rc = unsafe {
        tersely_vale_read(
            ini_bytes.as_ptr(),
            ini_bytes.len(),
            docs_json.as_ptr(),
            docs_json.len(),
            &raw mut out_ptr,
            &raw mut out_len,
            &raw mut err_ptr,
            &raw mut err_len,
        )
    };
    let out_buf = CBuffer { ptr: out_ptr, len: out_len };
    if rc != 0 {
        return Err(read_ffi_error("tersely-vale failed", err_ptr, err_len));
    }
    drop(CBuffer { ptr: err_ptr, len: err_len });
    Ok(out_buf)
}

/// Runs a one-shot Vale structure analysis over `docs_json`.
pub(super) fn structure_once(docs_json: &[u8]) -> Result<CBuffer> {
    let mut out_ptr: *mut u8 = std::ptr::null_mut();
    let mut out_len: usize = 0;
    let mut err_ptr: *mut u8 = std::ptr::null_mut();
    let mut err_len: usize = 0;

    // SAFETY: Pointers and lengths address valid Rust slices for the duration of the FFI call.
    #[expect(unsafe_code, reason = "borrowed JSON byte slice remains valid during the synchronous FFI call")]
    let rc = unsafe {
        tersely_vale_structure(
            docs_json.as_ptr(),
            docs_json.len(),
            &raw mut out_ptr,
            &raw mut out_len,
            &raw mut err_ptr,
            &raw mut err_len,
        )
    };
    let out_buf = CBuffer { ptr: out_ptr, len: out_len };
    if rc != 0 {
        return Err(read_ffi_error("tersely-vale structure failed", err_ptr, err_len));
    }
    drop(CBuffer { ptr: err_ptr, len: err_len });
    Ok(out_buf)
}
