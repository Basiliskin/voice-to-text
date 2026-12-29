use anyhow::{Result, ensure};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_io_kit::{
    IOPSCopyPowerSourcesInfo, IOPSCopyPowerSourcesList, IOPSGetPowerSourceDescription, IOPSGetProvidingPowerSourceType,
};
use std::ffi::CStr;
use voice_to_text_core::Conditions;

pub fn current_conditions() -> Result<Conditions> {
    // What `memory_pressure` shows as free. Unlike the count of unused pages, it
    // includes memory that macOS can take back at once, such as cached files.
    let free_percent: u32 = system_value(c"kern.memorystatus_level")?;
    let total: u64 = system_value(c"hw.memsize")?;
    let free_memory_gb = total as f64 / f64::from(1 << 30) * f64::from(free_percent) / 100.0;
    Ok(Conditions { free_memory_gb, battery_percent: battery_in_use() })
}

/// Whole numbers only: every bit pattern must be a valid `T`.
fn system_value<T: Copy + Default + Into<u64>>(name: &CStr) -> Result<T> {
    let mut value = T::default();
    let mut size = size_of::<T>();
    // SAFETY: the system writes at most `size` bytes into `value`.
    let status =
        unsafe { libc::sysctlbyname(name.as_ptr(), (&raw mut value).cast(), &mut size, std::ptr::null_mut(), 0) };
    ensure!(status == 0 && size == size_of::<T>(), "cannot read {}", name.to_string_lossy());
    Ok(value)
}

/// Charge of the battery the Mac is running on. `None` while plugged in or without a battery.
fn battery_in_use() -> Option<u8> {
    let info = IOPSCopyPowerSourcesInfo()?;
    // SAFETY: `info` comes from the matching call and outlives everything read from it.
    unsafe {
        if IOPSGetProvidingPowerSourceType(Some(&info))?.to_string() != "Battery Power" {
            return None;
        }
        let sources = IOPSCopyPowerSourcesList(Some(&info))?;
        let source = (sources.count() > 0).then(|| sources.value_at_index(0).cast::<CFType>())?;
        let description = IOPSGetPowerSourceDescription(Some(&info), source.as_ref())?;
        percent(&description)
    }
}

fn percent(description: &CFDictionary) -> Option<u8> {
    // SAFETY: descriptions of power sources have text keys and property list values.
    let description = unsafe { description.cast_unchecked::<CFString, CFType>() };
    let number = |key: &'static str| -> Option<i64> {
        let value: CFRetained<CFType> = description.get(&CFString::from_static_str(key))?;
        value.downcast_ref::<CFNumber>()?.as_i64()
    };
    let (charge, full) = (number("Current Capacity")?, number("Max Capacity")?);
    u8::try_from(charge * 100 / full.max(1)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_plausible_values() {
        let conditions = current_conditions().unwrap();
        assert!(conditions.free_memory_gb > 0.0 && conditions.free_memory_gb < 2048.0);
        assert!(conditions.battery_percent.is_none_or(|percent| percent <= 100));
    }

    #[test]
    fn charge_is_relative_to_the_maximum() {
        let description = |charge, full| {
            let keys = [CFString::from_static_str("Current Capacity"), CFString::from_static_str("Max Capacity")];
            let values = [CFNumber::new_i64(charge), CFNumber::new_i64(full)];
            CFDictionary::from_slices(&[&*keys[0], &*keys[1]], &[&*values[0], &*values[1]])
        };
        assert_eq!(percent(description(79, 100).as_opaque()), Some(79));
        assert_eq!(percent(description(2000, 4000).as_opaque()), Some(50));
    }
}
