use crate::{i18n::t, ui::theme::*};
use eframe::egui::*;

// Settings tooltips for General, Editor, and Rendering options.
const ENTRIES: &[(&str, &str)] = &[
    (
        "Horizontal Scroll Speed",
        "Adjust horizontal scrolling in the Piano Roll and Arrangement using Shift + wheel or a horizontal mouse wheel.",
    ),
    (
        "Opening SV1 Projects",
        "Choose whether to keep SV1 settings, apply all project conversion options, or ask when opening an SV1 project. Decisions remembered in a project take precedence.",
    ),
    (
        "Force Unified Phoneme Data for Legacy Voices",
        "Use the selected unified phoneme data for legacy voices. This changes phoneme conversion and is intended for compatibility diagnostics.",
    ),
    (
        "Show Status Bar",
        "Show a status bar at the bottom of the screen that displays usage tips and information.",
    ),
    (
        "Show Control Hints",
        "Show usage hints when hovering over a control.",
    ),
    (
        "Show Contextual Tooltips",
        "Get usage tips when the program detects a situation where a tooltip may be helpful.",
    ),
    (
        "Follow Playheads During Playback",
        "Automatically scroll to the next page when the playhead reaches the end of the current view.",
    ),
    (
        "Prevent Note Overlap During Resizing",
        "Automatically resize the neighboring note when you extend the head or tail of a note, to prevent notes from overlapping.",
    ),
    (
        "Prevent Note Overlap During Dragging/Note Creation",
        "Automatically resize the other note when you place a note on top of another note, or drag a note towards its neighbor, to prevent notes from overlapping.",
    ),
    (
        "Show Silence Indicators",
        "Highlight the small gaps between notes to make them easier to spot.",
    ),
    (
        "Split Lyrics by Spaces",
        "When a space is entered into the lyrics editor, finalize the editing of the current note and open the lyrics editor for the next note.",
    ),
    (
        "Prevent Group Overlap During Resizing",
        "Automatically resize the neighboring group when you extend the head or tail of a group, to prevent groups from overlapping.",
    ),
    (
        "Prevent Group Overlap During Dragging",
        "Automatically resize the other group when you drag a group towards its neighbor, to prevent groups from overlapping.",
    ),
    (
        "Parameter Erasing Behavior",
        "Set the behavior when erasing the parameters in Freehand Mode.",
    ),
    (
        "Auto Insert Anchor Points",
        "Insert additional control points on the left and right sides of a note when you create a new control point in the Parameter Panel.",
    ),
    (
        "Sync Parameters with Note Movement",
        "When moving or deleting notes, also move or remove the control points in the parameter panel within each note's time range. When moving notes onto existing curves, the moved points replace the destination points.",
    ),
    (
        "Automatic Language Detection",
        "Detect and set the language for a group based on the lyrics, when a voice is loaded.",
    ),
    (
        "Show Character Image",
        "Display an image for the voice (if available) on the background of the Piano Roll for demonstration purposes.",
    ),
    (
        "Default Pasting Behavior",
        "Choose whether copied notes are placed at the playhead or at the same position in the current view.",
    ),
    (
        "Pasting Groups",
        "Pasting into an existing group merges notes. This setting controls pastes that create new groups. Linked groups share their notes; separate copies can be edited independently.",
    ),
    (
        "Double Expression Display Range",
        "Expand the displayed range of expression controls.",
    ),
    (
        "Enable Experimental Controls",
        "Show additional synthesis controls. Results depend on the selected voice and may differ from the official editor.",
    ),
    (
        "Double Vocal Mode Display Range",
        "Double the displayed range of Vocal Mode controls. Values beyond the normal range may produce unstable results.",
    ),
    (
        "Show Negative Vocal Mode Range",
        "Allow negative values in Vocal Mode controls.",
    ),
    (
        "Random Vocal Mode Blending",
        "Show controls for randomly blending the Vocal Modes available in the selected voice.",
    ),
    (
        "Separate Pitch, Timbre and Pronunciation Curves",
        "Edit separate vocal-mode contributions for pitch, timbre and pronunciation on supported R3 voices.",
    ),
    (
        "Voice Blending",
        "Expose controls that combine compatible voices. Compatible models must be installed locally.",
    ),
    (
        "Random Voice Blending",
        "Expose random blending between the compatible voices selected in the voice controls.",
    ),
    (
        "Growl",
        "Expose growl controls that modulate the rendered voice. Strong settings can produce distortion.",
    ),
    (
        "Harmonic, Aspiration and Ring Modulation Controls",
        "Expose separate harmonic and aspiration adjustments and ring modulation for supported synthesis backends.",
    ),
    (
        "Vibrato on Trilled Notes",
        "Allow instrument vibrato on notes that also use a trill articulation.",
    ),
    (
        "Enable Local Agent Bridge",
        "Allow local automation clients to read and edit the open project through the agent bridge. Enable this when using a local assistant or automation tool.",
    ),
    (
        "GRU_OVERRIDE_ENABLE",
        "Ignores learned GRU weights during synthesis. This changes the model's behavior and is intended for diagnostics.",
    ),
    (
        "DNNI_V4_SIGNATURES_ACCEPT_ANY",
        "Skips archive signature and index digest verification. Enable only when diagnosing a bank whose archive checks fail.",
    ),
    (
        "VOCODER_OVERRIDE_ENABLE",
        "Replace the vocoder used by supported voices with the selected model or donor voice. An incompatible vocoder can fail to render or change the sound.",
    ),
    (
        "Override Instrument Waveform Programs",
        "Replace an instrument's waveform-generation model with a compatible model file or donor instrument.",
    ),
    (
        "Offline Performance (Experimental)",
        "Use offline performance generation for supported instruments. This can change articulation and performance prediction.",
    ),
    (
        "R2_FLAT_CONTROLS",
        "Expose the additional phoneme and style controls provided by supported R2 Flat voices.",
    ),
];

