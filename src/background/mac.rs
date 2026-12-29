//! What macOS needs beyond winit: the Dock, opening Hed again, and full-screen spaces.

use std::sync::Once;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{AnyThread, MainThreadMarker, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSWindowCollectionBehavior};
use objc2_foundation::NSAppleEventManager;

use super::{Ask, ask};

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this one has no state.
    #[unsafe(super(NSObject))]
    #[name = "HedReopen"]
    struct Reopen;

    impl Reopen {
        #[unsafe(method(reopen:reply:))]
        fn reopen(&self, _event: &AnyObject, _reply: &AnyObject) {
            ask(Ask::Show);
        }
    }
);

/// Opening Hed while it runs, from Finder or the Dock, sends it a "reopen" event. winit
/// ignores it, so a hidden window would stay hidden.
pub fn answer_reopen() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: the selector exists on the handler with the two arguments the event manager
        // passes. The manager doesn't keep the handler alive, so it is never freed.
        unsafe {
            let handler: Retained<Reopen> = msg_send![Reopen::alloc(), init];
            let handler: &'static Reopen = &*Retained::into_raw(handler);
            let manager = NSAppleEventManager::sharedAppleEventManager();
            let class = u32::from_be_bytes(*b"aevt");
            let event = u32::from_be_bytes(*b"rapp");
            let _: () = msg_send![
                &manager,
                setEventHandler: handler,
                andSelector: sel!(reopen:reply:),
                forEventClass: class,
                andEventID: event,
            ];
        }
    });
}

pub fn show_in_dock(show: bool) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    NSApplication::sharedApplication(main).setActivationPolicy(if show {
        NSApplicationActivationPolicy::Regular
    } else {
        NSApplicationActivationPolicy::Accessory
    });
}

pub fn float_over_full_screen() {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let wanted = NSWindowCollectionBehavior::CanJoinAllSpaces
        | NSWindowCollectionBehavior::FullScreenAuxiliary;
    for window in NSApplication::sharedApplication(main).windows() {
        // Of Hed's windows only the small one floats above the normal level. The menu bar
        // icon has a window too, higher up.
        if window.level() == objc2_app_kit::NSFloatingWindowLevel
            && window.collectionBehavior() != wanted
        {
            window.setCollectionBehavior(wanted);
        }
    }
}
