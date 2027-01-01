//! What costs coins in a world besides furniture: special hats, outfits,
//! coats for a pet, a bike and a boat. Each has a name of its kind, as in
//! "hat:2", under which a world keeps who has bought it.

pub const FANCY: [&str; 6] = ["none", "crown", "halo", "pirate hat", "space helmet", "headphones"];
pub const OUTFITS: [&str; 5] = ["none", "suit", "armour", "space suit", "robe"];
pub const SHINES: [&str; 5] = ["none", "golden", "ghost", "neon", "midnight"];
pub const BIKE: &str = "ride:bike";
pub const BOAT: &str = "ride:boat";
/// a rod that catches bigger and rarer fish, and a shovel that finds rarer things
pub const ROD: &str = "tool:rod";
pub const SHOVEL: &str = "tool:shovel";

/// All there is, with what it is called and what it costs unless the owner
/// of a world says otherwise.
pub fn all() -> Vec<(String, String, u32)> {
    let mut v = vec![];
    let row = |v: &mut Vec<(String, String, u32)>, what: &str, names: &[&str], prices: &[u32]| {
        for (i, n) in names.iter().enumerate().skip(1) {
            v.push((format!("{what}:{i}"), n.to_string(), prices[i - 1]));
        }
    };
    row(&mut v, "hat", &FANCY, &[200, 120, 90, 150, 60]);
    row(&mut v, "outfit", &OUTFITS, &[120, 220, 180, 100]);
    row(&mut v, "shine", &SHINES, &[250, 150, 180, 120]);
    v.push((BIKE.into(), "bike".into(), 100));
    v.push((BOAT.into(), "boat".into(), 150));
    v.push((ROD.into(), "rod".into(), 160));
    v.push((SHOVEL.into(), "shovel".into(), 120));
    v
}
pub fn name(kind: &str) -> Option<String> {
    all().into_iter().find(|w| w.0 == kind).map(|w| w.1)
}
pub fn kind(what: &str, n: u8) -> String {
    format!("{what}:{n}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_one_has_a_price() {
        let a = all();
        assert_eq!(a.len(), 5 + 4 + 4 + 4);
        assert!(a.iter().all(|w| w.2 > 0 && !w.1.is_empty()));
        assert_eq!((name("hat:1").as_deref(), name("ride:boat").as_deref(), name("hat:0"), name("hat:6")), (Some("crown"), Some("boat"), None, None));
    }
}
