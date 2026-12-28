use anyhow::{Context, Result, bail};
use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use std::sync::mpsc;

/// Asks the user the first time. Waits for the answer, so never call it on the main thread.
pub fn ensure() -> Result<()> {
    let audio = unsafe { AVMediaTypeAudio }.context("audio is unavailable")?;
    let mut granted = unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) };
    if granted == AVAuthorizationStatus::NotDetermined {
        let (tx, rx) = mpsc::channel();
        let handler = RcBlock::new(move |_: Bool| {
            let _ = tx.send(());
        });
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &handler) };
        rx.recv()?;
        granted = unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) };
    }
    if granted != AVAuthorizationStatus::Authorized {
        bail!("Microphone access is off. Allow it in System Settings > Privacy & Security > Microphone");
    }
    Ok(())
}
