//! Plain text whose writer broke every line at the edge of the screen, read back as paragraphs, since braille has line ends of its own.
use std::{collections::HashSet, iter};

use crate::{
	document::{DocumentBuffer, DocumentHandle},
	parser::layout::is_cjk,
};

/// Past this, a file's longest lines are whole paragraphs and not lines broken at a margin.
const WIDEST_MARGIN: usize = 140;
const NARROWEST_MARGIN: usize = 40;

/// How far short of the margin a line may stop with the next word still taken not to have fit, since writers and older editors don't fill every line.
const SLACK: usize = 6;

struct Line<'a> {
	text: &'a str,
	indent: usize,
	/// Where the line ends, with its indent.
	width: usize,
	first_word: usize,
}

impl<'a> Line<'a> {
	fn new(line: &'a str) -> Self {
		const TAB: usize = 8;
		let text = line.trim();
		let lead = &line[..line.len() - line.trim_start().len()];
		let indent = lead.chars().map(|character| if character == '\t' { TAB } else { 1 }).sum();
		let first_word = text.split_whitespace().next().map_or(0, |word| word.chars().count());
		Self { text, indent, width: indent + text.chars().count(), first_word }
	}

	/// Whether the line ends where it does because `next` opens with a word there was no room for.
	fn is_filled(&self, next: &Self, margin: usize) -> bool {
		self.width + 1 + next.first_word + SLACK > margin && self.width * 4 <= margin * 5
	}

	fn opens_in_capitals(&self) -> bool {
		self.text.chars().find(|character| character.is_alphabetic()).is_some_and(char::is_uppercase)
			&& self.text.contains(char::is_lowercase)
	}

	fn ends_a_sentence(&self) -> bool {
		let text = self.text.trim_end_matches(['"', '\'', ')', ']', '_', '*', '\u{2019}', '\u{201d}', '\u{bb}']);
		text.ends_with(['.', '!', '?', ':', '\u{2026}', '\u{3002}', '\u{ff01}', '\u{ff1f}'])
	}

	fn has_columns(&self) -> bool {
		self.text.contains("   ") || self.text.contains('\t')
	}

	fn is_bulleted(&self) -> bool {
		["- ", "* ", "\u{2022} ", "+ "].iter().any(|bullet| self.text.starts_with(bullet))
	}

	/// Opens with a number or one letter and its punctuation, as `12.` or `b)`.
	fn is_numbered(&self) -> bool {
		let label = self.text.split_whitespace().next().unwrap_or_default();
		let Some(name) = label.strip_suffix(['.', ')']) else { return false };
		let name = name.strip_prefix('(').unwrap_or(name);
		!name.is_empty() && (name.chars().all(|c| c.is_ascii_digit() || c == '.') || name.chars().count() == 1)
	}
}

/// `doc` with [`join`] done to its text, or `None` when there is nothing to join.
pub(super) fn joined(doc: &DocumentHandle) -> Option<DocumentHandle> {
	let document = doc.document();
	if !document.is_plain_text || !document.buffer.markers.is_empty() {
		return None;
	}
	let text = join(&document.buffer.content)?;
	let mut document = document.clone();
	document.set_buffer(DocumentBuffer::with_content(text));
	Some(DocumentHandle::new(document))
}

/// `text` with the lines of each paragraph joined, or `None` when its line breaks aren't from wrapping. Verse, tables, and lists keep theirs.
fn join(text: &str) -> Option<String> {
	let lines: Vec<Line> = text.split('\n').map(Line::new).collect();
	let margin = margin(&lines)?;
	let words: HashSet<&str> = text.split(|character: char| !character.is_alphabetic()).collect();
	let mut joined = String::with_capacity(text.len());
	let mut is_changed = false;
	for (index, block) in lines.split(|line| line.text.is_empty()).enumerate() {
		if index > 0 {
			joined.push('\n');
		}
		let breaks = breaks(block, margin);
		for (index, line) in block.iter().enumerate() {
			if index > 0 && breaks[index] {
				joined.push('\n');
			} else if index > 0 {
				is_changed = true;
				join_on(&mut joined, line.text, &words);
				continue;
			}
			joined.extend(iter::repeat_n(' ', line.indent));
			joined.push_str(line.text);
		}
		if !block.is_empty() {
			joined.push('\n');
		}
	}
	// The last line has no line break of its own to give back.
	joined.pop();
	is_changed.then_some(joined)
}

/// The column the lines were broken at.
fn margin(lines: &[Line]) -> Option<usize> {
	let mut widths: Vec<usize> = lines
		.windows(2)
		.filter(|pair| !pair[0].text.is_empty() && !pair[1].text.is_empty())
		.map(|pair| pair[0].width)
		.collect();
	widths.sort_unstable();
	let margin = *widths.get(widths.len().checked_sub(1)? * 19 / 20)?;
	(NARROWEST_MARGIN..=WIDEST_MARGIN).contains(&margin).then_some(margin)
}

/// For each line of `block`, which has no blank ones, whether it starts a paragraph or keeps its place.
fn breaks(block: &[Line], margin: usize) -> Vec<bool> {
	let mut breaks = vec![true; block.len()];
	let Some(margin) = prose_margin(block, margin) else { return breaks };
	let edge = block.iter().map(|line| line.indent).min().unwrap_or(0);
	let mut start = 0;
	for index in 1..block.len() {
		let (previous, line) = (&block[index - 1], &block[index]);
		let is_filled = previous.is_filled(line, margin);
		let is_set_in = line.indent > edge;
		let is_indented_start = if block[start].indent > edge {
			line.indent >= block[start].indent
		} else if index - 1 == start {
			false
		} else {
			is_set_in != (previous.indent > edge)
		};
		breaks[index] = is_indented_start
			|| line.is_bulleted()
			|| (line.is_numbered() && (previous.ends_a_sentence() || !is_filled))
			|| (!is_filled
				&& (previous.ends_a_sentence() || (previous.width * 4 < margin * 3 && line.opens_in_capitals())));
		if breaks[index] {
			start = index;
		}
	}
	breaks
}

