use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DnniKind {
    Voice,
    Instrument,
    Unknown,
}

pub(crate) fn read(path: &Path) -> io::Result<DnniKind> {
    let mut header = [0; 12];
    let mut file = File::open(path)?;
    match file.read_exact(&mut header) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(DnniKind::Unknown),
        Err(error) => return Err(error),
        Ok(()) => {}
    }
    if header[..4] != [255, 0, 202, 127] {
        return Ok(DnniKind::Unknown);
    }
    Ok(match u32::from_le_bytes(header[4..8].try_into().unwrap()) {
        3 => DnniKind::Voice,
        4 if u32::from_le_bytes(header[8..12].try_into().unwrap()) == 140 => DnniKind::Instrument,
        _ => DnniKind::Unknown,
    })
}

pub(crate) fn instrument_directory(path: &Path) -> bool {
    let Ok(files) = std::fs::read_dir(path) else {
        return false;
    };
    let mut found_instrument = false;
    for file in files.filter_map(Result::ok) {
        let path = file.path();
        if !path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("dnni"))
        {
            continue;
        }
        match read(&path) {
            Ok(DnniKind::Instrument) => found_instrument = true,
            Ok(DnniKind::Voice) => return false,
            _ => {}
        }
    }
    found_instrument
}
