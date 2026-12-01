//! Epic colours. An epic keeps the colour it has in Jira ("Epic Colour" on
//! Data Center, "Issue color" on Cloud); epics without one get a colour
//! from our own palette, spread so that epics shown together differ.

use std::collections::{BTreeMap, HashMap};

/// Jira Data Center's epic colours, `ghx-label-1` … `ghx-label-14`. Cloud's
/// `color_1` … `color_14` keys use the same slots.
const JIRA_LABELS: [&str; 14] = [
    "#8d542e", "#ff8b00", "#ffab00", "#0052cc", "#505f79", "#60a222", "#cc4388", "#5243aa", "#ff8f73",
    "#2684ff", "#008da6", "#6b778c", "#00875a", "#de350b",
];

/// Cloud's "Issue color" names.
const JIRA_NAMES: &[(&str, &str)] = &[
    ("dark_grey", "#243859"),
    ("dark_gray", "#243859"),
    ("dark_yellow", "#fa9920"),
    ("yellow", "#fac304"),
    ("dark_blue", "#2a53cc"),
    ("dark_teal", "#2aa3bf"),
    ("green", "#58d8a4"),
    ("purple", "#8677d9"),
    ("dark_purple", "#5244aa"),
    ("orange", "#fa7353"),
    ("blue", "#3884ff"),
    ("teal", "#34c7e6"),
    ("grey", "#6b778c"),
    ("gray", "#6b778c"),
    ("dark_green", "#128759"),
    ("dark_orange", "#dd350d"),
];

/// Colours for epics Jira has none for: well apart from each other, and
/// readable with white text in both themes.
pub const PALETTE: [&str; 12] = [
    "#2563eb", "#d97706", "#059669", "#db2777", "#7c3aed", "#0891b2", "#dc2626", "#65a30d", "#c026d3",
    "#ea580c", "#0d9488", "#4f46e5",
];

/// The hex colour a Jira colour value stands for: `ghx-label-4`,
/// `color_4`, a Cloud name such as `dark_blue`, or a hex code.
pub fn from_jira(value: &str) -> Option<String> {
    let v = value.trim().to_lowercase();
    let slot = v.strip_prefix("ghx-label-").or_else(|| v.strip_prefix("color_"));
    if let Some(n) = slot {
        return n
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| JIRA_LABELS.get(i))
            .map(|c| c.to_string());
    }
    if let Some((_, hex)) = JIRA_NAMES.iter().find(|(name, _)| *name == v.replace([' ', '-'], "_")) {
        return Some(hex.to_string());
    }
    let hex = v.strip_prefix('#')?;
    (matches!(hex.len(), 3 | 6) && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| format!("#{hex}"))
}

/// A colour for every epic: its Jira colour when it has one, else a palette
/// colour. Each epic starts from a slot fixed by its key, so its colour
/// stays put from sync to sync; when that slot is taken it moves to the
/// least-used one, so epics shown together are told apart.
pub fn assign<'a>(epics: impl IntoIterator<Item = (&'a str, Option<&'a str>)>) -> HashMap<String, String> {
    let epics: BTreeMap<&str, Option<&str>> = epics.into_iter().collect();
    let mut colors = HashMap::new();
    let mut used = [0usize; PALETTE.len()];
    let mut waiting = Vec::new();
    // First every epic that keeps its colour or gets its own slot…
    for (key, jira) in &epics {
        if let Some(c) = jira {
            colors.insert(key.to_string(), c.to_string());
            continue;
        }
        let slot = home_slot(key);
        if used[slot] == 0 {
            used[slot] = 1;
            colors.insert(key.to_string(), PALETTE[slot].to_string());
        } else {
            waiting.push(*key);
        }
    }
    // …then the ones whose slot was taken, each to the least-used colour
    // nearest its own.
    for key in waiting {
        let home = home_slot(key);
        let slot = (0..PALETTE.len())
            .map(|step| (home + step) % PALETTE.len())
            .min_by_key(|&s| used[s])
            .expect("non-empty palette");
        used[slot] += 1;
        colors.insert(key.to_string(), PALETTE[slot].to_string());
    }
    colors
}

/// FNV-1a: stable across runs and platforms, unlike `DefaultHasher`.
fn home_slot(key: &str) -> usize {
    let hash = key
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    (hash % PALETTE.len() as u64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn reads_jira_colour_values() {
        assert_eq!(from_jira("ghx-label-4").as_deref(), Some("#0052cc"));
        assert_eq!(from_jira("ghx-label-14").as_deref(), Some("#de350b"));
        assert_eq!(from_jira("color_1").as_deref(), Some("#8d542e"));
        assert_eq!(from_jira("dark_blue").as_deref(), Some("#2a53cc"));
        assert_eq!(from_jira("Purple").as_deref(), Some("#8677d9"));
        assert_eq!(from_jira("#A1B2C3").as_deref(), Some("#a1b2c3"));
        assert_eq!(from_jira("ghx-label-0"), None);
        assert_eq!(from_jira("ghx-label-15"), None);
        assert_eq!(from_jira("#xyz"), None);
        assert_eq!(from_jira(""), None);
    }

    #[test]
    fn jira_colours_are_kept() {
        let c = assign([("A-1", Some("#0052cc")), ("A-2", None)]);
        assert_eq!(c["A-1"], "#0052cc");
        assert!(PALETTE.contains(&c["A-2"].as_str()));
    }

    #[test]
    fn epics_without_a_colour_all_differ_while_the_palette_lasts() {
        let keys: Vec<String> = (1..=PALETTE.len()).map(|n| format!("MED-{n}")).collect();
        let c = assign(keys.iter().map(|k| (k.as_str(), None)));
        let distinct: HashSet<&String> = c.values().collect();
        assert_eq!(distinct.len(), PALETTE.len());
    }

    #[test]
    fn past_the_palette_colours_are_reused_evenly() {
        let keys: Vec<String> = (1..=PALETTE.len() * 2).map(|n| format!("E-{n}")).collect();
        let c = assign(keys.iter().map(|k| (k.as_str(), None)));
        for colour in PALETTE {
            assert_eq!(c.values().filter(|v| *v == colour).count(), 2, "{colour}");
        }
    }

    #[test]
    fn colours_do_not_depend_on_the_order_epics_come_in() {
        let keys = ["ABC-7", "ABC-9", "ABC-100", "XYZ-1", "XYZ-12"];
        let forward = assign(keys.iter().map(|k| (*k, None)));
        let backward = assign(keys.iter().rev().map(|k| (*k, None)));
        assert_eq!(forward, backward);
    }

    #[test]
    fn an_epic_in_its_own_slot_keeps_it() {
        let key = "ABC-7";
        assert_eq!(assign([(key, None)])[key], PALETTE[home_slot(key)]);
    }
}
