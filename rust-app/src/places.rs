//! Place-name suggestions, worked out in memory from the loaded trips.

use std::collections::HashMap;

use strsim::osa_distance;

use crate::model::{Mode, Trip, TripDetails};
use crate::names;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The most used spelling.
    pub name: String,
    /// How often it was used, under any spelling.
    pub uses: usize,
    key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub place: Place,
    /// A near-typo rather than a real match: show it as "did you mean?".
    pub guess: bool,
}

/// The most "did you mean?" guesses to offer.
const GUESSES: usize = 5;

/// Known places, most used first. Spellings of the same place are one entry.
#[derive(Debug, Clone, Default)]
pub struct Places(Vec<Place>);

/// The known places for each mode: a bus stop is not offered for a train trip.
#[derive(Debug, Clone, Default)]
pub struct PlaceBook {
    pub all: Places,
    bus: Places,
    train: Places,
}

impl PlaceBook {
    pub fn new(trips: &[Trip]) -> PlaceBook {
        let of = |mode| Places::new(trips.iter().filter(move |t| t.details.mode == mode));
        PlaceBook {
            all: Places::new(trips),
            bus: of(Mode::Bus),
            train: of(Mode::Train),
        }
    }

    pub fn of(&self, mode: Mode) -> &Places {
        match mode {
            Mode::Bus => &self.bus,
            Mode::Train => &self.train,
        }
    }

    /// The trip with its places in their usual spelling. Every new trip goes
    /// through this, however it was entered.
    pub fn tidy(&self, details: &TripDetails) -> TripDetails {
        let places = self.of(details.mode);
        let name = |text: &str| {
            let known = places.find(text).map(String::from);
            known.unwrap_or_else(|| names::clean(text))
        };
        TripDetails {
            from: name(&details.from),
            to: name(&details.to),
            ..details.clone()
        }
    }
}

impl Places {
    pub fn new<'a>(trips: impl IntoIterator<Item = &'a Trip>) -> Places {
        let mut uses = HashMap::<&str, usize>::new();
        for trip in trips {
            *uses.entry(&trip.details.from).or_default() += 1;
            *uses.entry(&trip.details.to).or_default() += 1;
        }
        let mut spellings: Vec<_> = uses.into_iter().collect();
        spellings.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let mut merged = HashMap::<String, Place>::new();
        for (name, uses) in spellings {
            let key = names::key(name);
            // The first spelling seen is the most used one, so it gives the name.
            let place = merged.entry(key.clone()).or_insert_with(|| Place {
                name: names::clean(name),
                uses: 0,
                key,
            });
            place.uses += uses;
        }
        let mut places: Vec<_> = merged.into_values().collect();
        places.sort_by(|a, b| b.uses.cmp(&a.uses).then_with(|| a.name.cmp(&b.name)));
        Places(places)
    }

    /// The usual spelling of a place, whichever way it was typed.
    pub fn find(&self, text: &str) -> Option<&str> {
        let key = names::key(text);
        let place = self.0.iter().find(|p| !key.is_empty() && p.key == key);
        place.map(|p| p.name.as_str())
    }

    /// Every match: starts-with, then contains, then a few near-typos, each by
    /// most used. With nothing typed, every place.
    pub fn suggest(&self, text: &str) -> Vec<Suggestion> {
        let query = names::clean(text).to_lowercase();
        let query_key = names::key(text);
        let mut hits: Vec<_> = self
            .0
            .iter()
            .filter_map(|place| Some((rank(&query, &query_key, place)?, place)))
            .collect();
        // Stable, so places stay in most-used order inside each group.
        hits.sort_by_key(|(rank, _)| *rank);
        let real = hits.iter().filter(|(rank, _)| *rank < 2).count();
        hits.truncate(real + GUESSES);
        hits.into_iter()
            .map(|(rank, place)| Suggestion {
                place: place.clone(),
                guess: rank == 2,
            })
            .collect()
    }

    /// The best "did you mean?" for a place that is not known.
    pub fn guess(&self, text: &str) -> Option<String> {
        self.suggest(text)
            .into_iter()
            .find(|s| s.guess)
            .map(|s| s.place.name)
    }
}

