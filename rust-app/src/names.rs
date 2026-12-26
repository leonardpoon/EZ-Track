//! Tidies place names on their way into the database, and works out when two
//! spellings mean the same place.
//!
//! Only safe differences are folded: spacing, letter case, punctuation and the
//! usual sign abbreviations. Typos are never corrected here, because real names
//! can be one letter apart ("Exit A" and "Exit B", "Blk 3" and "Blk 8").

/// (short form on signs, full word). "St" is left out: it is Street or Saint.
const SHORT_FORMS: &[(&str, &str)] = &[
    ("aft", "after"),
    ("ave", "avenue"),
    ("bef", "before"),
    ("bldg", "building"),
    ("blvd", "boulevard"),
    ("cplx", "complex"),
    ("ctr", "centre"),
    ("center", "centre"),
    ("dr", "drive"),
    ("gdns", "gardens"),
    ("hosp", "hospital"),
    ("hse", "house"),
    ("hts", "heights"),
    ("int", "interchange"),
    ("jln", "jalan"),
    ("lib", "library"),
    ("lor", "lorong"),
    ("natl", "national"),
    ("nth", "north"),
    ("opp", "opposite"),
    ("pde", "parade"),
    ("pk", "park"),
    ("rd", "road"),
    ("sch", "school"),
    ("sec", "secondary"),
    ("sgoon", "serangoon"),
    ("spore", "singapore"),
    ("sq", "square"),
    ("sth", "south"),
    ("stn", "station"),
    ("ter", "terminal"),
    ("terr", "terrace"),
    ("tg", "tanjong"),
    ("twr", "tower"),
    ("upp", "upper"),
    ("wlands", "woodlands"),
];

/// The name as it should be stored: single spaces, plain apostrophes, and no
/// spaces around "/". Letter case and wording stay as typed.
pub fn clean(name: &str) -> String {
    let plain = name.replace(['\u{2018}', '\u{2019}', '`'], "'");
    let words: Vec<&str> = plain.split_whitespace().collect();
    words.join(" ").replace(" /", "/").replace("/ ", "/")
}

/// Two names with the same key are the same place.
pub fn key(name: &str) -> String {
    let lower = clean(name).to_lowercase().replace(['\'', '.'], "");
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|word| {
            let full = SHORT_FORMS.iter().find(|(short, _)| *short == word);
            full.map_or(word, |(_, full)| *full)
        })
        .collect();
    words.join(" ")
}

/// Whether a near-match may be offered as a typo of `name`. Block numbers and
/// exit letters must agree, or it is simply a different place.
pub fn same_numbers(typed_key: &str, name_key: &str) -> bool {
    let is_mark = |w: &&str| w.chars().count() == 1 || w.chars().any(|c| c.is_ascii_digit());
    typed_key
        .split(' ')
        .filter(is_mark)
        .all(|mark| name_key.split(' ').any(|w| w == mark))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleaning_keeps_the_wording() {
        assert_eq!(clean("  Opp   Blk\u{a0}123 "), "Opp Blk 123");
        assert_eq!(clean("Bishan Stn / Junction 8"), "Bishan Stn/Junction 8");
        assert_eq!(clean("Ibis S\u{2019}pore"), "Ibis S'pore");
        assert_eq!(clean(" \u{a0} "), "");
    }

    #[test]
    fn same_place_same_key() {
        for (a, b) in [
            ("Opp Nanyang JC", "opp nanyang Jc"),
            ("King Albert Pk Stn", "King Albert Park Station"),
            ("Sixth Ave", "Sixth Avenue"),
            ("W'lands Checkpt", "Woodlands Checkpt"),
            ("Marine Terr Stn Exit 4", "Marine Terrace Stn Exit 4"),
        ] {
            assert_eq!(key(a), key(b));
        }
    }

    #[test]
    fn different_places_stay_apart() {
        for (a, b) in [
            ("Yishun", "Yishun Stn"),
            ("Bishan Stn Exit A", "Bishan Stn Exit B"),
            ("Blk 3", "Blk 32"),
            ("Blk 123", "Opp Blk 123"),
            ("Bef Yishun Rd", "Aft Yishun Rd"),
            ("Nanyang JC", "Nanyagn JC"),
        ] {
            assert_ne!(key(a), key(b));
        }
        assert!(!same_numbers(&key("Blk 85"), &key("Blk 87")));
        assert!(!same_numbers(
            &key("Bihsan Stn Exit A"),
            &key("Bishan Stn Exit B")
        ));
        assert!(same_numbers(&key("Bihsan Stn"), &key("Bishan Stn Exit B")));
    }
}
