use crate::synthesis::voice::VoiceArtwork;
use crate::ui::{icons::Icon, theme::*};
use eframe::egui::*;

pub(super) fn paint(ui: &Ui, rect: Rect, artwork: Option<&VoiceArtwork>) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    ui.painter()
        .rect_filled(rect, 4, Color32::from_rgb(53, 57, 55));
    if let Some(artwork) = artwork {
        image(artwork)
            .fit_to_exact_size(rect.size())
            .corner_radius(4)
            .paint_at(ui, rect);
    } else {
        Icon::Microphone.paint(ui, rect.shrink(rect.width() * 0.26), MUTED());
    }
}
pub(crate) fn image(artwork: &VoiceArtwork) -> Image<'static> {
    match artwork {
        VoiceArtwork::File { uri, bytes, .. } => {
            Image::from_bytes(uri.clone(), load::Bytes::Shared(bytes.clone()))
        }
        VoiceArtwork::Embedded { uri, bytes } => {
            Image::from_bytes(uri.clone(), load::Bytes::Shared(bytes.clone()))
        }
    }
}