fn rank(query: &str, query_key: &str, place: &Place) -> Option<u8> {
    let name = &place.name.to_lowercase();
    // The key also matches, so "Park" finds "Pk".
    let by_key = !query_key.is_empty();
    if name.starts_with(query) || (by_key && place.key.starts_with(query_key)) {
        return Some(0);
    }
    if name.contains(query) || (by_key && place.key.contains(query_key)) {
        return Some(1);
    }
    if !names::same_numbers(query_key, &place.key) {
        return None;
    }
    let length = query.chars().count();
    let allowed = match length {
        0..=2 => return None,
        3..=4 => 1,
        _ => 2,
    };
    // Also compare with the start of the name, to catch a typo part-way through.
    let start: String = name.chars().take(length).collect();
    let near = osa_distance(query, name) <= allowed
        || (length >= 4 && osa_distance(query, &start) < allowed);
    near.then_some(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> Places {
        let list = [
            ("Clementi", 412),
            ("Dover", 398),
            ("Buona Vista", 351),
            ("SIM", 290),
            ("Clementi Int", 64),
            ("Jurong East", 48),
            ("Opp Clementi Stn", 40),
            ("Bugis", 15),
        ];
        Places(
            list.iter()
                .map(|&(n, uses)| Place {
                    name: n.into(),
                    uses,
                    key: names::key(n),
                })
                .collect(),
        )
    }

    fn names(text: &str) -> Vec<(String, bool)> {
        places()
            .suggest(text)
            .into_iter()
            .map(|s| (s.place.name, s.guess))
            .collect()
    }

    #[test]
    fn order_is_starts_with_then_contains_then_typos() {
        let hit = |n: &str| (n.to_string(), false);
        assert_eq!(
            names(" CLEM"),
            [
                hit("Clementi"),
                hit("Clementi Int"),
                hit("Opp Clementi Stn")
            ]
        );
        assert_eq!(names("vista"), [hit("Buona Vista")]);
        assert_eq!(names("Clemnti"), [("Clementi".to_string(), true)]);
        assert_eq!(names("Bouna"), [("Buona Vista".to_string(), true)]);
        assert_eq!(names("").len(), 8, "nothing typed shows every place");
        assert!(names("Woodlands").is_empty());
        assert!(
            names("SMU").is_empty(),
            "short names must not match loosely"
        );
    }

    #[test]
    fn find_keeps_the_stored_spelling() {
        assert_eq!(places().find(" clementi "), Some("Clementi"));
        assert_eq!(places().find("Clement"), None);
        assert_eq!(places().guess("Dovr").as_deref(), Some("Dover"));
        assert_eq!(
            places().find("opposite clementi station"),
            Some("Opp Clementi Stn")
        );
        assert_eq!(places().find(" "), None);
    }

    fn trip(mode: Mode, from: &str, to: &str) -> Trip {
        Trip {
            id: 1,
            number: 1,
            date: "2026-01-01".parse().unwrap(),
            details: TripDetails {
                mode,
                from: from.into(),
                to: to.into(),
                fare: 1.into(),
            },
            created_at: None,
        }
    }

    #[test]
    fn each_mode_has_its_own_places_and_spellings_are_merged() {
        let book = PlaceBook::new(&[
            trip(Mode::Bus, "Opp Nanyang JC", "Blk 456"),
            trip(Mode::Bus, "Opp Nanyang JC", "Blk 456"),
            trip(Mode::Bus, "Opp Nanyang Jc", "Blk 456"),
            trip(Mode::Train, "Yishun", "Sixth Avenue"),
        ]);
        let list = |mode| {
            let all = book.of(mode).suggest("");
            all.into_iter()
                .map(|s| (s.place.name, s.place.uses))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            list(Mode::Bus),
            [
                ("Blk 456".to_string(), 3),
                ("Opp Nanyang JC".to_string(), 3)
            ]
        );
        assert_eq!(
            list(Mode::Train),
            [("Sixth Avenue".to_string(), 1), ("Yishun".to_string(), 1)]
        );
        // An old stray spelling is not copied into new trips.
        let tidy = book.tidy(&trip(Mode::Bus, "Opp Nanyang Jc", " New  Place").details);
        assert_eq!(
            (tidy.from.as_str(), tidy.to.as_str()),
            ("Opp Nanyang JC", "New Place")
        );
        let tidy = book.tidy(&trip(Mode::Train, "sixth ave", "YISHUN").details);
        assert_eq!(
            (tidy.from.as_str(), tidy.to.as_str()),
            ("Sixth Avenue", "Yishun")
        );
    }
}
