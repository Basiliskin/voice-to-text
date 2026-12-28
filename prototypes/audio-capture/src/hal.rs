//! Core Audio calls. All `unsafe` of the prototype lives here.

use anyhow::{Context, Result, bail, ensure};
use block2::RcBlock;
use objc2::{AnyThread, rc::Retained, runtime::{AnyObject, Bool}};
use objc2_av_foundation::{AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_audio::*;
use objc2_core_audio_types::{AudioBufferList, AudioTimeStamp};
use objc2_core_foundation::{CFDictionary, CFRetained, CFString};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use std::{
    ffi::{CStr, c_void},
    ptr::{NonNull, null},
    sync::{atomic::{AtomicU64, Ordering::Relaxed}, mpsc},
    time::Duration,
};

const SYSTEM: AudioObjectID = 1; // kAudioObjectSystemObject

pub struct Process {
    pub object: AudioObjectID,
    pub pid: i32,
    pub bundle_id: String,
    pub uses_input: bool,
    pub uses_output: bool,
}

fn check(status: i32, what: &str) -> Result<()> {
    if status != 0 {
        let code = String::from_utf8_lossy(&status.to_be_bytes()).into_owned();
        bail!("{what} failed: {status} ({code:?})");
    }
    Ok(())
}

fn address(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: 0 }
}

/// Reads a property as raw `T`s. `T` must be the plain C type of that property.
unsafe fn read<T: Copy>(object: AudioObjectID, selector: u32) -> Result<Vec<T>> {
    let addr = address(selector, kAudioObjectPropertyScopeGlobal);
    let mut size = 0u32;
    unsafe {
        check(
            AudioObjectGetPropertyDataSize(object, NonNull::from(&addr), 0, null(), NonNull::from(&mut size)),
            "property size",
        )?;
        let mut out = Vec::<T>::with_capacity(size as usize / size_of::<T>());
        if size > 0 {
            let data = NonNull::new(out.as_mut_ptr().cast::<c_void>()).unwrap();
            check(
                AudioObjectGetPropertyData(object, NonNull::from(&addr), 0, null(), NonNull::from(&mut size), data),
                "property data",
            )?;
            out.set_len(size as usize / size_of::<T>());
        }
        Ok(out)
    }
}

fn read_one<T: Copy>(object: AudioObjectID, selector: u32) -> Result<T> {
    unsafe { read::<T>(object, selector)? }.first().copied().context("empty property")
}

fn read_string(object: AudioObjectID, selector: u32) -> Result<String> {
    let raw: *const CFString = read_one(object, selector)?;
    let raw = NonNull::new(raw.cast_mut()).context("null string")?;
    // Core Audio hands over ownership of CFString properties.
    Ok(unsafe { CFRetained::from_raw(raw) }.to_string())
}

pub fn processes() -> Result<Vec<Process>> {
    let objects: Vec<AudioObjectID> = unsafe { read(SYSTEM, kAudioHardwarePropertyProcessObjectList)? };
    // A process can exit while we list; skip it.
    Ok(objects
        .into_iter()
        .filter_map(|object| {
            Some(Process {
                object,
                pid: read_one(object, kAudioProcessPropertyPID).ok()?,
                bundle_id: read_string(object, kAudioProcessPropertyBundleID).unwrap_or_default(),
                uses_input: read_one::<u32>(object, kAudioProcessPropertyIsRunningInput).ok()? != 0,
                uses_output: read_one::<u32>(object, kAudioProcessPropertyIsRunningOutput).ok()? != 0,
            })
        })
        .collect())
}

/// Shows the system prompt the first time, then returns the stored answer.
pub fn request_microphone() -> &'static str {
    let (tx, rx) = mpsc::channel();
    let handler = RcBlock::new(move |granted: Bool| {
        let _ = tx.send(granted.as_bool());
    });
    unsafe {
        let Some(audio) = AVMediaTypeAudio else { return "unavailable" };
        AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &handler);
    }
    match rx.recv_timeout(Duration::from_secs(120)) {
        Ok(true) => "granted",
        Ok(false) => "DENIED",
        Err(_) => "no answer",
    }
}

#[derive(Default)]
struct Counters {
    callbacks: AtomicU64,
    gaps: AtomicU64,
    dropped: AtomicU64,
}

pub struct Stats {
    pub callbacks: u64,
    pub gaps: u64,
    pub dropped: u64,
}

