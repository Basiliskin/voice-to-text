use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained, runtime::AnyObject, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSColor, NSFont, NSLayoutAttribute, NSPanel, NSScreen, NSStackView,
    NSStatusWindowLevel, NSTextField, NSUserInterfaceLayoutOrientation, NSView, NSWindowAnimationBehavior,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSEdgeInsets, NSPoint, NSRect, NSSize, NSString};
use voice_to_text_core::MeetingApp;

const MARGIN: f64 = 18.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Question {
    Start(MeetingApp),
    Stop(MeetingApp),
}

impl Question {
    /// Title, explanation, and the buttons for yes and no.
    fn texts(&self) -> [String; 4] {
        match self {
            Self::Start(app) => [
                format!("Record this {} meeting?", app.name),
                "Tell the others before you record.".into(),
                "Record".into(),
                "Not Now".into(),
            ],
            Self::Stop(app) => [
                format!("{} stopped using the microphone", app.name),
                "Recording stops in a minute if you do not answer.".into(),
                "Stop Recording".into(),
                "Keep Recording".into(),
            ],
        }
    }
}

/// A small window in the corner of the screen. It does not take the keyboard away from
/// the meeting, and unlike a notification it needs no permission.
pub struct Prompt {
    panel: Retained<NSPanel>,
    question: Question,
}

impl Prompt {
    /// Clicks are sent to `target` as `answerYes:` and `answerNo:`, which it must have.
    pub fn show(main_thread: MainThreadMarker, question: Question, target: &AnyObject) -> Self {
        let [title, explanation, yes, no] = question.texts().map(|text| NSString::from_str(&text));
        let title = NSTextField::labelWithString(&title, main_thread);
        title.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
        let explanation = NSTextField::labelWithString(&explanation, main_thread);
        explanation.setTextColor(Some(&NSColor::secondaryLabelColor()));
        // SAFETY: the target has both actions, see above, and outlives the panel.
        let (yes, no) = unsafe {
            (
                NSButton::buttonWithTitle_target_action(&yes, Some(target), Some(sel!(answerYes:)), main_thread),
                NSButton::buttonWithTitle_target_action(&no, Some(target), Some(sel!(answerNo:)), main_thread),
            )
        };
        let buttons = stack(&[&no, &yes], main_thread);
        let content = stack(&[&title, &explanation, &buttons], main_thread);
        content.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        content.setAlignment(NSLayoutAttribute::Leading);
        content.setSpacing(10.0);
        content.setEdgeInsets(NSEdgeInsets { top: 14.0, left: MARGIN, bottom: 16.0, right: MARGIN });

        let mut size = content.fittingSize();
        size.width += MARGIN; // the stack view leaves out the right one

        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(main_thread),
            NSRect::new(NSPoint::ZERO, size),
            NSWindowStyleMask::Titled | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: we hold the panel ourselves, so closing it must not release it too.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setTitle(&NSString::from_str("Voice to Text"));
        panel.setContentView(Some(&content));
        // Above full screen meetings, on every desktop, although our app is never in front.
        panel.setLevel(NSStatusWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        panel.setHidesOnDeactivate(false);
        // The closing animation leaves the window behind while the screen is locked.
        panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
        if let Some(screen) = NSScreen::mainScreen(main_thread) {
            let (area, NSSize { width, .. }) = (screen.visibleFrame(), panel.frame().size);
            let right = area.origin.x + area.size.width;
            panel.setFrameTopLeftPoint(NSPoint::new(right - width - 16.0, area.origin.y + area.size.height - 16.0));
        }
        panel.orderFrontRegardless();
        Self { panel, question }
    }

    pub fn question(&self) -> &Question {
        &self.question
    }
}

impl Drop for Prompt {
    fn drop(&mut self) {
        self.panel.close();
    }
}

fn stack(views: &[&NSView], main_thread: MainThreadMarker) -> Retained<NSStackView> {
    NSStackView::stackViewWithViews(&NSArray::from_slice(views), main_thread)
}