pub(super) fn text(label: &str) -> Option<&'static str> {
    ENTRIES
        .iter()
        .find(|(name, _)| t(name) == label)
        .map(|(_, hint)| t(hint))
}

pub(super) fn circle(ui: &mut Ui, text: &str) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
    let painter = ui.painter();
    painter.circle_stroke(rect.center(), 6.0, Stroke::new(1.0, MUTED()));
    painter.text(
        rect.center() + vec2(0.0, -0.25),
        Align2::CENTER_CENTER,
        "?",
        FontId::proportional(10.0),
        MUTED(),
    );
    if !response.contains_pointer() || ui.input(|input| input.pointer.any_down()) {
        return;
    }

    // Tooltip content uses intrinsic text width, capped at 300 px.
    let maximum_width = 300.0_f32.min((ui.ctx().content_rect().width() - 48.0).max(1.0));
    let width = ui.painter().layout_no_wrap(
        text.to_owned(),
        TextStyle::Body.resolve(ui.style()),
        TEXT(),
    ).size().x.min(maximum_width).max(1.0);
    let mut tooltip = Tooltip::for_widget(&response).width(width);
    tooltip.popup = tooltip
        .popup
        .align(RectAlign::BOTTOM)
        .align_alternatives(&[RectAlign::TOP])
        .gap(8.0)
        .layout(Layout::top_down(Align::Min))
        .frame(
            Frame::popup(ui.style())
                .fill(CANVAS())
                .stroke(Stroke::new(1.0, DIVIDER()))
                .corner_radius(6)
                .inner_margin(Margin::symmetric(16, 12)),
        );
    if let Some(shown) = tooltip.show(|ui| {
        ui.set_width(width);
        ui.add(Label::new(text).selectable(false).wrap());
        ui.painter().clone()
    }) {
        let bubble = shown.response.rect;
        let below = bubble.top() >= rect.bottom();
        let edge = if below { bubble.top() } else { bubble.bottom() };
        let tip = if below { edge - 6.0 } else { edge + 6.0 };
        let x = rect.center().x.clamp(bubble.left() + 12.0, bubble.right() - 12.0);
        // Keep the arrow hidden during sizing and fade it with the bubble.
        shown.inner.with_clip_rect(ui.ctx().content_rect()).add(Shape::convex_polygon(
            vec![pos2(x - 6.0, edge), pos2(x, tip), pos2(x + 6.0, edge)],
            CANVAS(),
            Stroke::NONE,
        ));
    }
}
