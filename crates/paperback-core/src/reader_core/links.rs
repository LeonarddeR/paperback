use std::{cmp::Reverse, collections::HashSet};

use crate::{
	document::{DocPos, DocumentHandle, MarkerType, is_generated_id},
	parser::is_external_url,
	util::text::url_decode,
};

#[derive(Debug, Clone)]
pub struct LinkNavigation {
	pub found: bool,
	pub is_external: bool,
	pub offset: DocPos,
	pub url: String,
}

fn find_fragment_offset(doc: &DocumentHandle, fragment: &str, scoped_path: Option<&str>) -> Option<DocPos> {
	let fragment = fragment.trim_start_matches('#');
	if fragment.is_empty() {
		return None;
	}
	if let Some(path) = scoped_path {
		let key = format!("{path}#{fragment}");
		if let Some(offset) = doc.document().id_positions.get(&key) {
			return Some(*offset);
		}
	}
	doc.document().id_positions.get(fragment).copied()
}

#[must_use]
pub fn encode_url_fragment(id: &str) -> String {
	const FRAGMENT_ENCODE_SET: &percent_encoding::AsciiSet =
		&percent_encoding::CONTROLS.add(b' ').add(b'"').add(b'<').add(b'>').add(b'`').add(b'#').add(b'%');
	percent_encoding::utf8_percent_encode(id, FRAGMENT_ENCODE_SET).to_string()
}

fn section_paths(doc: &DocumentHandle) -> HashSet<&str> {
	let markers = doc.document().buffer.markers.iter();
	markers
		.filter(|marker| marker.mtype == MarkerType::SectionBreak && !marker.reference.is_empty())
		.map(|marker| marker.reference.as_str())
		.collect()
}

/// The id in a key of `id_positions`, without the path of its file. `None` when the key is the file itself.
fn id_in_key<'a>(doc: &DocumentHandle, paths: &HashSet<&str>, key: &'a str) -> Option<&'a str> {
	if paths.contains(key) {
		return None;
	}
	let mut splits = key.match_indices('#').map(|(at, _)| (&key[..at], &key[at + 1..]));
	let in_file = splits.find(|(path, id)| {
		// Without sections, an id behind a path is also kept on its own.
		if paths.is_empty() { doc.document().id_positions.contains_key(*id) } else { paths.contains(path) }
	});
	Some(in_file.map_or(key, |(_, id)| id))
}

/// The ids at or before `position` in the file it is in, without the path of that file.
fn fragments_before(doc: &DocumentHandle, position: DocPos) -> impl Iterator<Item = (&str, DocPos)> {
	let paths = section_paths(doc);
	let prefix = doc.section_path(position).map(|path| format!("{path}#"));
	let ids = doc.document().id_positions.iter().filter(move |&(_, &offset)| offset <= position);
	ids.filter_map(move |(key, &offset)| {
		let id = match &prefix {
			Some(prefix) => key.strip_prefix(prefix.as_str())?,
			None => id_in_key(doc, &paths, key).filter(|id| id.len() == key.len())?,
		};
		Some((id, offset))
	})
}

#[must_use]
pub fn nearest_fragment_before(doc: &DocumentHandle, position: DocPos) -> Option<String> {
	fragments_before(doc, position).max_by_key(|&(_, offset)| offset).map(|(id, _)| id.to_string())
}

/// The name an id has as an anchor. `None` for an id without a name or one that Paperback made up.
fn anchor_name(id: &str) -> Option<&str> {
	Some(id.trim()).filter(|name| !name.is_empty() && !is_generated_id(name))
}

/// Every anchor by its name alone. One that is also kept with the path of its file is in it twice.
fn anchors(doc: &DocumentHandle) -> impl Iterator<Item = (&str, DocPos)> {
	let paths = section_paths(doc);
	let ids = doc.document().id_positions.iter();
	ids.filter_map(move |(key, &offset)| Some((anchor_name(id_in_key(doc, &paths, key)?)?, offset)))
}

#[must_use]
pub fn has_anchors(doc: &DocumentHandle) -> bool {
	anchors(doc).next().is_some()
}

