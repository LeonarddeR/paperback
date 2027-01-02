use std::{
	collections::HashMap,
	io::{Read, Seek},
	mem,
};

use roxmltree::{Document as XmlDocument, Node, ParsingOptions};
use zip::ZipArchive;

use super::{
	spine::SectionMeta,
	toc::{convert_navpoint, find_nav_offset, parse_nav_list},
};
use crate::{
	document::{DocPos, NavList, TocItem},
	parser::{is_external_url, util::xml::collect_element_text},
	util::{
		text::{collapse_whitespace, trim_string},
		zip::read_zip_entry_by_name,
	},
};

/// The lists a book has of its own, such as one of its tables: those in the navigation document, or else those in the NCX.
pub(super) fn build_epub_lists<R: Read + Seek>(
	archive: &mut ZipArchive<R>,
	nav_path: Option<&str>,
	ncx_path: Option<&str>,
	sections: &[SectionMeta],
	id_positions: &HashMap<String, DocPos>,
) -> Vec<NavList> {
	type Parse = fn(&XmlDocument, &str, &[SectionMeta], &HashMap<String, DocPos>) -> Vec<NavList>;
	let in_book = |target: &str| !is_external_url(target) && find_nav_offset(target, sections, id_positions).is_some();
	let mut read = |path: &str, parse: Parse| {
		let content = read_zip_entry_by_name(archive, path).ok()?;
		let options = ParsingOptions { allow_dtd: true, ..ParsingOptions::default() };
		let document = XmlDocument::parse_with_options(&content, options).ok()?;
		let mut lists = parse(&document, path, sections, id_positions);
		for list in &mut lists {
			list.items = keep_in_book(mem::take(&mut list.items), &in_book);
		}
		lists.retain(|list| !list.items.is_empty());
		(!lists.is_empty()).then_some(lists)
	};
	let lists = nav_path
		.and_then(|path| read(path, lists_in_nav_document))
		.or_else(|| ncx_path.and_then(|path| read(path, lists_in_ncx)))
		.unwrap_or_default();
	tracing::debug!(lists = lists.len(), "epub lists built");
	lists
}

fn lists_in_nav_document(
	document: &XmlDocument,
	path: &str,
	sections: &[SectionMeta],
	id_positions: &HashMap<String, DocPos>,
) -> Vec<NavList> {
	document
		.descendants()
		.filter(is_own_list)
		.map(|nav| {
			let heading = nav
				.descendants()
				.find(|node| matches!(node.tag_name().name(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6"));
			let name = heading.map(collect_element_text).or_else(|| nav.attribute("aria-label").map(str::to_string));
			let items = nav
				.children()
				.filter(|node| matches!(node.tag_name().name(), "ol" | "ul"))
				.flat_map(|list| parse_nav_list(list, path, sections, id_positions))
				.collect();
			NavList { name: one_line(&name.unwrap_or_default()), items }
		})
		.collect()
}

/// Whether this is a `nav` that says what it lists, other than the contents, the pages or the landmarks.
fn is_own_list(node: &Node) -> bool {
	let mut kinds = node
		.attributes()
		.filter(|attribute| attribute.name() == "type")
		.flat_map(|attribute| attribute.value().split_ascii_whitespace())
		.peekable();
	node.tag_name().name() == "nav"
		&& kinds.peek().is_some()
		&& kinds.all(|kind| !["toc", "page-list", "landmarks"].iter().any(|other| kind.eq_ignore_ascii_case(other)))
}

fn lists_in_ncx(
	document: &XmlDocument,
	path: &str,
	sections: &[SectionMeta],
	id_positions: &HashMap<String, DocPos>,
) -> Vec<NavList> {
	document
		.descendants()
		.filter(|node| node.tag_name().name() == "navList")
		.map(|list| {
			let children = |name: &'static str| list.children().filter(move |node| node.tag_name().name() == name);
			let items = children("navTarget")
				.filter_map(|target| convert_navpoint(target, sections, id_positions, path))
				.map(|item| TocItem { name: one_line(&item.name), ..item })
				.collect();
			let name = children("navLabel").next().map(collect_element_text).unwrap_or_default();
			NavList { name: one_line(&name), items }
		})
		.collect()
}

fn one_line(text: &str) -> String {
	trim_string(&collapse_whitespace(text))
}

/// Leaves out the items that lead out of the book, such as to a web page, unless they hold others that don't.
fn keep_in_book(items: Vec<TocItem>, in_book: &impl Fn(&str) -> bool) -> Vec<TocItem> {
	items
		.into_iter()
		.filter_map(|mut item| {
			item.children = keep_in_book(item.children, in_book);
			if !in_book(&item.reference) {
				item.offset = item.children.first()?.offset;
			}
			Some(item)
		})
		.collect()
}

#[cfg(test)]
mod tests;
