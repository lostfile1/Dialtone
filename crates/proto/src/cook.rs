//! What a stove makes of what was caught and grown, and what the museum
//! of a world keeps; and the marks one gets by one's name for doing things.

use crate::field::{Group, THINGS};

/// The first of the meals among the things.
pub const MEALS: u8 = 36;
/// (the meal, what goes in: which and how many)
pub const RECIPES: [(u8, &[(u8, u32)]); 7] = [
    (36, &[(1, 1)]),
    (37, &[(0, 2), (26, 1)]),
    (38, &[(5, 1)]),
    (39, &[(8, 1), (28, 1)]),
    (40, &[(26, 2)]),
    (41, &[(28, 1)]),
    (42, &[(9, 1), (26, 1)]),
];
/// What goes into a meal.
pub fn recipe(meal: u8) -> Option<&'static [(u8, u32)]> {
    RECIPES.iter().find(|r| r.0 == meal).map(|r| r.1)
}
/// What the museum takes: everything that swims or is dug up, but no boot.
pub fn shown(what: u8) -> bool {
    what != 11 && THINGS.get(what as usize).is_some_and(|t| matches!(t.1, Group::Fish | Group::Dug))
}
/// How many things the museum of a world can hold.
pub fn museum_size() -> usize {
    (0..THINGS.len() as u8).filter(|w| shown(*w)).count()
}

/// (what it is called, and what it is for)
pub const BADGES: [(&str, &str); 14] = [
    ("First catch", "caught a fish"),
    ("Digger", "dug something up"),
    ("Gardener", "picked something you grew"),
    ("Cook", "cooked a meal"),
    ("Patron", "gave something to the museum"),
    ("Curator", "gave the museum five things"),
    ("Trader", "traded with someone"),
    ("Saver", "had 100 coins"),
    ("Rich", "had 1000 coins"),
    ("Champion", "came first in a contest"),
    ("Player", "won ten games"),
    ("Generous", "gave someone a present"),
    ("Bidder", "won an auction"),
    ("Angler", "caught every kind of fish"),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn meals_are_made_of_what_there_is() {
        assert_eq!(THINGS[MEALS as usize].1, Group::Meal);
        for (meal, needs) in RECIPES {
            assert_eq!(THINGS[meal as usize].1, Group::Meal);
            assert!(!needs.is_empty() && needs.iter().all(|(w, n)| *n > 0 && matches!(THINGS[*w as usize].1, Group::Fish | Group::Crop)));
            // cooking is worth it
            let raw: u32 = needs.iter().map(|(w, n)| crate::shop::worth(*w).unwrap() * n).sum();
            assert!(crate::shop::worth(meal).unwrap() > raw);
        }
        assert_eq!(THINGS.iter().filter(|t| t.1 == Group::Meal).count(), RECIPES.len());
        assert_eq!(museum_size(), 23);
        assert!(!shown(11) && shown(0) && shown(23) && !shown(24) && !shown(36));
    }
}
