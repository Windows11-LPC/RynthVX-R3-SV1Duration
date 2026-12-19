use crate::synthesis::voice::{VoiceCatalogEntry, VoiceFamily};
use eframe::egui::*;

/// Engine label for R2 AI bundles, derived from the detected family rather than the revision number.
/// Unbundled directory banks have no repack metadata, so they carry no engine tag.
pub(super) fn label(entry: &VoiceCatalogEntry) -> Option<&'static str> {
    if entry.database_id.starts_with("flat:") {return None;}
    match entry.family {
        Some(VoiceFamily::Sv1) => Some("SV1"),
        Some(VoiceFamily::Sv2Compatible) => Some("SV2"),
        _ => None,
    }
}

/// The voice card only marks the first-generation legacy tag, since only it changes panel controls.
pub(super) fn card_label(entry: &VoiceCatalogEntry) -> Option<&'static str> {
    label(entry).filter(|tag| *tag == "SV1")
}

/// Revision lists only carry engine tags when the product spans more than one engine.
pub(super) fn mixed(entries: &[&VoiceCatalogEntry]) -> bool {
    let mut labels = entries.iter().filter_map(|entry| label(entry));
    labels.next().is_some_and(|first| labels.any(|other| other != first))
}

/// Paints the tag directly after a single-line text widget whose text starts at the left padding.
pub(super) fn after_text(ui: &Ui, rect: Rect, text: &str, tag: &str) {
    let style = ui.style();
    let width = ui.painter()
        .layout_no_wrap(text.to_owned(), TextStyle::Button.resolve(style), Color32::PLACEHOLDER)
        .size().x;
    let left = rect.left() + style.spacing.button_padding.x + width + 6.0;
    crate::ui::resource_picker::tag(&ui.painter().with_clip_rect(rect), pos2(left, rect.center().y), tag);
}
