use crate::{
	document::{DocLen, Document, Edit, NavList, ParserContext, TocItem},
	parser::{
		Parser,
		epub::{EpubParser, fixture},
	},
	util::test_support::TempDir,
};

const CONTAINER: &str = r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="EPUB/wind.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
const PACKAGE: &str = r#"<package version="3.0" xmlns="http://www.idpf.org/2007/opf"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Wind</dc:title></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="ncx" href="wind.ncx" media-type="application/x-dtbncx+xml"/><item id="one" href="one.xhtml" media-type="application/xhtml+xml"/><item id="two" href="two.xhtml" media-type="application/xhtml+xml"/></manifest><spine toc="ncx"><itemref idref="one"/><itemref idref="two"/></spine></package>"#;
const ONE: &str =
	r#"<p>The wind turns the mill.</p><p id="t1">Wind by month.</p><p>It rests.</p><p id="t2">Wind by hour.</p>"#;
const TWO: &str = r#"<p>The river runs.</p><p id="t3">Water by month.</p>"#;
const TABLES: &str = r#"<nav epub:type="lot"><h2>Tables
	in this book</h2><ol>
	<li><span>The wind</span><ol><li><a href="one.xhtml#t1">Table 1</a></li><li><a href="one.xhtml#t2">Table 2</a></li></ol></li>
	<li><a href="two.xhtml">The river</a><ol><li><a href="two.xhtml#t3">Table 3</a></li></ol></li>
</ol></nav>"#;
const NCX: &str = r#"<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><navMap><navPoint><navLabel><text>One</text></navLabel><content src="one.xhtml"/></navPoint></navMap><pageList><navLabel><text>Pages</text></navLabel><pageTarget><navLabel><text>1</text></navLabel><content src="one.xhtml"/></pageTarget></pageList><navList><navLabel><text>Maps</text></navLabel><navTarget><navLabel><text>
	The river</text></navLabel><content src="two.xhtml#t3"/></navTarget></navList></ncx>"#;

fn page(body: &str) -> String {
	format!(
		r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>-</title></head><body>{body}</body></html>"#
	)
}

fn read(package: &str, nav: &str) -> Document {
	let dir = TempDir::new("epub-lists");
	let files = [
		("META-INF/container.xml", CONTAINER.to_string()),
		("EPUB/wind.opf", package.to_string()),
		("EPUB/nav.xhtml", page(nav)),
		("EPUB/wind.ncx", NCX.to_string()),
		("EPUB/one.xhtml", page(ONE)),
		("EPUB/two.xhtml", page(TWO)),
	];
	EpubParser.parse(&ParserContext::new(fixture::write(&dir, &files))).expect("read the book")
}

/// Each item after as many dashes as it is deep, with the line it goes to.
fn outline(document: &Document, list: &NavList) -> Vec<String> {
	fn walk(document: &Document, items: &[TocItem], level: usize, lines: &mut Vec<String>) {
		for item in items {
			let rest = document.buffer.text(item.offset..document.buffer.end());
			let line = rest.lines().next().unwrap_or_default();
			lines.push(format!("{}{}: {line}", "-".repeat(level), item.name));
			walk(document, &item.children, level + 1, lines);
		}
	}
	let mut lines = Vec::new();
	walk(document, &list.items, 0, &mut lines);
	lines
}

fn names(document: &Document) -> Vec<&str> {
	document.nav_lists.iter().map(|list| list.name.as_str()).collect()
}

#[test]
fn a_list_keeps_its_heading_and_its_groups() {
	let document = read(PACKAGE, TABLES);
	assert_eq!(names(&document), ["Tables in this book"]);
	assert_eq!(
		outline(&document, &document.nav_lists[0]),
		[
			"The wind: Wind by month.",
			"-Table 1: Wind by month.",
			"-Table 2: Wind by hour.",
			"The river: The river runs.",
			"-Table 3: Water by month.",
		]
	);
}

#[test]
fn a_list_without_a_heading_goes_by_its_label_if_it_has_one() {
	let item = r#"<ol><li><a href="one.xhtml">One</a></li></ol>"#;
	let nav = format!(r#"<nav epub:type="loi" aria-label="Pictures">{item}</nav><nav epub:type="lov">{item}</nav>"#);
	assert_eq!(names(&read(PACKAGE, &nav)), ["Pictures", ""]);
}

#[test]
fn the_contents_the_pages_and_the_landmarks_are_no_lists() {
	let others = ["toc", "page-list", "landmarks"].map(|kind| {
		format!(r#"<nav epub:type="{kind}"><h2>{kind}</h2><ol><li><a href="one.xhtml">One</a></li></ol></nav>"#)
	});
	let document = read(PACKAGE, &format!("{}{TABLES}", others.concat()));
	assert_eq!(names(&document), ["Tables in this book"]);
}

#[test]
fn what_is_outside_the_book_is_left_out() {
	let nav = r#"<nav epub:type="lot"><h2>Tables</h2><ol>
		<li><a href="https://example.org/one.xhtml">Table 8</a></li>
		<li><a href="lost.xhtml#t9">Table 9</a></li>
		<li><span>Elsewhere</span><ol><li><a href="https://example.org/t10">Table 10</a></li></ol></li>
		<li><a href="https://example.org/river">The river</a><ol><li><a href="two.xhtml#t3">Table 3</a></li></ol></li>
	</ol></nav><nav epub:type="loi"><h2>Pictures</h2><ol><li><a href="https://example.org/p1">Picture 1</a></li></ol></nav>"#;
	let document = read(PACKAGE, nav);
	assert_eq!(names(&document), ["Tables"]);
	assert_eq!(outline(&document, &document.nav_lists[0]), ["The river: Water by month.", "-Table 3: Water by month."]);
}

#[test]
fn the_ncx_is_used_when_the_navigation_document_has_no_lists() {
	let without_nav = PACKAGE.replace(r#" properties="nav""#, "");
	let contents = r#"<nav epub:type="toc"><ol><li><a href="one.xhtml">One</a></li></ol></nav>"#;
	for (package, nav) in [(PACKAGE, contents), (without_nav.as_str(), TABLES)] {
		let document = read(package, nav);
		assert_eq!(names(&document), ["Maps"]);
		assert_eq!(outline(&document, &document.nav_lists[0]), ["The river: Water by month."]);
	}
	assert_eq!(names(&read(PACKAGE, TABLES)), ["Tables in this book"]);
}

#[test]
fn an_edit_earlier_in_the_text_moves_a_list_along() {
	let mut document = read(PACKAGE, TABLES);
	let before = outline(&document, &document.nav_lists[0]);
	document.replace_ranges(vec![Edit {
		start: 0.into(),
		end: DocLen::of("The wind").as_pos(),
		text: "A breeze from the sea".to_string(),
	}]);
	assert_eq!(outline(&document, &document.nav_lists[0]), before);
}
