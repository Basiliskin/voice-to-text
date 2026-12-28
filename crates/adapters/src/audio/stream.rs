//! One private aggregate device holds the microphone and a tap on the Meeting App,
//! so a single callback delivers both on the same clock.

use super::{
    process_objects,
    property::{SYSTEM, check, get, get_string, set_tap_description},
};
use anyhow::{Result, ensure};
use objc2::{AnyThread, rc::Retained, runtime::AnyObject};
use objc2_core_audio::*;
use objc2_core_audio_types::{AudioBuffer, AudioBufferList, AudioTimeStamp};
use objc2_core_foundation::CFDictionary;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use std::{
    ffi::{CStr, c_void},
    ptr::{NonNull, null_mut},
    sync::atomic::{AtomicU32, Ordering},
};
use voice_to_text_core::{CaptureStream, Frame, Source};

/// Enough to survive a long stall of the reading thread.
const BUFFER_SECONDS: usize = 10;

pub struct Stream {
    source: Source,
    sample_rate: f64,
    microphone: AudioObjectID,
    description: Retained<CATapDescription>,
    tapped: Vec<AudioObjectID>,
    frames: rtrb::Consumer<Frame>,
    // Core Audio objects, released in `drop`. Zero or null means not created.
    tap: AudioObjectID,
    device: AudioObjectID,
    callback: AudioDeviceIOProcID,
    producer: *mut rtrb::Producer<Frame>,
}

impl Stream {
    pub fn open(source: Source) -> Result<Self> {
        let microphone = default_microphone()?;
        let microphone_uid = get_string(microphone, kAudioDevicePropertyDeviceUID)?;
        let tapped = processes_of(&source)?;
        let description = unsafe {
            let numbers = numbers(&tapped);
            let description = match source {
                Source::App(_) => CATapDescription::initMonoMixdownOfProcesses(CATapDescription::alloc(), &numbers),
                Source::AllSound => {
                    CATapDescription::initMonoGlobalTapButExcludeProcesses(CATapDescription::alloc(), &numbers)
                }
            };
            description.setPrivate(true);
            description
        };
        // Built first and filled step by step, so `drop` cleans up after any failure.
        let mut this = Self {
            source,
            sample_rate: 0.0,
            microphone,
            description,
            tapped,
            frames: rtrb::RingBuffer::new(1).1,
            tap: 0,
            device: 0,
            callback: None,
            producer: null_mut(),
        };
        unsafe {
            check(AudioHardwareCreateProcessTap(Some(&this.description), &mut this.tap), "record the sound of apps")?;
            let aggregate = aggregate_description(&microphone_uid, &get_string(this.tap, kAudioTapPropertyUID)?);
            // NSDictionary and CFDictionary are toll-free bridged.
            let aggregate = &*Retained::as_ptr(&aggregate).cast::<CFDictionary>();
            check(
                AudioHardwareCreateAggregateDevice(aggregate, NonNull::from(&mut this.device)),
                "combine the audio devices",
            )?;
        }
        this.sample_rate = get(this.device, kAudioDevicePropertyNominalSampleRate)?;
        ensure!(this.sample_rate >= 8_000.0, "the microphone reports a sample rate of {}", this.sample_rate);

        let (producer, consumer) = rtrb::RingBuffer::new(this.sample_rate as usize * BUFFER_SECONDS);
        this.frames = consumer;
        this.producer = Box::into_raw(Box::new(producer));
        unsafe {
            check(
                AudioDeviceCreateIOProcID(
                    this.device,
                    Some(on_audio),
                    this.producer.cast(),
                    NonNull::from(&mut this.callback),
                ),
                "connect to the audio devices",
            )?;
            check(AudioDeviceStart(this.device, this.callback), "start the audio devices")?;
        }
        Ok(this)
    }

    fn follow_processes(&mut self) -> Result<()> {
        let current = processes_of(&self.source)?;
        // When the app quits, keep the old tap: there is nothing better to record.
        if !current.is_empty() && current != self.tapped {
            unsafe { self.description.setProcesses(&numbers(&current)) };
            set_tap_description(self.tap, &self.description)?;
            self.tapped = current;
        }
        Ok(())
    }
}

impl CaptureStream for Stream {
    fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    fn read(&mut self, into: &mut Vec<Frame>) {
        while let Ok(frame) = self.frames.pop() {
            into.push(frame);
        }
    }