/// The last anchor at or before `position` in the file it is in, and of several in one place the first by name.
#[must_use]
pub fn nearest_anchor(doc: &DocumentHandle, position: DocPos) -> Option<String> {
	fragments_before(doc, position)
		.filter_map(|(id, offset)| Some((anchor_name(id)?, offset)))
		.max_by_key(|&(name, offset)| (offset, Reverse(name)))
		.map(|(name, _)| name.to_string())
}

/// The first anchor called `name` after `current`, or else the first from the start. Case counts only when it tells two anchors apart. The name can also be written as in a link, with its special characters encoded.
#[must_use]
pub fn find_anchor(doc: &DocumentHandle, name: &str, current: DocPos) -> Option<DocPos> {
	let find = |name: &str| {
		let lower = name.to_lowercase();
		// `false` sorts first, so an exact match wins, then one after `current`.
		anchors(doc)
			.filter(|(anchor, _)| anchor.to_lowercase() == lower)
			.min_by_key(|&(anchor, offset)| (anchor != name, offset <= current, offset))
			.map(|(_, offset)| offset)
	};
	let name = name.trim();
	find(name).or_else(|| find(url_decode(name).trim()))
}

fn find_manifest_id_for_path(doc: &DocumentHandle, path: &str) -> Option<String> {
	doc.document().manifest_items.iter().find_map(|(id, p)| if p == path { Some(id.clone()) } else { None })
}

/// Where the file at `path` starts and ends, or `None` when it couldn't be read.
fn section_bounds(doc: &DocumentHandle, path: &str) -> Option<(DocPos, DocPos)> {
	let buffer = &doc.document().buffer;
	let sections = buffer.markers.iter().filter(|marker| marker.mtype == MarkerType::SectionBreak);
	let mut from_path = sections.skip_while(|section| section.reference != path);
	let start = from_path.next()?.position;
	Some((start, from_path.next().map_or_else(|| buffer.end(), |next| next.position)))
}

#[must_use]
pub fn resolve_link(doc: &DocumentHandle, href: &str, current_position: DocPos) -> LinkNavigation {
	let href_trimmed = href.trim();
	if href_trimmed.is_empty() {
		return LinkNavigation { found: false, is_external: false, offset: DocPos::ZERO, url: String::new() };
	}
	if is_external_url(href_trimmed) {
		return LinkNavigation { found: true, is_external: true, offset: DocPos::ZERO, url: href_trimmed.to_string() };
	}
	let current_section = doc.section_path(current_position);
	// `#` alone is the top of the page it's on, as a browser has it.
	if href_trimmed == "#" {
		let position = current_position.min(doc.document().buffer.end());
		let offset = doc
			.current_marker_index(position, MarkerType::SectionBreak)
			.map_or(DocPos::ZERO, |index| doc.document().buffer.markers[index].position);
		return LinkNavigation { found: true, is_external: false, offset, url: String::new() };
	}
	if let Some(fragment) = href_trimmed.strip_prefix('#') {
		if let Some(offset) = find_fragment_offset(doc, fragment, current_section) {
			return LinkNavigation { found: true, is_external: false, offset, url: String::new() };
		}
		return LinkNavigation { found: false, is_external: false, offset: DocPos::ZERO, url: String::new() };
	}
	let mut parts = href_trimmed.splitn(2, '#');
	let file_path = parts.next().unwrap_or_default();
	let fragment = parts.next().unwrap_or_default();
	if let Some(manifest_id) = find_manifest_id_for_path(doc, file_path)
		&& doc.document().spine_items.contains(&manifest_id)
	{
		let Some((section_start, section_end)) = section_bounds(doc, file_path) else {
			return LinkNavigation { found: false, is_external: false, offset: DocPos::ZERO, url: String::new() };
		};
		let offset = if !fragment.is_empty()
			&& let Some(found) = find_fragment_offset(doc, fragment, Some(file_path))
			&& found >= section_start
			&& found < section_end
		{
			found
		} else {
			section_start
		};
		return LinkNavigation { found: true, is_external: false, offset, url: String::new() };
	}
	// Fallback for formats like CHM that store id_positions with "{path}#{id}" keys.
	if !fragment.is_empty()
		&& let Some(offset) = find_fragment_offset(doc, fragment, Some(file_path))
	{
		return LinkNavigation { found: true, is_external: false, offset, url: String::new() };
	}
	// Direct file-path lookup (covers fragment-less CHM links and fallback for fragment misses).
	if let Some(&offset) = doc.document().id_positions.get(file_path) {
		return LinkNavigation { found: true, is_external: false, offset, url: String::new() };
	}
	let current_chapter = current_section.filter(|_| !doc.document().spine_items.is_empty());
	if !fragment.is_empty()
		&& let Some(offset) = find_fragment_offset(doc, fragment, current_chapter)
	{
		return LinkNavigation { found: true, is_external: false, offset, url: String::new() };
	}
	LinkNavigation { found: false, is_external: false, offset: DocPos::ZERO, url: String::new() }
}

