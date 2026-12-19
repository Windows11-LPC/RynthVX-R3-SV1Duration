use crate::model::{GroupRef, Project, QUARTER, Track};
use std::{fmt::Write as _, path::Path};

const UST_PPQN: i64 = 480;

fn blick_to_ust_tick(blick: i64) -> i64 {
    let clamped = blick.max(0) as i128;
    let half = (QUARTER as i128) / 2;
    ((clamped * i128::from(UST_PPQN) + half) / (QUARTER as i128)) as i64
}

fn clean_inline_text(text: &str) -> String {
    text.chars()
        .map(|c| if matches!(c, '\r' | '\n' | '\0') { ' ' } else { c })
        .collect()
}

/// Encodes the visible notes inside `reference` on `track` as a UTAU `.ust` (v1.2) document.
pub fn encode_group_ust(
    project: &Project,
    track: &Track,
    reference: &GroupRef,
) -> Result<String, String> {
    if track.is_instrumental() {
        return Err("Instrumental tracks cannot be exported as UST".into());
    }
    let Some(group) = project.group(&reference.group_id) else {
        return Err("Selected note group does not exist".into());
    };
    let mut items: Vec<(i64, i64, i32, String)> = group
        .notes
        .iter()
        .filter_map(|note| {
            let (start_b, end_b) = reference.note_range(note)?;
            let pitch = (note.pitch + reference.pitch_offset).clamp(0, 127);
            let lyric = clean_inline_text(note.lyrics.trim());
            let lyric = if lyric.is_empty() { "a".into() } else { lyric };
            Some((start_b, end_b, pitch, lyric))
        })
        .collect();
    items.sort_by_key(|item| (item.0, item.2));
    if items.is_empty() {
        return Err("No exportable notes in current group".into());
    }

    let origin_blick = reference.blick_absolute_begin.max(0).min(items[0].0);
    let initial_bpm = project.time.bpm_at(origin_blick);
    let mut out = String::new();
    let _ = writeln!(out, "[#VERSION]");
    let _ = writeln!(out, "UST Version1.2");
    let _ = writeln!(out, "[#SETTING]");
    let _ = writeln!(out, "Tempo={initial_bpm:.2}");
    let _ = writeln!(out, "Tracks=1");
    let _ = writeln!(
        out,
        "ProjectName={}",
        clean_inline_text(&track.group_display_name(group))
    );
    let _ = writeln!(out, "Mode2=True");

    let mut cursor_tick = blick_to_ust_tick(origin_blick);
    let mut entry_index = 0_usize;
    let mut last_bpm = initial_bpm;

    for (start_b, end_b, pitch, lyric) in items {
        let note_start = blick_to_ust_tick(start_b).max(cursor_tick);
        let note_end = blick_to_ust_tick(end_b).max(note_start + 1);
        if note_start > cursor_tick {
            let rest_len = note_start - cursor_tick;
            let _ = writeln!(out, "[#{entry_index:04}]");
            let _ = writeln!(out, "Length={rest_len}");
            let _ = writeln!(out, "Lyric=R");
            let _ = writeln!(out, "NoteNum=60");
            entry_index += 1;
        }
        let note_len = note_end - note_start;
        let _ = writeln!(out, "[#{entry_index:04}]");
        let _ = writeln!(out, "Length={note_len}");
        let _ = writeln!(out, "Lyric={lyric}");
        let _ = writeln!(out, "NoteNum={pitch}");
        let bpm_here = project.time.bpm_at(start_b);
        if (bpm_here - last_bpm).abs() > 1e-3 {
            let _ = writeln!(out, "Tempo={bpm_here:.2}");
            last_bpm = bpm_here;
        }
        let _ = writeln!(out, "Velocity=100");
        entry_index += 1;
        cursor_tick = note_end;
    }

    let _ = writeln!(out, "[#TRACKEND]");
    Ok(out)
}

/// Exports the active group of `track` in `project` to `path` as a `.ust` file.
pub fn export_group_ust(
    path: &Path,
    project: &Project,
    track: &Track,
    reference: &GroupRef,
) -> Result<(), String> {
    let text = encode_group_ust(project, track, reference)?;
    super::atomic_write(path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Note;

    #[test]
    fn encodes_rest_and_notes_for_group() {
        let mut project = Project::default();
        project.time.tempo[0].bpm = 128.0;
        let reference = {
            let track = &mut project.tracks[0];
            track.name = "Vocal".into();
            let mut first = Note::new(QUARTER, QUARTER, 64);
            first.lyrics = "ka".into();
            let mut second = Note::new(QUARTER * 3, QUARTER * 2, 67);
            second.lyrics = "ra".into();
            track.main_group.notes = vec![first, second];
            track.main_ref.clone()
        };

        let ust = encode_group_ust(&project, &project.tracks[0], &reference)
            .expect("ust export succeeds");
        assert!(ust.contains("UST Version1.2"));
        assert!(ust.contains("Tempo=128.00"));
        assert!(ust.contains("[#0000]\nLength=480\nLyric=R\nNoteNum=60"));
        assert!(ust.contains("[#0001]\nLength=480\nLyric=ka\nNoteNum=64"));
        assert!(ust.contains("[#0002]\nLength=480\nLyric=R\nNoteNum=60"));
        assert!(ust.contains("[#0003]\nLength=960\nLyric=ra\nNoteNum=67"));
        assert!(ust.ends_with("[#TRACKEND]\n"));
    }

    #[test]
    fn rejects_empty_group() {
        let project = Project::default();
        let track = &project.tracks[0];
        assert!(encode_group_ust(&project, track, &track.main_ref).is_err());
    }
}
