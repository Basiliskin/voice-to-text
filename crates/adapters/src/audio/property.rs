//! Typed access to Core Audio object properties.

use anyhow::{Context, Result, bail};
use objc2_core_audio::*;
use objc2_core_foundation::{CFRetained, CFString};
use std::{
    ffi::c_void,
    ptr::{NonNull, null},
};

pub const SYSTEM: AudioObjectID = kAudioObjectSystemObject as AudioObjectID;

/// Types Core Audio returns as plain bytes, for which every bit pattern is valid.
pub trait Plain: Copy {}
impl Plain for u32 {}
impl Plain for f64 {}

pub fn check(status: i32, what: &str) -> Result<()> {
    if status != 0 {
        bail!("cannot {what} (Core Audio error {status}, {:?})", String::from_utf8_lossy(&status.to_be_bytes()));
    }
    Ok(())
}

pub fn get_vec<T: Plain>(object: AudioObjectID, selector: u32) -> Result<Vec<T>> {
    // Safety: `Plain` types accept any bytes.
    unsafe { read(object, selector) }
}

pub fn get<T: Plain>(object: AudioObjectID, selector: u32) -> Result<T> {
    get_vec(object, selector)?.first().copied().context("empty Core Audio property")
}

pub fn get_string(object: AudioObjectID, selector: u32) -> Result<String> {
    // Safety: the caller passes a selector whose value is a CFString, which we then own.
    unsafe {
        let values: Vec<*mut CFString> = read(object, selector)?;
        let value = values.first().copied().and_then(NonNull::new).context("empty Core Audio string")?;
        Ok(CFRetained::from_raw(value).to_string())
    }
}

/// Changes which processes an existing tap records, without interrupting it.
pub fn set_tap_description(tap: AudioObjectID, description: &CATapDescription) -> Result<()> {
    let address = global(kAudioTapPropertyDescription);
    let pointer: *const CATapDescription = description;
    unsafe {
        check(
            AudioObjectSetPropertyData(
                tap,
                NonNull::from(&address),
                0,
                null(),
                size_of_val(&pointer) as u32,
                NonNull::from(&pointer).cast(),
            ),
            "update the recorded processes",
        )
    }
}

fn global(selector: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: 0 }
}

unsafe fn read<T: Copy>(object: AudioObjectID, selector: u32) -> Result<Vec<T>> {
    let address = global(selector);
    let mut size = 0u32;
    unsafe {
        check(
            AudioObjectGetPropertyDataSize(object, NonNull::from(&address), 0, null(), NonNull::from(&mut size)),
            "read an audio property size",
        )?;
        let mut values = Vec::<T>::with_capacity(size as usize / size_of::<T>());
        if size == 0 {
            return Ok(values);
        }
        let data = NonNull::new_unchecked(values.as_mut_ptr().cast::<c_void>());
        check(
            AudioObjectGetPropertyData(object, NonNull::from(&address), 0, null(), NonNull::from(&mut size), data),
            "read an audio property",
        )?;
        values.set_len(size as usize / size_of::<T>());
        Ok(values)
    }
}