#[cfg(test)]
mod tests {
	use std::collections::HashMap;

	use super::*;
	use crate::document::{Document, DocumentBuffer, Marker, MarkerType, generated_id};

	fn sample_link_doc_handle() -> DocumentHandle {
		let mut buffer = DocumentBuffer::with_content("x".repeat(220));
		for (position, path) in [(0, "chapter1.xhtml"), (100, "chapter2.xhtml")] {
			buffer.add_marker(Marker::new(MarkerType::SectionBreak, position.into()).with_reference(path.to_string()));
		}
		let mut manifest_items = HashMap::new();
		manifest_items.insert("id1".to_string(), "chapter1.xhtml".to_string());
		manifest_items.insert("id2".to_string(), "chapter2.xhtml".to_string());
		let mut id_positions = HashMap::new();
		id_positions.insert("chapter1.xhtml#intro".to_string(), DocPos::from_raw(10));
		id_positions.insert("chapter2.xhtml#target".to_string(), DocPos::from_raw(120));
		id_positions.insert("global".to_string(), DocPos::from_raw(180));
		let mut doc = Document::new();
		doc.set_buffer(buffer);
		doc.spine_items = vec!["id1".to_string(), "id2".to_string()];
		doc.manifest_items = manifest_items;
		doc.id_positions = id_positions;
		DocumentHandle::new(doc)
	}

	#[test]
	fn resolve_link_handles_empty_and_external_hrefs() {
		let doc = sample_link_doc_handle();
		let empty = resolve_link(&doc, "  ", 0.into());
		assert!(!empty.found);
		let ext = resolve_link(&doc, "https://example.com", 0.into());
		assert!(ext.found);
		assert!(ext.is_external);
		assert_eq!(ext.url, "https://example.com");
	}

	#[test]
	fn resolve_link_fragment_prefers_current_section_scoped_id() {
		let doc = sample_link_doc_handle();
		let result = resolve_link(&doc, "#target", 150.into());
		assert!(result.found);
		assert!(!result.is_external);
		assert_eq!(result.offset, 120);
	}

	#[test]
	fn resolve_link_fragment_falls_back_to_global_id() {
		let doc = sample_link_doc_handle();
		let result = resolve_link(&doc, "#global", 150.into());
		assert!(result.found);
		assert_eq!(result.offset, 180);
	}

	#[test]
	fn resolve_link_file_path_uses_section_start_when_no_fragment() {
		let doc = sample_link_doc_handle();
		let result = resolve_link(&doc, "chapter2.xhtml", 0.into());
		assert!(result.found);
		assert_eq!(result.offset, 100);
	}

	#[test]
	fn resolve_link_file_path_uses_fragment_within_section_bounds() {
		let doc = sample_link_doc_handle();
		let result = resolve_link(&doc, "chapter2.xhtml#target", 0.into());
		assert!(result.found);
		assert_eq!(result.offset, 120);
	}

	#[test]
	fn resolve_link_file_path_ignores_fragment_outside_section_bounds() {
		let doc = sample_link_doc_handle();
		let result = resolve_link(&doc, "chapter2.xhtml#intro", 0.into());
		assert!(result.found);
		assert_eq!(result.offset, 100);
	}

	#[test]
	fn resolve_link_bare_hash_goes_to_the_top_of_its_page() {
		let doc = sample_link_doc_handle();
		assert_eq!(resolve_link(&doc, "#", 150.into()).offset, 100);
		assert_eq!(resolve_link(&doc, "#", 50.into()).offset, 0);
		let single = sample_single_file_doc_handle();
		let result = resolve_link(&single, " # ", 60.into());
		assert!(result.found && !result.is_external);
		assert_eq!(result.offset, 0);
	}

