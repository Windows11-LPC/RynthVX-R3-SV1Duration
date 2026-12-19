use super::{combo, numeric, string};
use crate::{model::Extra, synthesis::audio::AudioFileFormat};
use eframe::egui::Ui;

pub(super) fn show(ui: &mut Ui, config: &mut Extra) {
    let mut mode = config
        .get("labExport")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("none")
        .to_owned();
    ui.add_enabled_ui(mode != "labelsOnly", |ui| {
        ui.weak(crate::i18n::t("File format"));
        let mut file_format = config
            .get("audioFormat")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("wav")
            .to_owned();
        let formats: Vec<_> = AudioFileFormat::ALL
            .iter()
            .map(|format| (format.id().to_owned(), format.label()))
            .collect();
        combo(ui, "audio-file-format", &mut file_format, &formats);
        let flac = file_format == "flac";
        let opus = file_format == "opus";
        let mp3 = file_format == "mp3";
        config.insert("audioFormat".into(), file_format.into());
        if flac && config.get("bitDepth").and_then(serde_json::Value::as_u64) == Some(32) {
            config.insert("bitDepth".into(), 24.into());
        }
        if (opus && config.get("sampleRate").and_then(serde_json::Value::as_u64) != Some(48000))
            || (mp3 && config.get("sampleRate").and_then(serde_json::Value::as_u64) == Some(96000))
        {
            config.insert("sampleRate".into(), 48000.into());
        }
        numeric(
            ui,
            config,
            "numChannels",
            crate::i18n::t("Channels"),
            &[(1, crate::i18n::t("Mono")), (2, crate::i18n::t("Stereo"))],
        );
        let depths = [
            (16, crate::i18n::t("16-bit")),
            (24, crate::i18n::t("24-bit")),
            (32, crate::i18n::t("32-bit float")),
        ];
        numeric(
            ui,
            config,
            "bitDepth",
            crate::i18n::t("Bit Depth"),
            if flac { &depths[..2] } else { &depths },
        );
        numeric(
            ui,
            config,
            "sampleRate",
            crate::i18n::t("Sample Rate"),
            if opus {
                &[(48000, "48000 Hz")]
            } else if mp3 {
                &[(44100, "44100 Hz"), (48000, "48000 Hz")]
            } else {
                &[
                    (44100, "44100 Hz"),
                    (48000, "48000 Hz"),
                    (96000, "96000 Hz"),
                ]
            },
        );
        ui.weak(crate::i18n::t("Aspiration Output"));
        let mut aspiration = string(config, "aspirationFormat");
        combo(
            ui,
            "aspiration-format",
            &mut aspiration,
            &[
                ("noAspiration".to_owned(), crate::i18n::t("Combined audio")),
                (
                    "separateAspiration".to_owned(),
                    crate::i18n::t("Separate primary and aspiration"),
                ),
                ("onlyMain".to_owned(), crate::i18n::t("Primary only")),
                (
                    "onlyAspiration".to_owned(),
                    crate::i18n::t("Aspiration only"),
                ),
            ],
        );
        config.insert("aspirationFormat".into(), aspiration.into());
        if string(config, "aspirationFormat") != "noAspiration" {
            ui.weak(crate::i18n::t(
                "Audio without separate aspiration components is included in primary.",
            ));
        }
    });
    ui.weak(crate::i18n::t("Phoneme labels (.lab)"));
    combo(
        ui,
        "phoneme-label-export",
        &mut mode,
        &[
            ("none".to_owned(), crate::i18n::t("Audio only")),
            (
                "withAudio".to_owned(),
                crate::i18n::t("Audio + phoneme labels"),
            ),
            (
                "labelsOnly".to_owned(),
                crate::i18n::t("Phoneme labels only"),
            ),
        ],
    );
    config.insert("labExport".into(), mode.into());
}
