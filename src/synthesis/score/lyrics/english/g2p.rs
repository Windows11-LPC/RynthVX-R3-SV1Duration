/// Deterministic clean-room English morphological and rule-based grapheme-to-phoneme fallback
/// used for out-of-vocabulary English tokens when no JSM model is present (or alongside stem lookup).
pub(in crate::synthesis::score::lyrics) fn predict_with_stems(
    word: &str,
    lookup: &dyn Fn(&str) -> Option<Vec<String>>,
) -> Option<Vec<String>> {
    if let Some(phones) = inflect_stem(word, lookup) {
        return Some(phones);
    }
    predict_rules(word)
}

/// Appends the regular English `-s` / `'s` plural or possessive ending based on final phoneme voicing.
pub(in crate::synthesis::score::lyrics) fn append_s_ending(phones: &mut Vec<String>) {
    match phones.last().map(String::as_str) {
        Some("s" | "z" | "sh" | "zh" | "ch" | "jh") => {
            phones.extend(["ih".to_owned(), "z".to_owned()]);
        }
        Some("p" | "t" | "k" | "f" | "th") => phones.push("s".to_owned()),
        _ => phones.push("z".to_owned()),
    }
}

/// Appends the regular English `-ed` / `'d` past-tense ending based on final phoneme voicing.
pub(in crate::synthesis::score::lyrics) fn append_d_ending(phones: &mut Vec<String>) {
    match phones.last().map(String::as_str) {
        Some("t" | "d") => phones.extend(["ih".to_owned(), "d".to_owned()]),
        Some("p" | "k" | "f" | "th" | "s" | "sh" | "ch") => phones.push("t".to_owned()),
        _ => phones.push("d".to_owned()),
    }
}

fn inflect_stem(word: &str, lookup: &dyn Fn(&str) -> Option<Vec<String>>) -> Option<Vec<String>> {
    if let Some(stem) = word.strip_suffix("ies").filter(|s| s.len() >= 2)
        && let Some(mut p) = lookup(&format!("{stem}y")) {
            append_s_ending(&mut p);
            return Some(p);
        }
    if let Some(stem) = word.strip_suffix("es").filter(|s| s.len() >= 2) {
        for cand in [stem.to_owned(), format!("{stem}e")] {
            if let Some(mut p) = lookup(&cand) {
                append_s_ending(&mut p);
                return Some(p);
            }
        }
    }
    if let Some(stem) = word.strip_suffix('s').filter(|s| s.len() >= 2)
        && let Some(mut p) = lookup(stem) {
            append_s_ending(&mut p);
            return Some(p);
        }
    if let Some(stem) = word.strip_suffix("ied").filter(|s| s.len() >= 2)
        && let Some(mut p) = lookup(&format!("{stem}y")) {
            append_d_ending(&mut p);
            return Some(p);
        }
    if let Some(stem) = word.strip_suffix("ed").filter(|s| s.len() >= 2) {
        for cand in stem_candidates(stem) {
            if let Some(mut p) = lookup(&cand) {
                append_d_ending(&mut p);
                return Some(p);
            }
        }
    }
    if let Some(stem) = word.strip_suffix("ing").filter(|s| s.len() >= 2) {
        for cand in stem_candidates(stem) {
            if let Some(mut p) = lookup(&cand) {
                p.extend(["ih".to_owned(), "ng".to_owned()]);
                return Some(p);
            }
        }
    }
    for (suffix, ending) in [
        ("ness", &["n", "ah", "s"][..]),
        ("ly", &["l", "iy"][..]),
        ("ment", &["m", "ah", "n", "t"][..]),
        ("ful", &["f", "ah", "l"][..]),
        ("less", &["l", "ah", "s"][..]),
    ] {
        if let Some(stem) = word.strip_suffix(suffix).filter(|s| s.len() >= 2)
            && let Some(mut p) = lookup(stem)
        {
            p.extend(ending.iter().map(|&s| s.to_owned()));
            return Some(p);
        }
    }
    None
}

fn stem_candidates(stem: &str) -> Vec<String> {
    let mut cands = vec![stem.to_owned(), format!("{stem}e")];
    let bytes = stem.as_bytes();
    if bytes.len() >= 2 && bytes[bytes.len() - 1] == bytes[bytes.len() - 2] {
        cands.push(stem[..stem.len() - 1].to_owned());
    }
    cands
}