    fn refresh(&mut self) -> bool {
        default_microphone().is_ok_and(|m| m == self.microphone)
            && get::<f64>(self.device, kAudioDevicePropertyNominalSampleRate).is_ok_and(|r| r == self.sample_rate)
            && self.follow_processes().is_ok()
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            if self.callback.is_some() {
                AudioDeviceStop(self.device, self.callback);
                AudioDeviceDestroyIOProcID(self.device, self.callback);
            }
            if self.device != 0 {
                AudioHardwareDestroyAggregateDevice(self.device);
            }
            if self.tap != 0 {
                AudioHardwareDestroyProcessTap(self.tap);
            }
            // Only now can the callback no longer run.
            if !self.producer.is_null() {
                drop(Box::from_raw(self.producer));
            }
        }
    }
}

/// Runs on the real-time audio thread: no locks, no allocation, no input or output.
unsafe extern "C-unwind" fn on_audio(
    _device: AudioObjectID,
    _now: NonNull<AudioTimeStamp>,
    input: NonNull<AudioBufferList>,
    _input_time: NonNull<AudioTimeStamp>,
    _output: NonNull<AudioBufferList>,
    _output_time: NonNull<AudioTimeStamp>,
    producer: *mut c_void,
) -> i32 {
    unsafe {
        let producer = &mut *producer.cast::<rtrb::Producer<Frame>>();
        let list = input.as_ptr();
        // The list has a variable length, so it must not be read through its one-element array type.
        let first = (&raw const (*list).mBuffers).cast::<AudioBuffer>();
        let buffers = std::slice::from_raw_parts(first, (*list).mNumberBuffers as usize);
        // The microphone's streams come first and the tap last.
        let [microphone, .., tap] = buffers else { return 0 };
        for (me, others) in mono(microphone).zip(mono(tap)) {
            // When full, the reader has been stuck for seconds; dropping is all we can do.
            let _ = producer.push(Frame { me, others });
        }
    }
    0
}

/// The channels of a buffer averaged into one.
unsafe fn mono(buffer: &AudioBuffer) -> impl Iterator<Item = f32> {
    let channels = buffer.mNumberChannels.max(1) as usize;
    let samples: &[f32] = if buffer.mData.is_null() {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(buffer.mData.cast(), buffer.mDataByteSize as usize / size_of::<f32>()) }
    };
    samples.chunks_exact(channels).map(move |frame| frame.iter().sum::<f32>() / channels as f32)
}

fn default_microphone() -> Result<AudioObjectID> {
    let device = get(SYSTEM, kAudioHardwarePropertyDefaultInputDevice)?;
    ensure!(device != 0, "no microphone is connected");
    Ok(device)
}

/// The processes to record, or to leave out when recording all sound (none).
fn processes_of(source: &Source) -> Result<Vec<AudioObjectID>> {
    let Source::App(app) = source else { return Ok(vec![]) };
    let mut objects: Vec<_> = process_objects()?
        .into_iter()
        .filter(|(_, bundle_id)| bundle_id.starts_with(&app.bundle_prefix))
        .map(|(object, _)| object)
        .collect();
    objects.sort_unstable();
    Ok(objects)
}

type Object = Retained<AnyObject>;
type Dictionary = Retained<NSDictionary<NSString, AnyObject>>;

fn aggregate_description(microphone_uid: &str, tap_uid: &str) -> Dictionary {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let uid = format!("voice-to-text-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed));
    let microphone = dictionary(&[(kAudioSubDeviceUIDKey, string(microphone_uid))]);
    let tap = dictionary(&[(kAudioSubTapUIDKey, string(tap_uid)), (kAudioSubTapDriftCompensationKey, yes())]);
    dictionary(&[
        (kAudioAggregateDeviceNameKey, string("voice-to-text")),
        (kAudioAggregateDeviceUIDKey, string(&uid)),
        (kAudioAggregateDeviceIsPrivateKey, yes()),
        (kAudioAggregateDeviceMainSubDeviceKey, string(microphone_uid)),
        (kAudioAggregateDeviceSubDeviceListKey, NSArray::from_retained_slice(&[microphone]).into()),
        (kAudioAggregateDeviceTapListKey, NSArray::from_retained_slice(&[tap]).into()),
    ])
}

fn dictionary(entries: &[(&CStr, Object)]) -> Dictionary {
    let keys: Vec<_> = entries.iter().map(|(key, _)| NSString::from_str(&key.to_string_lossy())).collect();
    let keys: Vec<&NSString> = keys.iter().map(|key| &**key).collect();
    let values: Vec<_> = entries.iter().map(|(_, value)| value.clone()).collect();
    NSDictionary::from_retained_objects(&keys, &values)
}

fn string(s: &str) -> Object {
    NSString::from_str(s).into()
}

fn yes() -> Object {
    NSNumber::new_i32(1).into()
}

fn numbers(objects: &[AudioObjectID]) -> Retained<NSArray<NSNumber>> {
    let numbers: Vec<_> = objects.iter().map(|id| NSNumber::new_u32(*id)).collect();
    NSArray::from_retained_slice(&numbers)
}
