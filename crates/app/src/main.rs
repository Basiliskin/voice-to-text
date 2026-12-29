//! Menu bar app. The menu only shows the recorder's state and passes on clicks.

mod hotkey;
mod interval;
mod menu_bar;
mod old_audio;
mod processor;
mod prompt;
mod recorder;

fn main() -> anyhow::Result<()> {
    menu_bar::run(recorder::Recorder::new(voice_to_text_adapters::load_config()?))
}
