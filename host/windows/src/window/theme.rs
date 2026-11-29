//! The system's theme, contrast and screen reader as the presenter's preferences.
use super::*;

pub(super) fn system_theme<D: DataSource>(p: &mut Presenter<D>, theme: Theme, agent: bool) {
    let dark = theme == Theme::Dark;
    p.set_system_scheme(dark);
    let contrast = crate::appearance::contrast();
    p.set_contrast_palette(contrast);
    let mut preferences = p.host().runner().viewport().preferences;
    let screen_reader = if agent {
        preferences.screen_reader
    } else {
        crate::appearance::screen_reader()
    };
    let custom = if contrast.is_some() {
        exact_runner::Contrast::Custom
    } else {
        exact_runner::Contrast::NoPreference
    };
    if preferences.dark != dark
        || preferences.contrast != custom
        || preferences.screen_reader != screen_reader
    {
        preferences.screen_reader = screen_reader;
        preferences.contrast = custom;
        preferences.dark = dark;
        if let Some(error) = p.set_preferences(preferences) {
            eprintln!("exact-windows: appearance: {error}");
        }
    }
}
