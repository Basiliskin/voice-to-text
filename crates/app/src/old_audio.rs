use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertSecondButtonReturn, NSAlertStyle, NSApplication};
use objc2_foundation::NSString;
use voice_to_text_adapters::{FileStore, OldAudio};

/// Shows exactly what would be deleted, and deletes it only if the user agrees.
pub fn offer_to_delete(main_thread: MainThreadMarker, store: &FileStore, old: &[OldAudio]) {
    if old.is_empty() || !confirmed(main_thread, old) {
        return;
    }
    if let Err(error) = old.iter().try_for_each(|audio| store.delete_audio(&audio.folder)) {
        let alert = NSAlert::new(main_thread);
        alert.setMessageText(&NSString::from_str("Some audio was not deleted"));
        alert.setInformativeText(&NSString::from_str(&format!("{error:#}")));
        alert.runModal();
    }
}

fn confirmed(main_thread: MainThreadMarker, old: &[OldAudio]) -> bool {
    let alert = NSAlert::new(main_thread);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(&title(old.len())));
    alert.setInformativeText(&NSString::from_str(&details(old)));
    // The first button is the one that Return presses.
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    alert.addButtonWithTitle(&NSString::from_str("Delete Audio")).setHasDestructiveAction(true);
    #[allow(deprecated)] // the replacement does not bring a menu bar app to the front
    NSApplication::sharedApplication(main_thread).activateIgnoringOtherApps(true);
    alert.runModal() == NSAlertSecondButtonReturn
}

fn title(meetings: usize) -> String {
    match meetings {
        1 => "Delete the audio of 1 old meeting?".into(),
        n => format!("Delete the audio of {n} old meetings?"),
    }
}

fn details(old: &[OldAudio]) -> String {
    const SHOWN: usize = 12;
    let mut text = String::from("Transcripts and summaries stay. The audio cannot be recovered.\n\n");
    for audio in old.iter().take(SHOWN) {
        text += &format!("{audio}\n");
    }
    if old.len() > SHOWN {
        text += &format!("and {} more\n", old.len() - SHOWN);
    }
    text
}