/// Pure rule-based grapheme-to-phoneme conversion for English ASCII words and digits.
pub(in crate::synthesis::score::lyrics) fn predict_rules(word: &str) -> Option<Vec<String>> {
    let bytes = word.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut out: Vec<&'static str> = Vec::with_capacity(bytes.len() * 2);
    let mut i = 0usize;
    let n = bytes.len();

    while i < n {
        let rest = &bytes[i..];
        let prev = i.checked_sub(1).map(|k| bytes[k]);
        let next = bytes.get(i + 1).copied();
        let next2 = bytes.get(i + 2).copied();

        if rest.starts_with(b"tion") {
            out.extend(["sh", "ah", "n"]);
            i += 4;
            continue;
        }
        if rest.starts_with(b"sion") {
            out.extend([if prev.is_some_and(is_vowel_byte) { "zh" } else { "sh" }, "ah", "n"]);
            i += 4;
            continue;
        }
        if rest.starts_with(b"igh") {
            out.push("ay");
            i += 3;
            continue;
        }
        if rest.starts_with(b"kn") && i == 0 {
            out.push("n");
            i += 2;
            continue;
        }
        if rest.starts_with(b"wr") && i == 0 {
            out.push("r");
            i += 2;
            continue;
        }
        if rest.starts_with(b"qu") {
            out.extend(["k", "w"]);
            i += 2;
            continue;
        }
        if rest.starts_with(b"ph") {
            out.push("f");
            i += 2;
            continue;
        }
        if rest.starts_with(b"sh") {
            out.push("sh");
            i += 2;
            continue;
        }
        if rest.starts_with(b"ch") {
            out.push("ch");
            i += 2;
            continue;
        }
        if rest.starts_with(b"th") {
            out.push("th");
            i += 2;
            continue;
        }
        if rest.starts_with(b"wh") {
            out.push("w");
            i += 2;
            continue;
        }
        if rest.starts_with(b"ng") {
            out.push("ng");
            i += 2;
            continue;
        }
        if rest.starts_with(b"ck") {
            out.push("k");
            i += 2;
            continue;
        }
        if rest.starts_with(b"oo") {
            out.push("uw");
            i += 2;
            continue;
        }
        if rest.starts_with(b"ee") || rest.starts_with(b"ea") {
            out.push("iy");
            i += 2;
            continue;
        }
        if rest.starts_with(b"ai") || rest.starts_with(b"ay") {
            out.push("ey");
            i += 2;
            continue;
        }
        if rest.starts_with(b"oi") || rest.starts_with(b"oy") {
            out.push("oy");
            i += 2;
            continue;
        }
        if rest.starts_with(b"aw") || rest.starts_with(b"au") {
            out.push("ao");
            i += 2;
            continue;
        }
        if rest.starts_with(b"ow") || rest.starts_with(b"ou") {
            out.push(if i + 2 == n && rest.starts_with(b"ow") { "ow" } else { "aw" });
            i += 2;
            continue;
        }
        if rest.starts_with(b"oa") {
            out.push("ow");
            i += 2;
            continue;
        }
        if rest.starts_with(b"ar") && !next2.is_some_and(is_vowel_byte) {
            out.extend([if prev == Some(b'w') { "ao" } else { "aa" }, "r"]);
            i += 2;
            continue;
        }
        if (rest.starts_with(b"er") || rest.starts_with(b"ir") || rest.starts_with(b"ur"))
            && !next2.is_some_and(is_vowel_byte)
        {
            out.push("er");
            i += 2;
            continue;
        }
        if rest.starts_with(b"or") && !next2.is_some_and(is_vowel_byte) {
            out.extend(["ao", "r"]);
            i += 2;
            continue;
        }

        let b = bytes[i];
        // Collapse doubled consonants (e.g. "tt" -> "t").
        if b.is_ascii_alphabetic() && !is_vowel_byte(b) && next == Some(b) {
            i += 1;
            continue;
        }

        let magic_e = next.is_some_and(|c| !is_vowel_byte(c))
            && next2 == Some(b'e')
            && i + 3 == n;

        match b {
            b'a' => out.push(if magic_e { "ey" } else if i + 1 == n { "ah" } else { "ae" }),
            b'e' => {
                if i + 1 == n && out.iter().any(|p| matches!(*p, "aa" | "ae" | "ah" | "ao" | "aw" | "ay" | "eh" | "er" | "ey" | "ih" | "iy" | "ow" | "oy" | "uh" | "uw")) {
                    // Silent word-final 'e' when an earlier syllable nucleus already exists.
                } else {
                    out.push(if magic_e || i + 1 == n { "iy" } else { "eh" });
                }
            }
            b'i' => out.push(if magic_e { "ay" } else { "ih" }),
            b'o' => out.push(if magic_e || i + 1 == n { "ow" } else { "aa" }),
            b'u' => out.push(if magic_e { "uw" } else { "ah" }),
            b'y' => {
                if i == 0 || prev.is_some_and(is_vowel_byte) {
                    out.push("y");
                } else {
                    out.push(if i + 1 == n { "iy" } else { "ih" });
                }
            }
            b'b' => out.push("b"),
            b'c' => out.push(if matches!(next, Some(b'e' | b'i' | b'y')) { "s" } else { "k" }),
            b'd' => out.push("d"),
            b'f' => out.push("f"),
            b'g' => out.push(if matches!(next, Some(b'e' | b'i' | b'y')) { "jh" } else { "g" }),
            b'h' => {
                if (i == 0 || prev.is_some_and(|p| matches!(p, b's' | b't' | b'c' | b'p' | b'w' | b'g')))
                    && !prev.is_some_and(|p| matches!(p, b'g' | b'k')) {
                        out.push("hh");
                    }
            }
            b'j' => out.push("jh"),
            b'k' => out.push("k"),
            b'l' => out.push("l"),
            b'm' => out.push("m"),
            b'n' => out.push("n"),
            b'p' => out.push("p"),
            b'q' => out.push("k"),
            b'r' => out.push("r"),
            b's' => out.push(if prev.is_some_and(is_vowel_byte) && next.is_some_and(is_vowel_byte) { "z" } else { "s" }),
            b't' => out.push("t"),
            b'v' => out.push("v"),
            b'w' => out.push("w"),
            b'x' => out.extend(["k", "s"]),
            b'z' => out.push("z"),
            b'0' => out.extend(["z", "ih", "r", "ow"]),
            b'1' => out.extend(["w", "ah", "n"]),
            b'2' => out.extend(["t", "uw"]),
            b'3' => out.extend(["th", "r", "iy"]),
            b'4' => out.extend(["f", "ao", "r"]),
            b'5' => out.extend(["f", "ay", "v"]),
            b'6' => out.extend(["s", "ih", "k", "s"]),
            b'7' => out.extend(["s", "eh", "v", "ah", "n"]),
            b'8' => out.extend(["ey", "t"]),
            b'9' => out.extend(["n", "ay", "n"]),
            _ => {}
        }
        i += 1;
    }

    (!out.is_empty()).then(|| out.into_iter().map(str::to_owned).collect())
}

fn is_vowel_byte(b: u8) -> bool {
    matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y')
}
