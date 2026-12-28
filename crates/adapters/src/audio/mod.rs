//! Records through Core Audio.

mod microphone_permission;
mod property;
mod stream;

use anyhow::Result;
use objc2_core_audio::*;
use property::{SYSTEM, get, get_string, get_vec};
use voice_to_text_core::{AudioCapture, AudioProcess, CaptureStream, Source};

pub struct CoreAudio;

impl AudioCapture for CoreAudio {
    fn processes(&self) -> Result<Vec<AudioProcess>> {
        Ok(process_objects()?
            .into_iter()
            .map(|(object, bundle_id)| AudioProcess {
                bundle_id,
                // A process can exit while we ask; then it uses nothing.
                uses_microphone: get::<u32>(object, kAudioProcessPropertyIsRunningInput).is_ok_and(|v| v != 0),
            })
            .collect())
    }

    fn open(&self, source: &Source) -> Result<Box<dyn CaptureStream>> {
        microphone_permission::ensure()?;
        Ok(Box::new(stream::Stream::open(source.clone())?))
    }
}

/// Every process known to Core Audio, with its bundle ID.
fn process_objects() -> Result<Vec<(AudioObjectID, String)>> {
    let objects: Vec<AudioObjectID> = get_vec(SYSTEM, kAudioHardwarePropertyProcessObjectList)?;
    Ok(objects
        .into_iter()
        .filter_map(|object| Some((object, get_string(object, kAudioProcessPropertyBundleID).ok()?)))
        .collect())
}
