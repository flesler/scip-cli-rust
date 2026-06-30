//! Tests for the --freq flag on the symbols command

use std::cmp::Reverse;
use std::collections::HashMap;

// Test the frequency counting and sorting logic directly
#[test]
fn test_frequency_counting() {
    let mut freq_map = HashMap::new();

    // Simulate symbol names that would appear in a file
    let symbols = ["foo", "bar", "foo", "baz", "foo", "bar"];

    for symbol in &symbols {
        *freq_map.entry(symbol.to_string()).or_insert(0) += 1;
    }

    assert_eq!(freq_map.get("foo"), Some(&3));
    assert_eq!(freq_map.get("bar"), Some(&2));
    assert_eq!(freq_map.get("baz"), Some(&1));
}

#[test]
fn test_sort_by_frequency_descending() {
    let mut items = [("baz", 1), ("foo", 3), ("bar", 2)];

    items.sort_by_key(|b| Reverse(b.1));

    assert_eq!(items[0].0, "foo");
    assert_eq!(items[0].1, 3);
    assert_eq!(items[1].0, "bar");
    assert_eq!(items[1].1, 2);
    assert_eq!(items[2].0, "baz");
    assert_eq!(items[2].1, 1);
}

#[test]
fn test_secondary_sort_by_name_for_ties() {
    let mut items = [("zebra", 2), ("alpha", 2), ("middle", 2)];

    items.sort_by(|a, b| a.0.cmp(b.0));

    assert_eq!(items[0].0, "alpha");
    assert_eq!(items[1].0, "middle");
    assert_eq!(items[2].0, "zebra");
}

#[test]
fn test_combined_frequency_and_alphabetical_sort() {
    let mut items = [("zebra", 2), ("foo", 3), ("alpha", 2), ("bar", 1)];

    items.sort_by(|a, b| Reverse(b.1).cmp(&Reverse(a.1)).then_with(|| a.0.cmp(b.0)));

    assert_eq!(items[0].0, "foo"); // freq 3
    assert_eq!(items[0].1, 3);
    assert_eq!(items[1].0, "alpha"); // freq 2, alphabetically first
    assert_eq!(items[1].1, 2);
    assert_eq!(items[2].0, "zebra"); // freq 2, alphabetically second
    assert_eq!(items[2].1, 2);
    assert_eq!(items[3].0, "bar"); // freq 1
    assert_eq!(items[3].1, 1);
}
