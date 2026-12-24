//! WebPad's icon in the Windows notification area and the Mac menu bar: Show, Settings, Quit.
use crate::UserEvent;
use tao::event_loop::EventLoopProxy;

#[derive(Debug, Clone, Copy)]
pub enum TrayAction {
    Show,
    Settings,
    Restart,
    Quit,
}

#[cfg(any(windows, target_os = "macos"))]
pub type Tray = tray_icon::TrayIcon;
#[cfg(not(any(windows, target_os = "macos")))]
pub type Tray = ();

/// Call once the event loop runs (macOS needs it running). Clicks come back as `UserEvent::Tray`.
#[cfg(any(windows, target_os = "macos"))]
pub fn install(proxy: &EventLoopProxy<UserEvent>) -> Option<Tray> {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let menu = Menu::new();
    let (show, settings, quit) = (MenuItem::new("Show WebPad", true, None), MenuItem::new("Settings…", true, None), MenuItem::new("Quit WebPad", true, None));
    let restart = MenuItem::new("Restart WebPad", true, None);
    menu.append_items(&[&show, &settings, &PredefinedMenuItem::separator(), &restart, &quit]).ok()?;
    let ids = [(show.id().clone(), TrayAction::Show), (settings.id().clone(), TrayAction::Settings), (restart.id().clone(), TrayAction::Restart), (quit.id().clone(), TrayAction::Quit)];
    let p = proxy.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        if let Some((_, a)) = ids.iter().find(|(id, _)| *id == e.id) {
            let _ = p.send_event(UserEvent::Tray(*a));
        }
    })));
    // Windows: a left click shows WebPad, a right click opens the menu. Mac: any click opens the menu.
    let p = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            let _ = p.send_event(UserEvent::Tray(TrayAction::Show));
        }
    }));
    let icon = Icon::from_rgba(include_bytes!("../icons/tray-32.rgba").to_vec(), 32, 32).ok()?;
    TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(cfg!(target_os = "macos"))
        .with_tooltip("WebPad")
        .with_icon(icon)
        .build()
        .map_err(|e| eprintln!("webpad: no tray icon: {e}"))
        .ok()
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn install(_proxy: &EventLoopProxy<UserEvent>) -> Option<Tray> {
    None
}