	#[test]
	fn resolve_link_returns_not_found_for_unknown_targets() {
		let doc = sample_link_doc_handle();
		let result = resolve_link(&doc, "missing.xhtml#none", 0.into());
		assert!(!result.found);
	}

	fn sample_single_file_doc_handle() -> DocumentHandle {
		let mut id_positions = HashMap::new();
		id_positions.insert("top".to_string(), DocPos::from_raw(10));
		id_positions.insert("middle".to_string(), DocPos::from_raw(50));
		id_positions.insert("scoped".to_string(), DocPos::from_raw(8));
		id_positions.insert("some.xhtml#scoped".to_string(), DocPos::from_raw(40));
		let mut doc = Document::new();
		doc.set_buffer(DocumentBuffer::with_content("x".repeat(220)));
		doc.id_positions = id_positions;
		DocumentHandle::new(doc)
	}

	#[test]
	fn nearest_fragment_picks_latest_id_at_or_before_position() {
		let doc = epub_with_anchors(&[&[("intro", 10), ("mid", 50)], &[("target", 20)]]);
		assert_eq!(nearest_fragment_before(&doc, 60.into()), Some("mid".to_string()));
		assert_eq!(nearest_fragment_before(&doc, 30.into()), Some("intro".to_string()));
		assert_eq!(nearest_fragment_before(&doc, 120.into()), Some("target".to_string()));
	}

	#[test]
	fn nearest_fragment_returns_none_before_first_id_in_section() {
		let doc = epub_with_anchors(&[&[("intro", 10), ("mid", 50)], &[("target", 20)]]);
		assert_eq!(nearest_fragment_before(&doc, 5.into()), None);
	}

	#[test]
	fn nearest_fragment_ignores_ids_from_other_sections_and_bare_duplicates() {
		let doc = epub_with_anchors(&[&[("intro", 10), ("mid", 50)], &[("target", 20)]]);
		assert_eq!(nearest_fragment_before(&doc, 110.into()), None);
	}

	/// `files` holds the anchors of each file of an EPUB, which has a hundred characters per file and every anchor under its file's path as well as, for the first with that name, on its own.
	fn epub_with_anchors(files: &[&[(&str, usize)]]) -> DocumentHandle {
		let mut buffer = DocumentBuffer::with_content("x".repeat(files.len() * 100));
		let mut doc = Document::new();
		for (index, anchors) in files.iter().enumerate() {
			let path = format!("text/{index}.xhtml");
			buffer.add_marker(Marker::new(MarkerType::SectionBreak, (index * 100).into()).with_reference(path.clone()));
			for &(name, at) in *anchors {
				let position = DocPos::from_raw(index * 100 + at);
				doc.id_positions.entry(name.to_string()).or_insert(position);
				doc.id_positions.insert(format!("{path}#{name}"), position);
			}
			doc.spine_items.push(path.clone());
			doc.manifest_items.insert(path.clone(), path);
		}
		doc.set_buffer(buffer);
		DocumentHandle::new(doc)
	}

	/// A help file, which keeps the start of each topic under its path and the anchors in it only behind that path.
	fn help_with_anchors(topics: &[&[(&str, usize)]]) -> DocumentHandle {
		let mut buffer = DocumentBuffer::with_content("x".repeat(topics.len() * 100));
		let mut doc = Document::new();
		for (index, anchors) in topics.iter().enumerate() {
			let path = format!("/topic{index}.htm");
			let start = DocPos::from_raw(index * 100);
			buffer.add_marker(Marker::new(MarkerType::SectionBreak, start).with_reference(path.clone()));
			for &(name, at) in *anchors {
				doc.id_positions.insert(format!("{path}#{name}"), DocPos::from_raw(index * 100 + at));
			}
			doc.id_positions.insert(path, start);
		}
		doc.set_buffer(buffer);
		DocumentHandle::new(doc)
	}

	fn page_with_ids(ids: &[(&str, usize)]) -> DocumentHandle {
		let mut doc = Document::new();
		doc.set_buffer(DocumentBuffer::with_content("x".repeat(100)));
		doc.id_positions = ids.iter().map(|&(id, at)| (id.to_string(), DocPos::from_raw(at))).collect();
		DocumentHandle::new(doc)
	}

