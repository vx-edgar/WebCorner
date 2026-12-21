//! Window backdrop: Mica/Acrylic on Windows, Liquid Glass/Frosted on macOS.
use drift_core::session::Material;
use tao::window::Window;

/// Clears whatever backdrop is on and applies `m`. Unsupported choices fall back to the
/// platform default (Mica / Frosted); Liquid Glass needs macOS 26.
pub fn apply(window: &Window, m: Material) {
    #[cfg(target_os = "windows")]
    {
        use window_vibrancy::{apply_acrylic, apply_mica, clear_acrylic, clear_mica};
        let _ = clear_mica(window);
        let _ = clear_acrylic(window);
        let _ = match m {
            Material::Plain => Ok(()),
            Material::Acrylic => apply_acrylic(window, Some((18, 18, 20, 160))),
            _ => apply_mica(window, Some(true)),
        };
    }
    #[cfg(target_os = "macos")]
    {
        use window_vibrancy::*;
        let _ = clear_liquid_glass(window);
        let _ = clear_vibrancy(window);
        let frosted = |w: &Window| apply_vibrancy(w, NSVisualEffectMaterial::HudWindow, Some(NSVisualEffectState::Active), None);
        let _ = match m {
            Material::Plain => Ok(()),
            Material::LiquidGlass => apply_liquid_glass(window, LiquidGlassOptions::new(NSGlassEffectViewStyle::Regular))
                .or_else(|_| frosted(window)),
            _ => frosted(window),
        };
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = (window, m);
}
