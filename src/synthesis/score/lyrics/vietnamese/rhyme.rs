/// The vowel part of a syllable: an optional /w/ glide before the nucleus,
/// the nucleus phonemes, and an optional semivowel ending.
pub(super) struct Rhyme {
    pub spelling: &'static str,
    pub medial: bool,
    pub nucleus: &'static [&'static str],
    pub glide: Option<&'static str>,
}

const fn rhyme(spelling: &'static str, medial: bool, nucleus: &'static [&'static str], glide: Option<&'static str>) -> Rhyme {
    Rhyme { spelling, medial, nucleus, glide }
}

const I: Option<&str> = Some("-i");
const U: Option<&str> = Some("-u");

/// Every vowel-letter sequence of standard spelling. Short a (ă, and a before
/// u or y) is "a"; long a is "aa".
const RHYMES: [Rhyme; 56] = [
    rhyme("a", false, &["aa"], None),
    rhyme("ă", false, &["a"], None),
    rhyme("â", false, &["@"], None),
    rhyme("e", false, &["E"], None),
    rhyme("ê", false, &["e"], None),
    rhyme("i", false, &["i"], None),
    rhyme("y", false, &["i"], None),
    rhyme("o", false, &["O"], None),
    rhyme("ô", false, &["o"], None),
    rhyme("ơ", false, &["7"], None),
    rhyme("u", false, &["u"], None),
    rhyme("ư", false, &["M"], None),
    rhyme("ai", false, &["aa"], I),
    rhyme("ao", false, &["aa"], U),
    rhyme("au", false, &["a"], U),
    rhyme("ay", false, &["a"], I),
    rhyme("âu", false, &["@"], U),
    rhyme("ây", false, &["@"], I),
    rhyme("eo", false, &["E"], U),
    rhyme("êu", false, &["e"], U),
    rhyme("ia", false, &["i", "@"], None),
    rhyme("iê", false, &["i", "@"], None),
    rhyme("iu", false, &["i"], U),
    rhyme("oa", true, &["aa"], None),
    rhyme("oă", true, &["a"], None),
    rhyme("oe", true, &["E"], None),
    rhyme("oi", false, &["O"], I),
    rhyme("ôi", false, &["o"], I),
    rhyme("ơi", false, &["7"], I),
    rhyme("oo", false, &["O"], None),
    rhyme("ua", false, &["u", "@"], None),
    rhyme("uâ", true, &["@"], None),
    rhyme("uê", true, &["e"], None),
    rhyme("ui", false, &["u"], I),
    rhyme("uô", false, &["u", "@"], None),
    rhyme("uơ", true, &["7"], None),
    rhyme("uy", true, &["i"], None),
    rhyme("ưa", false, &["M", "@"], None),
    rhyme("ưi", false, &["M"], I),
    rhyme("ưu", false, &["M"], U),
    rhyme("ươ", false, &["M", "@"], None),
    rhyme("ya", false, &["i", "@"], None),
    rhyme("yê", false, &["i", "@"], None),
    rhyme("iêu", false, &["i", "@"], U),
    rhyme("yêu", false, &["i", "@"], U),
    rhyme("oai", true, &["aa"], I),
    rhyme("oao", true, &["aa"], U),
    rhyme("oay", true, &["a"], I),
    rhyme("oeo", true, &["E"], U),
    rhyme("uây", true, &["@"], I),
    rhyme("uôi", false, &["u", "@"], I),
    rhyme("uya", true, &["i", "@"], None),
    rhyme("uyê", true, &["i", "@"], None),
    rhyme("uyu", true, &["i"], U),
    rhyme("ươi", false, &["M", "@"], I),
    rhyme("ươu", false, &["M", "@"], U),
];

pub(super) fn find(vowels: &str) -> Option<&'static Rhyme> {
    RHYMES.iter().find(|rhyme| rhyme.spelling == vowels)
}

pub(super) fn is_nucleus(phones: &[String]) -> bool {
    RHYMES.iter().any(|rhyme| {
        rhyme.nucleus.len() == phones.len()
            && rhyme.nucleus.iter().zip(phones).all(|(expected, phone)| *expected == phone.as_str())
    })
}
