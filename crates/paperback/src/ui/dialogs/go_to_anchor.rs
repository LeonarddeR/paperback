use live_region::LiveRegion;
use paperback_core::document::DocPos;
use patois::t;
use wxdragon::prelude::*;

use super::go_to::show_text_dialog;

/// `find` gives the place of the anchor with the name typed in.
pub fn show_go_to_anchor_dialog(
	parent: &Frame,
	current: &str,
	live_region: LiveRegion,
	find: impl Fn(&str) -> Option<DocPos> + 'static,
) -> Option<DocPos> {
	// TRANSLATORS: Title of the Go to Anchor dialog
	let title = t("Go to Anchor");
	// TRANSLATORS: Label of the field in the Go to Anchor dialog, for the name of an anchor in an HTML or EPUB document, which is what follows the # in a link
	let label = t("Anchor:");
	show_text_dialog(parent, &title, &label, current, false, live_region, move |text| {
		// TRANSLATORS: Announced when the document has no anchor with the name entered in the Go to Anchor dialog
		find(text).ok_or_else(|| t("No anchor with that name."))
	})
}