struct CallbackState {
    ring: rtrb::Producer<[f32; 2]>,
    counters: std::sync::Arc<Counters>,
    next_sample_time: Option<f64>,
}

pub struct Capture {
    pub sample_rate: f64,
    pub input_name: String,
    pub layout: String,
    ring: rtrb::Consumer<[f32; 2]>,
    counters: std::sync::Arc<Counters>,
    tap: AudioObjectID,
    device: AudioObjectID,
    io_proc: AudioDeviceIOProcID,
    state: *mut CallbackState,
}

impl Capture {
    /// `None` taps every process.
    pub fn start(targets: Option<&[AudioObjectID]>) -> Result<Self> {
        let input: AudioObjectID = read_one(SYSTEM, kAudioHardwarePropertyDefaultInputDevice)?;
        ensure!(input != 0, "no input device");
        let input_uid = read_string(input, kAudioDevicePropertyDeviceUID)?;
        let input_name = read_string(input, kAudioObjectPropertyName)?;

        let (producer, consumer) = rtrb::RingBuffer::new(48_000 * 10);
        let counters = std::sync::Arc::new(Counters::default());
        // Built first and filled step by step, so Drop cleans up after any failure.
        let mut this = Self {
            sample_rate: 0.0,
            input_name,
            layout: String::new(),
            ring: consumer,
            counters: counters.clone(),
            tap: 0,
            device: 0,
            io_proc: None,
            state: std::ptr::null_mut(),
        };

        let numbers: Vec<_> = targets.unwrap_or(&[]).iter().map(|id| NSNumber::new_u32(*id)).collect();
        let numbers = NSArray::from_retained_slice(&numbers);
        unsafe {
            let description = match targets {
                Some(_) => CATapDescription::initMonoMixdownOfProcesses(CATapDescription::alloc(), &numbers),
                None => CATapDescription::initMonoGlobalTapButExcludeProcesses(CATapDescription::alloc(), &numbers),
            };
            description.setPrivate(true);
            check(AudioHardwareCreateProcessTap(Some(&description), &mut this.tap), "create tap")?;
        }
        let tap_uid = read_string(this.tap, kAudioTapPropertyUID)?;

        let sub_device = dict(&[(kAudioSubDeviceUIDKey, string(&input_uid))]);
        let sub_tap = dict(&[
            (kAudioSubTapUIDKey, string(&tap_uid)),
            (kAudioSubTapDriftCompensationKey, number(1)),
        ]);
        let aggregate = dict(&[
            (kAudioAggregateDeviceNameKey, string("voice-to-text prototype")),
            (kAudioAggregateDeviceUIDKey, string(&format!("voice-to-text-prototype-{}", std::process::id()))),
            (kAudioAggregateDeviceIsPrivateKey, number(1)),
            (kAudioAggregateDeviceMainSubDeviceKey, string(&input_uid)),
            (kAudioAggregateDeviceSubDeviceListKey, list(sub_device)),
            (kAudioAggregateDeviceTapListKey, list(sub_tap)),
        ]);
        unsafe {
            // NSDictionary and CFDictionary are toll-free bridged.
            let cf = &*Retained::as_ptr(&aggregate).cast::<CFDictionary>();
            check(AudioHardwareCreateAggregateDevice(cf, NonNull::from(&mut this.device)), "create aggregate device")?;
        }
        this.sample_rate = read_one(this.device, kAudioDevicePropertyNominalSampleRate)?;
        this.layout = input_layout(this.device)?;

        this.state = Box::into_raw(Box::new(CallbackState { ring: producer, counters, next_sample_time: None }));
        unsafe {
            check(
                AudioDeviceCreateIOProcID(this.device, Some(on_audio), this.state.cast(), NonNull::from(&mut this.io_proc)),
                "create io proc",
            )?;
            check(AudioDeviceStart(this.device, this.io_proc), "start device")?;
        }
        Ok(this)
    }

    pub fn pop(&mut self) -> Option<[f32; 2]> {
        self.ring.pop().ok()
    }

    pub fn stop(self) -> Stats {
        Stats {
            callbacks: self.counters.callbacks.load(Relaxed),
            gaps: self.counters.gaps.load(Relaxed),
            dropped: self.counters.dropped.load(Relaxed),
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            if self.io_proc.is_some() {
                AudioDeviceStop(self.device, self.io_proc);
                AudioDeviceDestroyIOProcID(self.device, self.io_proc);
            }
            if self.device != 0 {
                AudioHardwareDestroyAggregateDevice(self.device);
            }
            if self.tap != 0 {
                AudioHardwareDestroyProcessTap(self.tap);
            }
            // Safe only now: the callback can no longer run.
            if !self.state.is_null() {
                drop(Box::from_raw(self.state));
            }
        }
    }
}