	fn anchor(doc: &DocumentHandle, name: &str, from: usize) -> Option<DocPos> {
		find_anchor(doc, name, from.into())
	}

	#[test]
	fn an_anchor_is_found_by_its_name_alone() {
		let epub = epub_with_anchors(&[&[("art.1.1", 10)], &[("art.2.1", 20), ("art.2.2", 60)]]);
		assert_eq!(anchor(&epub, "art.2.2", 0), Some(160.into()));
		assert_eq!(anchor(&epub, " art.1.1 ", 150), Some(10.into()));
		assert_eq!(anchor(&sample_single_file_doc_handle(), "middle", 0), Some(50.into()));
	}

	#[test]
	fn an_anchor_used_in_several_files_leads_to_the_next_one() {
		let epub = epub_with_anchors(&[&[("notes", 10)], &[("notes", 20)], &[("notes", 30)]]);
		assert_eq!(anchor(&epub, "notes", 0), Some(10.into()));
		assert_eq!(anchor(&epub, "notes", 10), Some(120.into()));
		assert_eq!(anchor(&epub, "notes", 120), Some(230.into()));
		assert_eq!(anchor(&epub, "notes", 230), Some(10.into()), "past the last one it starts over");
	}

	#[test]
	fn an_anchor_used_once_is_found_from_its_own_place() {
		assert_eq!(anchor(&epub_with_anchors(&[&[("art.1", 10)]]), "art.1", 10), Some(10.into()));
	}

	#[test]
	fn capitals_matter_only_when_they_tell_two_anchors_apart() {
		let epub = epub_with_anchors(&[&[("ART.1", 10), ("note", 20)], &[("Note", 30)]]);
		assert_eq!(anchor(&epub, "art.1", 0), Some(10.into()));
		assert_eq!(anchor(&epub, "Note", 0), Some(130.into()));
		assert_eq!(anchor(&epub, "note", 20), Some(20.into()));
		assert_eq!(anchor(&epub, "NOTE", 20), Some(130.into()));
	}

	#[test]
	fn what_names_no_anchor_finds_nothing() {
		let epub = epub_with_anchors(&[&[("art.1", 10)]]);
		for name in ["art.2", "art", "", "  ", "#art.1", "text/0.xhtml#art.1"] {
			assert_eq!(anchor(&epub, name, 0), None, "{name:?}");
		}
	}

	#[test]
	fn the_nearest_anchor_is_the_last_one_in_the_same_file() {
		let epub = epub_with_anchors(&[&[("art.1", 10), ("art.2", 50)], &[("art.3", 20)]]);
		assert_eq!(nearest_anchor(&epub, 50.into()).as_deref(), Some("art.2"));
		assert_eq!(nearest_anchor(&epub, 49.into()).as_deref(), Some("art.1"));
		assert_eq!(nearest_anchor(&epub, 110.into()), None);
		assert_eq!(nearest_anchor(&sample_single_file_doc_handle(), 60.into()).as_deref(), Some("middle"));
	}

	#[test]
	fn of_several_anchors_in_one_place_the_nearest_is_the_first_by_name() {
		for _ in 0..20 {
			let epub = epub_with_anchors(&[&[("chapter.2", 10), ("art.2", 10), ("section.2", 10), ("book", 5)]]);
			assert_eq!(nearest_anchor(&epub, 30.into()).as_deref(), Some("art.2"));
		}
	}

	#[test]
	fn made_up_ids_are_no_anchors() {
		let (first, second) = (generated_id("page_0"), generated_id("page_1"));
		let pages = page_with_ids(&[(&first, 0), (&second, 50)]);
		assert!(!has_anchors(&pages));
		assert_eq!(nearest_anchor(&pages, 60.into()), None);
		assert_eq!(anchor(&pages, &second, 0), None);
		let with_anchor = page_with_ids(&[(&first, 0), ("install", 20), (&second, 50)]);
		assert!(has_anchors(&with_anchor));
		assert_eq!(nearest_anchor(&with_anchor, 60.into()).as_deref(), Some("install"));
	}

