//! Desktop notifications: GPUI's own (UserNotifications on macOS, the
//! freedesktop service on Linux, toasts on Windows), except on a Mac build
//! that carries no Apple certificate. UserNotifications refuses such an app
//! outright ("Notifications are not allowed for this application"), so it
//! never even asks, and the app is missing from System Settings >
//! Notifications. There the older NSUserNotificationCenter shows them, and
//! a click comes back to the same handler.

use gpui::{App, SystemNotification, SystemNotificationResponse};

/// Shows `notification`; one with the same tag replaces it.
pub(crate) fn show(notification: SystemNotification, cx: &App) {
    #[cfg(target_os = "macos")]
    if legacy::wanted() {
        legacy::show(&notification);
        return;
    }
    cx.show_system_notification(notification);
}

/// Takes back the notification with this tag.
pub(crate) fn dismiss(tag: &str, cx: &App) {
    #[cfg(target_os = "macos")]
    if legacy::wanted() {
        legacy::dismiss(tag);
        return;
    }
    cx.dismiss_system_notification(tag).detach();
}

/// Hands each clicked notification to `respond`.
pub(crate) fn on_response(
    cx: &mut App,
    respond: impl FnMut(SystemNotificationResponse, &mut App) + 'static,
) {
    #[cfg(target_os = "macos")]
    if legacy::wanted() {
        legacy::on_response(cx, respond);
        return;
    }
    cx.on_system_notification_response(respond);
}

#[cfg(target_os = "macos")]
mod legacy {
    #![allow(deprecated)] // NSUserNotification: the only way left unsigned.

    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::OnceLock;

    use gpui::{App, SharedString, SystemNotification, SystemNotificationResponse};
    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2::{AnyThread as _, ClassType as _, DefinedClass as _, define_class, msg_send};
    use objc2_foundation::{
        NSBundle, NSObject, NSObjectProtocol, NSString, NSUserNotification,
        NSUserNotificationCenter, NSUserNotificationCenterDelegate,
    };
    use security_framework::os::macos::code_signing::{Flags, SecCode, SecRequirement};

    /// Whether this build needs the older center: it runs from a bundle (the
    /// center needs one) whose signature no Apple certificate vouches for.
    pub(super) fn wanted() -> bool {
        static WANTED: OnceLock<bool> = OnceLock::new();
        *WANTED.get_or_init(|| {
            let bundled = NSBundle::mainBundle().bundleIdentifier().is_some();
            let wanted = bundled && !apple_signed();
            if wanted {
                log::info!("notifications through NSUserNotificationCenter: no Apple certificate");
            }
            wanted
        })
    }

    /// Whether a Developer ID or Apple Development certificate signed us;
    /// an ad hoc signature satisfies no Apple anchor.
    fn apple_signed() -> bool {
        let Ok(requirement) = "anchor apple generic".parse::<SecRequirement>() else {
            return false;
        };
        SecCode::for_self(Flags::NONE)
            .and_then(|code| code.check_validity(Flags::NONE, &requirement))
            .is_ok()
    }

    /// The center, if macOS still has one. Asked for by hand, as every
    /// object of this deprecated API is: the generated bindings promise an
    /// object and stop the app when macOS answers nil, as macOS 26 does for
    /// `deliveredNotifications`.
    fn center() -> Option<Retained<NSUserNotificationCenter>> {
        // SAFETY: a class method without arguments that returns the shared
        // center or nil.
        unsafe {
            msg_send![
                NSUserNotificationCenter::class(),
                defaultUserNotificationCenter
            ]
        }
    }

    pub(super) fn show(notification: &SystemNotification) {
        // SAFETY: `new` on an NSObject subclass returns an object or nil.
        let note: Option<Retained<NSUserNotification>> =
            unsafe { msg_send![NSUserNotification::class(), new] };
        let (Some(center), Some(note)) = (center(), note) else {
            return;
        };
        note.setIdentifier(Some(&NSString::from_str(&notification.tag)));
        note.setTitle(Some(&NSString::from_str(&notification.title)));
        note.setInformativeText(Some(&NSString::from_str(&notification.body)));
        center.deliverNotification(&note);
        DELIVERED.with(|delivered| {
            delivered
                .borrow_mut()
                .insert(notification.tag.to_string(), note)
        });
    }

    pub(super) fn dismiss(tag: &str) {
        let Some(note) = DELIVERED.with(|delivered| delivered.borrow_mut().remove(tag)) else {
            return;
        };
        if let Some(center) = center() {
            center.removeDeliveredNotification(&note);
        }
    }

    thread_local! {
        /// What this run delivered, by tag, to take it back with: the
        /// center's own list of them is the answer macOS 26 leaves nil.
        static DELIVERED: RefCell<HashMap<String, Retained<NSUserNotification>>> =
            RefCell::default();
        /// The center holds its delegate weakly; this keeps ours alive.
        static DELEGATE: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
    }

    pub(super) fn on_response(
        cx: &mut App,
        mut respond: impl FnMut(SystemNotificationResponse, &mut App) + 'static,
    ) {
        let Some(center) = center() else {
            log::warn!("macOS has no NSUserNotificationCenter: no notifications");
            return;
        };
        let (sender, receiver) = async_channel::unbounded::<String>();
        let delegate = Delegate::new(sender);
        // SAFETY: the center holds its delegate weakly, and DELEGATE keeps
        // ours alive for as long as the app runs.
        unsafe {
            center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        }
        DELEGATE.with(|slot| *slot.borrow_mut() = Some(delegate));
        cx.spawn(async move |cx| {
            while let Ok(tag) = receiver.recv().await {
                let response = SystemNotificationResponse {
                    tag: SharedString::from(tag),
                    action_id: None,
                };
                cx.update(|cx| respond(response, cx));
            }
        })
        .detach();
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements and the delegate
        // does not implement Drop.
        #[unsafe(super(NSObject))]
        #[name = "ChirpyNotificationDelegate"]
        #[ivars = async_channel::Sender<String>]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl NSUserNotificationCenterDelegate for Delegate {
            // A click on the notification: its tag goes to the window.
            #[unsafe(method(userNotificationCenter:didActivateNotification:))]
            fn did_activate(
                &self,
                _center: &NSUserNotificationCenter,
                notification: &NSUserNotification,
            ) {
                if let Some(tag) = notification.identifier() {
                    let _ = self.ivars().try_send(tag.to_string());
                }
            }

            // Shown even while Chirpy is in front: whether to notify is
            // already decided by the window, which stays quiet for the chat
            // being read.
            #[unsafe(method(userNotificationCenter:shouldPresentNotification:))]
            fn should_present(
                &self,
                _center: &NSUserNotificationCenter,
                _notification: &NSUserNotification,
            ) -> bool {
                true
            }
        }
    );

    impl Delegate {
        fn new(sender: async_channel::Sender<String>) -> Retained<Self> {
            let this = Self::alloc().set_ivars(sender);
            // SAFETY: NSObject's init is its designated initializer.
            unsafe { msg_send![super(this), init] }
        }
    }
}
