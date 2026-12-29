use anyhow::{Result, anyhow, ensure};
use global_hotkey::{
    Error, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{HotKey, Modifiers},
};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::NSApplication;

/// Toggles recording from any app until the result is dropped. `None` when switched off.
pub fn register(keys: &str) -> Result<Option<GlobalHotKeyManager>> {
    if keys.trim().is_empty() {
        return Ok(None);
    }
    let hotkey = parse(keys)?;
    let manager = GlobalHotKeyManager::new()?;
    manager.register(hotkey).map_err(|error| match error {
        Error::AlreadyRegistered(_) => anyhow!("Hotkey {keys} is used by another app"),
        error => anyhow!("Hotkey {keys} does not work: {error}"),
    })?;
    GlobalHotKeyEvent::set_event_handler(Some(|event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed
            && let Some(main_thread) = MainThreadMarker::new()
        {
            // Without a target it reaches the app's delegate, like the menu item.
            let app = NSApplication::sharedApplication(main_thread);
            unsafe { app.sendAction_to_from(sel!(toggleRecording:), None, None) };
        }
    }));
    Ok(Some(manager))
}

fn parse(keys: &str) -> Result<HotKey> {
    let hotkey: HotKey = keys.parse().map_err(|_| anyhow!("Hotkey {keys} is not valid"))?;
    // Otherwise a plain letter could no longer be typed anywhere.
    let modifiers = Modifiers::CONTROL | Modifiers::ALT | Modifiers::META;
    ensure!(hotkey.mods.intersects(modifiers), "Hotkey {keys} needs Ctrl, Alt or Cmd");
    Ok(hotkey)
}

#[cfg(test)]
mod tests {
    use super::*;
    use voice_to_text_core::Config;

    #[test]
    fn only_accepts_keys_that_do_not_block_typing() {
        assert!(parse(&Config::default().hotkey).is_ok());
        for keys in ["R", "Shift+R", "Ctrl+Nonsense", "Ctrl+"] {
            assert!(parse(keys).is_err(), "{keys}");
        }
    }
}