	#[test]
	fn a_chapter_that_cannot_be_read_leaves_the_others_their_own_anchors() {
		let mut epub =
			epub_with_anchors(&[&[("art.1", 10)], &[("art.2", 10)], &[("art.2", 20), ("art.3", 30)]]).into_document();
		let missing = "text/missing.xhtml".to_string();
		epub.spine_items.insert(1, missing.clone());
		epub.manifest_items.insert(missing.clone(), missing);
		let epub = DocumentHandle::new(epub);
		assert_eq!(nearest_anchor(&epub, 115.into()).as_deref(), Some("art.2"));
		assert_eq!(nearest_anchor(&epub, 250.into()).as_deref(), Some("art.3"));
		assert_eq!(resolve_link(&epub, "#art.2", 250.into()).offset, 220);
		assert_eq!(resolve_link(&epub, "text/1.xhtml", 0.into()).offset, 100);
		assert_eq!(resolve_link(&epub, "text/2.xhtml#art.3", 0.into()).offset, 230);
		assert!(!resolve_link(&epub, "text/missing.xhtml#art.1", 0.into()).found);
	}

	#[test]
	fn the_topics_of_a_help_file_are_no_anchors() {
		let help = help_with_anchors(&[&[("install", 10)], &[("remove", 20)]]);
		assert_eq!(nearest_anchor(&help, 50.into()).as_deref(), Some("install"));
		assert_eq!(nearest_anchor(&help, 110.into()), None);
		assert_eq!(anchor(&help, "remove", 0), Some(120.into()));
		assert_eq!(anchor(&help, "/topic1.htm", 0), None);
		assert!(!has_anchors(&help_with_anchors(&[&[], &[]])));
		assert!(!resolve_link(&help, "/missing.htm#install", 50.into()).found);
	}

	#[test]
	fn an_anchor_can_have_a_number_sign_in_its_name() {
		let page = page_with_ids(&[("top", 10), ("String#upcase", 50)]);
		assert_eq!(anchor(&page, "String#upcase", 0), Some(50.into()));
		assert_eq!(anchor(&page, "upcase", 0), None);
		assert_eq!(nearest_anchor(&page, 60.into()).as_deref(), Some("String#upcase"));
		let epub = epub_with_anchors(&[&[("C#", 10)], &[("C#", 20)]]);
		assert_eq!(anchor(&epub, "c#", 10), Some(120.into()));
		assert_eq!(nearest_anchor(&epub, 130.into()).as_deref(), Some("C#"));
	}

	#[test]
	fn files_without_sections_of_their_own_can_share_an_anchor() {
		let daisy = page_with_ids(&[("note", 10), ("one.html#note", 10), ("two.html#note", 60)]);
		assert_eq!(anchor(&daisy, "note", 10), Some(60.into()));
		assert_eq!(anchor(&daisy, "two.html#note", 0), None);
		assert_eq!(nearest_anchor(&daisy, 20.into()).as_deref(), Some("note"));
	}

	#[test]
	fn an_anchor_can_be_written_as_in_a_link() {
		let page = page_with_ids(&[("caf\u{e9}", 50), ("a%20b", 10), ("a b", 20)]);
		assert_eq!(anchor(&page, "caf%C3%A9", 0), Some(50.into()));
		assert_eq!(anchor(&page, "a%20b", 0), Some(10.into()), "as it is typed comes first");
	}

	#[test]
	fn spaces_around_the_name_of_an_anchor_do_not_count() {
		let page = page_with_ids(&[(" ", 10), ("chapter2 ", 50)]);
		assert_eq!(nearest_anchor(&page, 60.into()).as_deref(), Some("chapter2"));
		assert_eq!(anchor(&page, "chapter2", 0), Some(50.into()));
		assert_eq!(nearest_anchor(&page, 20.into()), None);
	}

	#[test]
	fn encode_url_fragment_escapes_unsafe_characters() {
		assert_eq!(encode_url_fragment("plain-id_1"), "plain-id_1");
		assert_eq!(encode_url_fragment("with space"), "with%20space");
		assert_eq!(encode_url_fragment("a#b%c"), "a%23b%25c");
	}

	#[test]
	fn nearest_fragment_uses_bare_ids_for_single_file_documents() {
		let doc = sample_single_file_doc_handle();
		assert_eq!(nearest_fragment_before(&doc, 60.into()), Some("middle".to_string()));
		assert_eq!(nearest_fragment_before(&doc, 45.into()), Some("top".to_string()));
		assert_eq!(nearest_fragment_before(&doc, 5.into()), None);
	}
}
