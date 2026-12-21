use crate::UserEvent;
use tao::event_loop::{EventLoop, EventLoopWindowTarget};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS, EventLoopWindowTargetExtMacOS};
use tao::window::WindowBuilder;

/// No Dock icon, no menu bar takeover.
pub fn configure_event_loop(el: &mut EventLoop<UserEvent>) {
    el.set_activation_policy(ActivationPolicy::Accessory);
}

pub fn window_builder(b: WindowBuilder) -> WindowBuilder {
    b
}

/// After the panel hides: if we still held focus, hand it back to the app the user was in.
pub fn give_back_focus(target: &EventLoopWindowTarget<UserEvent>, had_focus: bool) {
    if had_focus {
        target.hide_application();
    }
}
