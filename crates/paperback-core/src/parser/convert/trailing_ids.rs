//! The ids with no text after them yet. When a block starts a new line, they belong to that line.

use std::mem;

use super::line_builder::LineBuilder;

#[derive(Default)]
pub(super) struct TrailingIds {
	ids: Vec<String>,
	/// Where the text before them ends.
	text_end: usize,
}

impl TrailingIds {
	pub(super) fn push(&mut self, id: &str, text: &LineBuilder) {
		let text_end = text.text_end();
		if self.text_end != text_end {
			self.ids.clear();
			self.text_end = text_end;
		}
		self.ids.push(id.to_string());
	}

	/// Those still at the end of `text`.
	pub(super) fn take(&mut self, text: &LineBuilder) -> Vec<String> {
		let ids = mem::take(&mut self.ids);
		if self.text_end == text.text_end() { ids } else { Vec::new() }
	}
}
