use std::collections::HashMap;

use rstest::rstest;

use super::*;
use crate::document::DocPos;

fn sections() -> Vec<SectionMeta> {
	vec![
		SectionMeta { path: "OEBPS/chapter1.xhtml".to_string(), start: 0.into(), end: 100.into() },
		SectionMeta { path: "OEBPS/chapter2.xhtml".to_string(), start: 100.into(), end: 250.into() },
	]
}

#[rstest]
fn returns_the_matching_sections_start_when_reference_has_no_fragment() {
	let offset = compute_nav_offset("OEBPS/chapter2.xhtml", &sections(), &HashMap::new());
	assert_eq!(offset, 100);
}

#[rstest]
fn resolves_a_fragment_within_its_section_via_qualified_id() {
	let mut id_positions = HashMap::new();
	id_positions.insert("OEBPS/chapter2.xhtml#section1".to_string(), DocPos::from_raw(150));
	let offset = compute_nav_offset("OEBPS/chapter2.xhtml#section1", &sections(), &id_positions);
	assert_eq!(offset, 150);
}

#[rstest]
fn falls_back_to_section_start_when_fragment_id_is_outside_the_section_bounds() {
	// An id whose position lies outside this section's [start, end) must not be trusted for its fragment.
	let mut id_positions = HashMap::new();
	id_positions.insert("OEBPS/chapter2.xhtml#section1".to_string(), DocPos::from_raw(5));
	let offset = compute_nav_offset("OEBPS/chapter2.xhtml#section1", &sections(), &id_positions);
	assert_eq!(offset, 100);
}

#[rstest]
fn falls_back_to_section_start_when_fragment_id_is_missing() {
	let offset = compute_nav_offset("OEBPS/chapter2.xhtml#missing", &sections(), &HashMap::new());
	assert_eq!(offset, 100);
}

#[rstest]
fn resolves_a_bare_fragment_when_the_path_does_not_match_any_section() {
	let mut id_positions = HashMap::new();
	id_positions.insert("section1".to_string(), DocPos::from_raw(42));
	let offset = compute_nav_offset("unknown.xhtml#section1", &sections(), &id_positions);
	assert_eq!(offset, 42);
}

#[rstest]
fn falls_back_to_matching_by_file_name_case_insensitively_when_the_full_path_does_not_match() {
	let offset = compute_nav_offset("Text/Chapter2.XHTML", &sections(), &HashMap::new());
	assert_eq!(offset, 100);
}

#[rstest]
fn returns_zero_when_nothing_matches() {
	let offset = compute_nav_offset("nowhere/missing.xhtml", &sections(), &HashMap::new());
	assert_eq!(offset, 0);
}

#[rstest]
#[case("<span>Part One</span>")]
#[case("<span> Part\n One </span>")]
fn a_group_without_a_link_keeps_its_name(#[case] label: &str) {
	let list = format!(
		r#"<ol><li>{label}<ol><li><a href="chapter1.xhtml">Chapter 1</a></li><li><a href="chapter2.xhtml">Chapter 2</a></li></ol></li></ol>"#
	);
	let document = XmlDocument::parse(&list).expect("a list");
	let items = parse_nav_list(document.root_element(), "OEBPS/nav.xhtml", &sections(), &HashMap::new());
	assert_eq!(items.len(), 1);
	assert_eq!(items[0].name, "Part One");
	assert_eq!(items[0].children.iter().map(|item| item.name.as_str()).collect::<Vec<_>>(), ["Chapter 1", "Chapter 2"]);
}

#[rstest]
fn a_group_without_a_link_goes_to_its_first_item() {
	let list = r#"<ol><li><span>Part Two</span><ol><li><a href="chapter2.xhtml">Chapter 2</a></li></ol></li></ol>"#;
	let document = XmlDocument::parse(list).expect("a list");
	let items = parse_nav_list(document.root_element(), "OEBPS/nav.xhtml", &sections(), &HashMap::new());
	assert_eq!((items[0].name.as_str(), items[0].offset.get()), ("Part Two", 100));
}

#[rstest]
fn a_link_inside_other_markup_is_still_an_items_own() {
	let list = r#"<ol><li><p><a href="chapter2.xhtml">Chapter 2</a></p></li></ol>"#;
	let document = XmlDocument::parse(list).expect("a list");
	let items = parse_nav_list(document.root_element(), "OEBPS/nav.xhtml", &sections(), &HashMap::new());
	assert_eq!((items[0].name.as_str(), items[0].offset.get()), ("Chapter 2", 100));
}
