use std::{
	collections::HashMap,
	io::{Read, Seek},
};

use roxmltree::{Document as XmlDocument, Node, ParsingOptions};
use zip::ZipArchive;

use super::{
	href::resolve_href,
	spine::SectionMeta,
	toc::{compute_nav_offset, convert_navpoint, extract_link_text},
};
use crate::{
	document::{DocPos, NavList, TocItem},
	util::zip::read_zip_entry_by_name,
};

/// The kinds of `nav` shown elsewhere, or, as the landmarks are, meant for the reading system.
const OTHER_KINDS: [&str; 5] = ["toc", "doc-toc", "page-list", "doc-pagelist", "landmarks"];

/// The lists a book has besides its contents and pages, such as its illustrations or maps.
pub(super) fn build_nav_lists<R: Read + Seek>(
	archive: &mut ZipArchive<R>,
	nav_path: Option<&str>,
	ncx_path: Option<&str>,
	sections: &[SectionMeta],
	id_positions: &HashMap<String, DocPos>,
) -> Vec<NavList> {
	let mut lists = nav_path.map_or_else(Vec::new, |path| {
		read_lists(archive, path, "nav", |nav| list_from_nav(nav, path, sections, id_positions))
	});
	if lists.is_empty()
		&& let Some(path) = ncx_path
	{
		lists = read_lists(archive, path, "navList", |list| list_from_ncx(list, path, sections, id_positions));
	}
	tracing::debug!(lists = lists.len(), "epub navigation lists built");
	lists
}

fn read_lists<R: Read + Seek>(
	archive: &mut ZipArchive<R>,
	path: &str,
	tag: &str,
	convert: impl Fn(Node) -> Option<NavList>,
) -> Vec<NavList> {
	let Ok(content) = read_zip_entry_by_name(archive, path) else {
		return Vec::new();
	};
	let options = ParsingOptions { allow_dtd: true, ..ParsingOptions::default() };
	let Ok(document) = XmlDocument::parse_with_options(&content, options) else {
		return Vec::new();
	};
	let lists = document.descendants().filter(|node| node.tag_name().name() == tag).filter_map(convert);
	lists.filter(|list| !list.name.is_empty() && !list.items.is_empty()).collect()
}

