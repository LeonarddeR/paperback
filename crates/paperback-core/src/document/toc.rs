use super::position::DocPos;

#[derive(Debug, Clone)]
pub struct TocItem {
	pub name: String,
	pub reference: String,
	pub offset: DocPos,
	pub children: Vec<Self>,
	/// The line the entry is in, where that says more than `name` does, as "Word 18: CONCUR (kun-KUR)" does for "CONCUR". A heading made from the entry reads this.
	pub title_line: Option<String>,
}

/// A list a book has of its own besides its table of contents, such as one of its tables.
#[derive(Debug, Clone)]
pub struct NavList {
	/// Empty when the book gives it no name.
	pub name: String,
	pub items: Vec<TocItem>,
}

impl TocItem {
	#[must_use]
	pub const fn new(name: String, reference: String, offset: DocPos) -> Self {
		Self { name, reference, offset, children: Vec::new(), title_line: None }
	}
}
