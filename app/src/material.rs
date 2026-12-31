//! The glass behind the panel: Acrylic on Windows, Liquid Glass (or frosted, before macOS 26) on the Mac.
use tao::window::Window;

/// Corner radius of the panel, in points. Windows 11 rounds the window itself.
pub const RADIUS: f64 = 26.0;

/// Returns whether the system could do it; if not, the UI must paint an opaque background.
pub fn apply(window: &Window) -> bool {
    #[cfg(target_os = "windows")]
    {
        // Acrylic, not Mica: Mica only shows the wallpaper, so it never looks see-through.
        crate::platform::keep_glass(window);
        window_vibrancy::apply_acrylic(window, Some((0, 0, 0, 60))).is_ok()
    }
    #[cfg(target_os = "macos")]
    {
        use window_vibrancy::*;
        apply_liquid_glass(window, LiquidGlassOptions::new(NSGlassEffectViewStyle::Regular).radius(RADIUS)).is_ok()
            || apply_vibrancy(window, NSVisualEffectMaterial::HudWindow, Some(NSVisualEffectState::Active), Some(RADIUS)).is_ok()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = window;
        false
    }
}