/// The margin `block` was wrapped at, which is further in for a quotation, or `None` if its lines end where the writer meant them to.
fn prose_margin(block: &[Line], margin: usize) -> Option<usize> {
	// Where the next item of a list starts says nothing of how full the line before it is.
	let pairs: Vec<(&Line, &Line)> = block
		.windows(2)
		.map(|pair| (&pair[0], &pair[1]))
		.filter(|(_, next)| !next.is_bulleted() && !next.is_numbered())
		.collect();
	if pairs.is_empty() {
		return None;
	}
	let share = |count: usize, of: usize| count * 100 / of;
	if share(block.iter().filter(|line| line.has_columns()).count(), block.len()) >= 40 {
		return None;
	}
	let capitals = share(pairs.iter().filter(|(_, next)| next.opens_in_capitals()).count(), pairs.len());
	// Verse opens its lines with capitals, and prose seldom does.
	if capitals >= 75 && (pairs.len() >= 3 || margin < 60) {
		return None;
	}
	let filled =
		|margin: usize| share(pairs.iter().filter(|(line, next)| line.is_filled(next, margin)).count(), pairs.len());
	if filled(margin) >= 60 {
		return Some(margin);
	}
	let own = block.iter().map(|line| line.width).max()?;
	(own * 100 >= margin * 70 && pairs.len() >= 2 && filled(own) >= 80 && capitals <= 50).then_some(own)
}

/// A hyphen at the end of a line stays unless the text has the word whole somewhere else, as a compound is as likely to break there as a word.
fn join_on(joined: &mut String, next: &str, words: &HashSet<&str>) {
	let Some(before) = joined.strip_suffix('-') else {
		let is_cjk_on = |character: Option<char>| character.is_some_and(is_cjk);
		let needs_no_space =
			joined.ends_with(['\u{2014}', '/']) || (is_cjk_on(joined.chars().last()) && is_cjk_on(next.chars().next()));
		if !needs_no_space {
			joined.push(' ');
		}
		joined.push_str(next);
		return;
	};
	let left = before.rsplit(|character: char| !character.is_alphabetic()).next().unwrap_or_default();
	let right = next.split(|character: char| !character.is_alphabetic()).next().unwrap_or_default();
	if !left.is_empty() && !right.is_empty() && words.contains(format!("{left}{right}").as_str()) {
		joined.pop();
	}
	joined.push_str(next);
}

#[cfg(test)]
mod tests {
	use rstest::rstest;

	use super::join;

	const PROSE: &str = "It was late in the evening when the last of the guests went home, and\nthe house was quiet again. Nobody had thought to put out the lamps in\nthe hall, which burned until the morning.\n";

	#[rstest]
	#[case::speech(
		"\u{201c}Who is there?\u{201d}\n\u{201c}Nobody.\u{201d}",
		"\u{201c}Who is there?\u{201d}\n\u{201c}Nobody.\u{201d}"
	)]
	#[case::verse(
		"The cat went here and there\nAnd the moon spun round like a top,\nAnd the nearest kin of the moon,\nThe creeping cat, looked up.",
		"The cat went here and there\nAnd the moon spun round like a top,\nAnd the nearest kin of the moon,\nThe creeping cat, looked up."
	)]
	#[case::a_list(
		"- bread\n- a pound of the best butter, if they have any left at this time of\n  the year\n- milk",
		"- bread\n- a pound of the best butter, if they have any left at this time of the year\n- milk"
	)]
	#[case::indented_paragraphs(
		"  The first paragraph starts with an indent and runs on to fill a line\nand a bit.\n  The second does the same, and there is no blank line between the two\nof them.",
		"  The first paragraph starts with an indent and runs on to fill a line and a bit.\n  The second does the same, and there is no blank line between the two of them."
	)]
	#[case::a_table(
		"Apples        12     red, green, and a few that are neither of those\nPears          7     green",
		"Apples        12     red, green, and a few that are neither of those\nPears          7     green"
	)]
	#[case::hyphens(
		"They had put the lamps out by then, or so they said, and in the morn-\ning nobody asked about the clock, which was a very fine sixteenth-\ncentury one.",
		"They had put the lamps out by then, or so they said, and in the morning nobody asked about the clock, which was a very fine sixteenth-century one."
	)]
	fn only_lines_broken_at_the_margin_are_joined(#[case] text: &str, #[case] expected: &str) {
		let prose = PROSE.trim_end().replace('\n', " ");
		assert_eq!(join(&format!("{PROSE}\n{text}\n\n{PROSE}")), Some(format!("{prose}\n\n{expected}\n\n{prose}\n")));
	}

	#[rstest]
	#[case::a_paragraph_on_each_line(&format!("{0}\n{0}\n{0}", PROSE.replace('\n', " ")))]
	#[case::short_lines("one\ntwo\nthree")]
	#[case::empty("")]
	fn text_that_is_not_wrapped_is_left_alone(#[case] text: &str) {
		assert_eq!(join(text), None);
	}
}
