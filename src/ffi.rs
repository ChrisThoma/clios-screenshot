//! Hand-written bindings to the handful of CoreFoundation / CoreGraphics
//! calls this tool needs. Kept deliberately minimal so the crate has no
//! third-party dependencies.

#![allow(non_upper_case_globals)]

use std::ffi::c_void;

pub type CFTypeRef = *const c_void;
pub type CFArrayRef = *const c_void;
pub type CFDictionaryRef = *const c_void;
pub type CFStringRef = *const c_void;
pub type CFNumberRef = *const c_void;
pub type CFIndex = isize;
pub type Boolean = u8;
pub type CGWindowID = u32;
pub type CGWindowListOption = u32;

pub const kCGWindowListOptionAll: CGWindowListOption = 0;
pub const kCGWindowListOptionOnScreenOnly: CGWindowListOption = 1 << 0;
pub const kCGNullWindowID: CGWindowID = 0;
pub const kCFStringEncodingUTF8: u32 = 0x0800_0100;
pub const kCFNumberSInt64Type: CFIndex = 4;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    pub fn CFRelease(cf: CFTypeRef);
    pub fn CFArrayGetCount(array: CFArrayRef) -> CFIndex;
    pub fn CFArrayGetValueAtIndex(array: CFArrayRef, idx: CFIndex) -> CFTypeRef;
    pub fn CFDictionaryGetValue(dict: CFDictionaryRef, key: CFTypeRef) -> CFTypeRef;
    pub fn CFStringCreateWithBytes(
        alloc: CFTypeRef,
        bytes: *const u8,
        num_bytes: CFIndex,
        encoding: u32,
        is_external_representation: Boolean,
    ) -> CFStringRef;
    pub fn CFStringGetCString(
        string: CFStringRef,
        buffer: *mut u8,
        buffer_size: CFIndex,
        encoding: u32,
    ) -> Boolean;
    pub fn CFNumberGetValue(number: CFNumberRef, number_type: CFIndex, out: *mut c_void)
        -> Boolean;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    pub fn CGWindowListCopyWindowInfo(
        option: CGWindowListOption,
        relative_to_window: CGWindowID,
    ) -> CFArrayRef;
}

/// Owned CFString built from a Rust string, released on drop.
pub struct CFString(pub CFStringRef);

impl CFString {
    pub fn new(s: &str) -> Self {
        let string = unsafe {
            CFStringCreateWithBytes(
                std::ptr::null(),
                s.as_ptr(),
                s.len() as CFIndex,
                kCFStringEncodingUTF8,
                0,
            )
        };
        assert!(!string.is_null(), "CFStringCreateWithBytes failed");
        CFString(string)
    }
}

impl Drop for CFString {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}

/// Copy a borrowed CFString into a Rust String. Returns None for null refs or
/// strings that exceed the buffer (window metadata never legitimately does).
pub fn cfstring_to_string(string: CFStringRef) -> Option<String> {
    if string.is_null() {
        return None;
    }
    let mut buf = [0u8; 1024];
    let ok = unsafe {
        CFStringGetCString(
            string,
            buf.as_mut_ptr(),
            buf.len() as CFIndex,
            kCFStringEncodingUTF8,
        )
    };
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8(buf[..len].to_vec()).ok()
}

/// Read a borrowed CFNumber as i64. Returns None for null refs.
pub fn cfnumber_to_i64(number: CFNumberRef) -> Option<i64> {
    if number.is_null() {
        return None;
    }
    let mut value: i64 = 0;
    let ok = unsafe {
        CFNumberGetValue(
            number,
            kCFNumberSInt64Type,
            &mut value as *mut i64 as *mut c_void,
        )
    };
    (ok != 0).then_some(value)
}
