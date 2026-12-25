//! Place-name suggestions, worked out in memory from the loaded trips.

use std::collections::HashMap;

use strsim::osa_distance;

use crate::model::Trip;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub uses: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub place: Place,
    /// A near-typo rather than a real match: show it as "did you mean?".
    pub guess: bool,
}

/// Every known place, most used first.
#[derive(Debug, Clone, Default)]
pub struct Places(Vec<Place>);

impl Places {
    pub fn new(trips: &[Trip]) -> Places {
        let mut uses = HashMap::<&str, usize>::new();
        for trip in trips {
            *uses.entry(&trip.details.from).or_default() += 1;
            *uses.entry(&trip.details.to).or_default() += 1;
        }
        let mut places: Vec<_> = uses
            .into_iter()
            .map(|(name, uses)| Place {
                name: name.into(),
                uses,
            })
            .collect();
        places.sort_by(|a, b| b.uses.cmp(&a.uses).then_with(|| a.name.cmp(&b.name)));
        Places(places)
    }

    /// The stored spelling of a place, ignoring case and outer spaces.
    pub fn find(&self, text: &str) -> Option<&str> {
        let text = text.trim();
        let same_case = self.0.iter().find(|p| p.name == text);
        let lower = text.to_lowercase();
        same_case
            .or_else(|| self.0.iter().find(|p| p.name.to_lowercase() == lower))
            .map(|p| p.name.as_str())
    }

    /// Up to 5 places: starts-with, then contains, then near-typos, each by
    /// most used. With nothing typed, the most used places.
    pub fn suggest(&self, text: &str) -> Vec<Suggestion> {
        let query = text.trim().to_lowercase();
        let mut hits: Vec<_> = self
            .0
            .iter()
            .filter_map(|place| Some((rank(&query, &place.name.to_lowercase())?, place)))
            .collect();
        // Stable, so places stay in most-used order inside each group.
        hits.sort_by_key(|(rank, _)| *rank);
        hits.truncate(5);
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

fn rank(query: &str, name: &str) -> Option<u8> {
    if name.starts_with(query) {
        return Some(0);
    }
    if name.contains(query) {
        return Some(1);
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
        assert_eq!(names("").len(), 5);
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
    }
}
