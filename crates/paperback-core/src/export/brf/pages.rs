//! Braille set out on pages: wrapped to the line length, spaced with blank lines, and written as braille ASCII.
use std::{iter, mem};

use braille_kit::cell::{BLANK, north_american_ascii};

/// Cells left clear on each side of a centered line. BANA asks for three; a fourth is what tells a centered line from an indented one when the file is read back.
const CENTERED_MARGIN: usize = 4;

/// Dots 2 and 5, which a line across the page is made of.
const SEPARATOR: char = '\u{2812}';
const SEPARATOR_LEN: usize = 12;

/// Blank cells between a page's number and the text on its line, which BANA asks for at least three of.
const NUMBER_MARGIN: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Setting {
	Centered,
	/// The blank cells before its first line, and before the lines it runs over onto.
	Indented {
		first: usize,
		runover: usize,
	},
	/// A line across the page, whatever the text drew it with.
	Separator,
}

#[derive(Debug)]
pub(super) struct Block {
	pub cells: String,
	pub setting: Setting,
	pub blank_before: bool,
	/// A heading at the foot of a page belongs on the next, with what it heads.
	pub keep_with_next: bool,
}

/// The words of `cells` in lines of at most `width`, the first after `first` blank cells and the rest after `runover`. Blank cells between words are kept, as they set a table's columns apart, except where a line ends. `room` is the cells each line has for text, by its place among them: `width`, or fewer beside a page's number.
fn wrap(cells: &str, first: usize, runover: usize, width: usize, room: impl Fn(usize) -> usize) -> Vec<String> {
	// An indent of more than half the line, as deep lists and code have on a narrow one, would leave a word or two a line.
	let (first, runover) = (first.min(width / 2), runover.min(width / 2));
	// A word that only fits a line without the indent, such as a rule drawn across a braille page, is better whole than indented.
	let first_word = cells.trim_matches(BLANK).split(BLANK).next().unwrap_or_default().chars().count();
	let first = if first_word <= width { first.min(width - first_word) } else { first };
	let mut lines = Vec::new();
	let mut line = blanks(first);
	let mut line_len = first;
	let mut is_empty = true;
	let mut gap = 0;
	for word in cells.trim_matches(BLANK).split(BLANK) {
		if word.is_empty() {
			gap += 1;
			continue;
		}
		let mut word = word;
		let mut word_len = word.chars().count();
		if !is_empty && line_len + gap + word_len > room(lines.len()) {
			lines.push(mem::replace(&mut line, blanks(runover)));
			line_len = runover;
			is_empty = true;
		}
		if !is_empty {
			line.push_str(&blanks(gap));
			line_len += gap;
		}
		// Longer than a whole line, as a web address can be. It is cut with nothing to show it, since a hyphen would read as part of it.
		loop {
			let end = room(lines.len());
			if line_len + word_len <= end {
				break;
			}
			// The next line may have room for the whole word.
			if end < width {
				lines.push(String::new());
				continue;
			}
			let fitting = width - line_len;
			let (head, tail) = super::super::split_after_chars(word, fitting);
			line.push_str(head);
			lines.push(mem::replace(&mut line, blanks(runover)));
			line_len = runover;
			word = tail;
			word_len -= fitting;
		}
		line.push_str(word);
		line_len += word_len;
		is_empty = false;
		gap = 1;
	}
	if !is_empty {
		lines.push(line);
	}
	lines
}

fn blanks(count: usize) -> String {
	iter::repeat_n(BLANK, count).collect()
}

fn centered(line: &str, width: usize) -> String {
	let mut centered = blanks(width.saturating_sub(line.chars().count()) / 2);
	centered.push_str(line);
	centered
}

/// The lines of a block, with `room` as [`wrap`] takes it.
fn set_out(block: &Block, width: usize, room: impl Fn(usize) -> usize) -> Vec<String> {
	// What is centered reaches as far to the right as it leaves blank on the left.
	let centered_room = |line| (room(line) * 2).saturating_sub(width);
	match block.setting {
		Setting::Indented { first, runover } => wrap(&block.cells, first, runover, width, room),
		Setting::Separator => {
			let len = SEPARATOR_LEN.min(width);
			let separator = centered(&iter::repeat_n(SEPARATOR, len).collect::<String>(), width);
			if centered_room(0) < len { vec![String::new(), separator] } else { vec![separator] }
		}
		Setting::Centered => {
			let margins = CENTERED_MARGIN * 2;
			let most = if width > margins * 2 { width - margins } else { width };
			let lines = wrap(&block.cells, 0, 0, most, |line| centered_room(line).min(most));
			lines.iter().map(|line| centered(line, width)).collect()
		}
	}
}

