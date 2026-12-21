//! Window backdrop: Mica/Acrylic on Windows, Liquid Glass/Frosted on macOS.
use drift_core::session::Material;
use tao::window::Window;

/// Corner radius of the panel, in points, like Slidepad's.
pub const RADIUS: f64 = 12.0;

/// Clears whatever backdrop is on and applies `m`, falling back when the OS can't do it
/// (Mica needs Windows 11, Liquid Glass macOS 26). Returns what was actually applied;
/// `Plain` means the UI must paint an opaque background.
pub fn apply(window: &Window, m: Material) -> Material {
    #[cfg(target_os = "windows")]
    {
        use window_vibrancy::{apply_acrylic, apply_mica, clear_acrylic, clear_mica};
        let _ = clear_mica(window);
        let _ = clear_acrylic(window);
        // Edgar picked about 45% solid overall (2026-12-21): this tint plus the chrome's own see-through background.
        let acrylic = || apply_acrylic(window, Some((18, 18, 20, 60))).map(|_| Material::Acrylic);
        match m {
            Material::Plain => Material::Plain,
            Material::Acrylic => acrylic().unwrap_or(Material::Plain),
            _ => apply_mica(window, Some(true)).map(|_| Material::Mica).or_else(|_| acrylic()).unwrap_or(Material::Plain),
        }
    }
    #[cfg(target_os = "macos")]
    {
        use window_vibrancy::*;
        let _ = clear_liquid_glass(window);
        let _ = clear_vibrancy(window);
        let frosted = || {
            apply_vibrancy(window, NSVisualEffectMaterial::HudWindow, Some(NSVisualEffectState::Active), Some(RADIUS))
                .map_or(Material::Plain, |_| Material::Frosted)
        };
        match m {
            Material::Plain => Material::Plain,
            Material::LiquidGlass => apply_liquid_glass(window, LiquidGlassOptions::new(NSGlassEffectViewStyle::Regular).radius(RADIUS))
                .map_or_else(|_| frosted(), |_| Material::LiquidGlass),
            _ => frosted(),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (window, m);
        Material::Plain
    }
}