fn list_from_nav(
	nav: Node,
	path: &str,
	sections: &[SectionMeta],
	id_positions: &HashMap<String, DocPos>,
) -> Option<NavList> {
	let mut kinds = nav.attributes().filter(|attribute| matches!(attribute.name(), "type" | "role"));
	if kinds.any(|kind| {
		kind.value()
			.split_ascii_whitespace()
			.any(|part| OTHER_KINDS.iter().any(|other| part.eq_ignore_ascii_case(other)))
	}) {
		return None;
	}
	let heading =
		nav.descendants().find(|node| matches!(node.tag_name().name(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6"));
	let name = heading
		.map(extract_link_text)
		.filter(|name| !name.is_empty())
		.or_else(|| nav.attribute("aria-label").map(|label| label.trim().to_string()))?;
	let items = nav
		.descendants()
		.filter(|node| node.tag_name().name() == "a")
		.filter_map(|link| {
			let reference = resolve_href(path, link.attribute("href")?);
			let offset = compute_nav_offset(&reference, sections, id_positions);
			Some(TocItem::new(extract_link_text(link), reference, offset))
		})
		.filter(|item| !item.name.is_empty())
		.collect();
	Some(NavList { name, items })
}

fn list_from_ncx(
	list: Node,
	path: &str,
	sections: &[SectionMeta],
	id_positions: &HashMap<String, DocPos>,
) -> Option<NavList> {
	let label = list.children().find(|node| node.tag_name().name() == "navLabel")?;
	let targets = list.children().filter(|node| node.tag_name().name() == "navTarget");
	let items = targets.filter_map(|target| convert_navpoint(target, sections, id_positions, path)).collect();
	Some(NavList { name: extract_link_text(label), items })
}

#[cfg(test)]
mod tests {
	use crate::{
		document::{DocLen, ParseSettings},
		parser::epub::fixture,
		session::DocumentSession,
		util::test_support::TempDir,
	};

	const CONTAINER: &str = r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="EPUB/mill.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
	const PACKAGE: &str = r#"<package version="3.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>The Mill</dc:title></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="ncx" href="mill.ncx" media-type="application/x-dtbncx+xml"/><item id="one" href="one.xhtml" media-type="application/xhtml+xml"/></manifest><spine toc="ncx"><itemref idref="one"/></spine></package>"#;
	const CHAPTER: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>-</title></head><body><p>Cover.</p><p id="mill">The mill turns.</p><p id="river">The river runs.</p></body></html>"#;
	const NAV: &str = r#"<nav epub:type="toc"><h1>Contents</h1><ol><li><a href="one.xhtml">Cover</a></li></ol></nav>
<nav epub:type="page-list"><h2>Pages</h2><ol><li><a href="one.xhtml#mill">1</a></li></ol></nav>
<nav epub:type="landmarks"><h2>Landmarks</h2><ol><li><a epub:type="bodymatter" href="one.xhtml">Start</a></li></ol></nav>
<nav epub:type="loi"><h2>List of
	<i>Illustrations</i></h2><ol><li><span>Part one</span><ol><li><a href="one.xhtml#mill">The mill</a></li></ol></li><li><a href="one.xhtml#river">The <b>river</b></a></li><li><a href="one.xhtml"> </a></li></ol></nav>
<nav aria-label="Maps"><ol><li><a href="one.xhtml#river">The valley</a></li></ol></nav>
<nav epub:type="lot"><h2>Tables</h2><ol/></nav>
<nav epub:type="lov"><ol><li><a href="one.xhtml">No name for the list</a></li></ol></nav>"#;
	const NCX: &str = r#"<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><navMap/><navList><navLabel><text>Plates</text></navLabel><navTarget><navLabel><text>The river</text></navLabel><content src="one.xhtml#river"/></navTarget></navList></ncx>"#;

	fn open(dir: &TempDir, nav: &str) -> DocumentSession {
		let nav = format!(
			r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>-</title></head><body>{nav}</body></html>"#
		);
		let files = [
			("META-INF/container.xml", CONTAINER),
			("EPUB/mill.opf", PACKAGE),
			("EPUB/nav.xhtml", &nav),
			("EPUB/mill.ncx", NCX),
			("EPUB/one.xhtml", CHAPTER),
		];
		let book = fixture::write(dir, &files.map(|(name, content)| (name, content.to_string())));
		DocumentSession::new(&book, "", "", ParseSettings::default()).expect("open the book")
	}

	/// Each list with its entries and the line each one leads to.
	fn lists(nav: &str) -> Vec<(String, Vec<(String, String)>)> {
		let dir = TempDir::new("epub-nav-lists");
		let session = open(&dir, nav);
		let lists = session.book_lists(0.into());
		let line = |offset| session.get_line_text(offset).trim().to_string();
		lists
			.into_iter()
			.map(|list| {
				(list.name, list.entries.items.into_iter().map(|item| (item.text, line(item.offset))).collect())
			})
			.collect()
	}

	fn entry(name: &str, line: &str) -> (String, String) {
		(name.to_string(), line.to_string())
	}

	#[test]
	fn the_lists_that_are_not_contents_or_pages_are_kept_under_their_headings() {
		let illustrations = vec![entry("The mill", "The mill turns."), entry("The river", "The river runs.")];
		let maps = vec![entry("The valley", "The river runs.")];
		assert_eq!(lists(NAV), [("List of Illustrations".to_string(), illustrations), ("Maps".to_string(), maps)]);
	}

	#[test]
	fn the_lists_of_an_ncx_are_read_where_the_navigation_document_has_none() {
		let plates = vec![entry("The river", "The river runs.")];
		assert_eq!(lists("<p>-</p>"), [("Plates".to_string(), plates)]);
	}

	#[test]
	fn the_entry_last_passed_is_the_closest() {
		let dir = TempDir::new("epub-nav-lists-closest");
		let session = open(&dir, NAV);
		let illustrations = |position| session.book_lists(position).swap_remove(0).entries;
		let river = illustrations(0.into()).items[1].offset;
		assert_eq!(illustrations(0.into()).closest_index, -1);
		assert_eq!(illustrations(river.saturating_sub(DocLen::from_raw(1))).closest_index, 0);
		assert_eq!(illustrations(river).closest_index, 1);
	}
}