/// Each block on a line of its own, with nothing but its braille.
fn unwrapped(block: &Block) -> String {
	match block.setting {
		Setting::Separator => iter::repeat_n(SEPARATOR, SEPARATOR_LEN).collect(),
		_ => block.cells.trim_matches(BLANK).to_string(),
	}
}

/// The pages being written, and the lines of the last one so far.
struct Pages<'a> {
	out: String,
	lines: Vec<String>,
	width: usize,
	/// 0 is one page of any length.
	height: usize,
	/// A page's number in braille, when pages have one.
	number: Option<&'a dyn Fn(usize) -> String>,
	finished: usize,
}

impl Pages<'_> {
	fn is_full(&self) -> bool {
		self.height > 0 && self.lines.len() == self.height
	}

	fn has_room_for(&self, lines: usize) -> bool {
		self.height == 0 || self.lines.len() + lines <= self.height
	}

	/// The cells for text on the line `ahead` of the next one.
	fn room(&self, ahead: usize) -> usize {
		let Some(number) = self.number else { return self.width };
		let line = self.lines.len() + ahead;
		if line % self.height < self.height - 1 {
			return self.width;
		}
		let number = number(self.finished + line / self.height + 1);
		self.width.saturating_sub(number.chars().count() + NUMBER_MARGIN)
	}

	fn push(&mut self, line: String) {
		if self.is_full() {
			self.end_page();
		}
		self.lines.push(line);
	}

	fn end_page(&mut self) {
		self.finished += 1;
		if let Some(number) = self.number {
			let number = number(self.finished);
			self.lines.resize(self.height, String::new());
			if let Some(last) = self.lines.last_mut() {
				let gap = self.width.saturating_sub(last.chars().count() + number.chars().count());
				last.push_str(&blanks(gap));
				last.push_str(&number);
			}
		}
		for line in self.lines.drain(..) {
			push_line(&mut self.out, &line);
		}
		if self.height > 0 {
			self.out.push('\x0c');
		}
	}
}

/// `number` gives a page's number in braille, which goes at the right of its last line, as BANA has it. Without lines or pages to put them on, there are none.
pub(super) fn write(blocks: &[Block], width: usize, height: usize, number: Option<&dyn Fn(usize) -> String>) -> String {
	if width == 0 {
		let mut out = String::new();
		for line in blocks.iter().map(unwrapped).filter(|line| !line.is_empty()) {
			push_line(&mut out, &line);
		}
		return out;
	}
	// On a page of one line, a number would leave none for what doesn't fit beside it.
	let number = number.filter(|_| height > 1);
	let mut pages = Pages { out: String::new(), lines: Vec::new(), width, height, number, finished: 0 };
	let is_blank = |block: &Block| block.setting != Setting::Separator && block.cells.trim_matches(BLANK).is_empty();
	let blocks: Vec<&Block> = blocks.iter().filter(|block| !is_blank(block)).collect();
	for (index, block) in blocks.iter().enumerate() {
		let is_heading_run = index > 0 && blocks[index - 1].keep_with_next;
		if height > 0 && !pages.lines.is_empty() && block.keep_with_next && !is_heading_run {
			let needed = kept_together(&blocks[index..], width);
			if needed <= height && !pages.has_room_for(needed) {
				pages.end_page();
			}
		}
		if block.blank_before && !pages.lines.is_empty() && pages.has_room_for(1) {
			pages.push(String::new());
		}
		for line in set_out(block, width, |line| pages.room(line)) {
			pages.push(line);
		}
	}
	if !pages.lines.is_empty() {
		pages.end_page();
	}
	pages.out
}

/// The lines a run of headings takes up with the first line of what it heads, counting the blank lines between.
fn kept_together(blocks: &[&Block], width: usize) -> usize {
	let mut needed = 0;
	for block in blocks {
		needed += usize::from(block.blank_before);
		if !block.keep_with_next {
			return needed + 1;
		}
		needed += set_out(block, width, |_| width).len();
	}
	needed
}

fn push_line(out: &mut String, line: &str) {
	out.extend(line.trim_end_matches(BLANK).chars().filter_map(north_american_ascii));
	out.push_str("\r\n");
}