/// Real-time thread: no locks, no allocation, no I/O.
unsafe extern "C-unwind" fn on_audio(
    _device: AudioObjectID,
    _now: NonNull<AudioTimeStamp>,
    input: NonNull<AudioBufferList>,
    input_time: NonNull<AudioTimeStamp>,
    _output: NonNull<AudioBufferList>,
    _output_time: NonNull<AudioTimeStamp>,
    client: *mut c_void,
) -> i32 {
    unsafe {
        let state = &mut *client.cast::<CallbackState>();
        let list = input.as_ref();
        let buffers = std::slice::from_raw_parts(list.mBuffers.as_ptr(), list.mNumberBuffers as usize);
        state.counters.callbacks.fetch_add(1, Relaxed);
        // Sub-devices come first and taps last; anything else is not our layout.
        let [mic, .., tap] = buffers else { return 0 };
        let samples = |b: &objc2_core_audio_types::AudioBuffer| {
            let len = b.mDataByteSize as usize / size_of::<f32>();
            if b.mData.is_null() { &[][..] } else { std::slice::from_raw_parts(b.mData.cast::<f32>(), len) }
        };
        let (mic_ch, tap_ch) = (mic.mNumberChannels.max(1) as usize, tap.mNumberChannels.max(1) as usize);
        let mean = |frame: &[f32]| frame.iter().sum::<f32>() / frame.len() as f32;

        let mut frames = 0u32;
        for (m, t) in samples(mic).chunks_exact(mic_ch).zip(samples(tap).chunks_exact(tap_ch)) {
            if state.ring.push([mean(m), mean(t)]).is_err() {
                state.counters.dropped.fetch_add(1, Relaxed);
            }
            frames += 1;
        }
        let time = input_time.as_ref().mSampleTime;
        if state.next_sample_time.is_some_and(|expected| (expected - time).abs() > 1.0) {
            state.counters.gaps.fetch_add(1, Relaxed);
        }
        state.next_sample_time = Some(time + frames as f64);
    }
    0
}

/// Channels per input stream, for example "[1, 1]" for a mono mic plus a mono tap.
fn input_layout(device: AudioObjectID) -> Result<String> {
    let addr = address(kAudioDevicePropertyStreamConfiguration, kAudioObjectPropertyScopeInput);
    let mut size = 0u32;
    unsafe {
        check(
            AudioObjectGetPropertyDataSize(device, NonNull::from(&addr), 0, null(), NonNull::from(&mut size)),
            "stream layout size",
        )?;
        let mut raw = vec![0u64; (size as usize).div_ceil(8).max(4)]; // u64 for alignment
        let data = NonNull::new(raw.as_mut_ptr().cast::<c_void>()).unwrap();
        check(
            AudioObjectGetPropertyData(device, NonNull::from(&addr), 0, null(), NonNull::from(&mut size), data),
            "stream layout",
        )?;
        let list = raw.as_ptr().cast::<AudioBufferList>();
        let first = std::ptr::addr_of!((*list).mBuffers).cast::<objc2_core_audio_types::AudioBuffer>();
        let channels: Vec<u32> =
            (0..(*list).mNumberBuffers as usize).map(|i| (*first.add(i)).mNumberChannels).collect();
        Ok(format!("{channels:?}"))
    }
}

type Object = Retained<AnyObject>;

fn string(s: &str) -> Object {
    NSString::from_str(s).into()
}

fn number(n: i32) -> Object {
    NSNumber::new_i32(n).into()
}

fn list(item: Retained<NSDictionary<NSString, AnyObject>>) -> Object {
    NSArray::from_retained_slice(&[item]).into()
}

fn dict(entries: &[(&CStr, Object)]) -> Retained<NSDictionary<NSString, AnyObject>> {
    let keys: Vec<_> = entries.iter().map(|(k, _)| NSString::from_str(k.to_str().unwrap())).collect();
    let keys: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
    let values: Vec<_> = entries.iter().map(|(_, v)| v.clone()).collect();
    NSDictionary::from_retained_objects(&keys, &values)
}
