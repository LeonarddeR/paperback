package dev.paperback.android.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.paperback.android.t
import dev.paperback.android.ui.dialogs.TreeExpandChevron
import dev.paperback.android.ui.dialogs.TreeRowTitle
import dev.paperback.android.ui.dialogs.applyTreeExpandSemantics
import dev.paperback.android.ui.dialogs.flattenVisibleTreeIndices
import dev.paperback.android.ui.dialogs.hasTreeChildren
import dev.paperback.android.ui.state.MainScreenViewModel
import uniffi.paperback.HeadingTreeItemFfi
import uniffi.paperback.LinkListItemFfi

/** Where the lists a book has of its own start, after the headings and the links. */
private const val FIRST_BOOK_LIST_TAB = 2

/** A real destination rather than a dialog, so the lists get the whole window and the system back gesture leaves them. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ElementsScreen(viewModel: MainScreenViewModel = viewModel(), onDismiss: () -> Unit) {
	val headings by viewModel.currentHeadings.collectAsStateWithLifecycle()
	val links by viewModel.currentLinks.collectAsStateWithLifecycle()
	val bookLists by viewModel.currentBookLists.collectAsStateWithLifecycle()
	var selectedTabIndex by remember { mutableIntStateOf(0) }
	var expandedHeadingIndices by remember { mutableStateOf(emptySet<Int>()) }
	// The lists can be large and are only needed while this screen is up.
	DisposableEffect(Unit) {
		onDispose { viewModel.clearElements() }
	}

	// TRANSLATORS: Tab labels in the Elements screen for browsing a document's headings vs. its links
	val tabs = listOf(t("Headings"), t("Links")) + bookLists.map { it.name }

	Surface(
		modifier = Modifier.fillMaxSize().semantics { paneTitle = t("Elements") },
		color = MaterialTheme.colorScheme.background
	) {
		Column(modifier = Modifier.fillMaxSize()) {
			TopAppBar(
				title = {
					// TRANSLATORS: Title of the screen listing the document's headings and links
					Text(t("Elements"))
				},
				navigationIcon = {
					IconButton(onClick = onDismiss) {
						// TRANSLATORS: Accessibility label for the back button that leaves the settings screen
						Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = t("Back"))
					}
				}
			)
			ElementsTabs(tabs, selectedTabIndex) { selectedTabIndex = it }

			if (selectedTabIndex == 0) {
				val items = headings?.items.orEmpty()
				val levels = remember(items) { items.map { calculateDepth(items, it.parentIndex) } }
				val levelAt = remember(levels) { { index: Int -> levels[index] } }
				val visibleHeadingIndices = remember(items, expandedHeadingIndices) {
					flattenVisibleTreeIndices(items.size, levelAt, expandedHeadingIndices)
				}

				// Otherwise the navigation bar half covers the last row; the top bar pads itself.
				LazyColumn(
					modifier = Modifier.fillMaxSize(),
					contentPadding = WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom).asPaddingValues()
				) {
					items(visibleHeadingIndices.size) { i ->
						val originalIndex = visibleHeadingIndices[i]
						val item = items[originalIndex]
						val level = levelAt(originalIndex)
						val hasChildren = hasTreeChildren(items.size, levelAt, originalIndex)
						val isExpanded = expandedHeadingIndices.contains(originalIndex)
						val paddingLeft = (16 + (level * 16)).dp
						// TRANSLATORS: Fallback label for a heading in the Elements screen when the document gave it no text
						val headingLabel = item.text.ifBlank { t("Untitled") }
						val toggleExpanded = {
							expandedHeadingIndices = if (isExpanded) {
								expandedHeadingIndices - originalIndex
							} else {
								expandedHeadingIndices + originalIndex
							}
						}

						Row(
							modifier = Modifier
								.fillMaxWidth()
								// TRANSLATORS: TalkBack action label for a heading in the elements list, read as "double tap to go to heading"
								.clickable(onClickLabel = t("go to heading")) {
									viewModel.navigation.requestJumpToOffset(item.offset)
									onDismiss()
								}.semantics(mergeDescendants = true) {
									// Indentation shows the level on screen, so the number is spoken rather than drawn.
									// TRANSLATORS: TalkBack description of a heading in the elements list: its text, then how deep it sits
									contentDescription = t("{}, Level {}", headingLabel, (level + 1).toString())
									applyTreeExpandSemantics(hasChildren, isExpanded, toggleExpanded)
								}.padding(start = paddingLeft, top = 8.dp, bottom = 8.dp, end = 16.dp),
							verticalAlignment = Alignment.CenterVertically
						) {
							TreeExpandChevron(hasChildren, isExpanded, toggleExpanded)
							TreeRowTitle(
								text = headingLabel,
								modifier = Modifier.weight(1f).padding(start = 8.dp)
							)
						}
					}
				}
			} else {
				val bookList = bookLists.getOrNull(selectedTabIndex - FIRST_BOOK_LIST_TAB)
				ElementsFlatList(
					items = (bookList?.entries ?: links)?.items.orEmpty(),
					onClickLabel = if (bookList == null) {
						// TRANSLATORS: TalkBack action label for a link in the elements list, read as "double tap to go to link"
						t("go to link")
					} else {
						// TRANSLATORS: TalkBack action label for an entry in one of a book's own lists, such as its illustrations, read as "double tap to go to item"
						t("go to item")
					},
					onSelect = { item ->
						viewModel.navigation.requestJumpToOffset(item.offset)
						onDismiss()
					}
				)
			}
		}
	}
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ElementsTabs(tabs: List<String>, selectedIndex: Int, onSelect: (Int) -> Unit) {
	val content = @Composable {
		tabs.forEachIndexed { index, title ->
			Tab(selected = selectedIndex == index, onClick = { onSelect(index) }, text = { Text(title) })
		}
	}
	// A book names its own lists, often at a length that wouldn't fit in an equal share of the width.
	if (tabs.size > FIRST_BOOK_LIST_TAB) {
		PrimaryScrollableTabRow(selectedTabIndex = selectedIndex, tabs = content)
	} else {
		PrimaryTabRow(selectedTabIndex = selectedIndex, tabs = content)
	}
}

@Composable
private fun ElementsFlatList(items: List<LinkListItemFfi>, onClickLabel: String, onSelect: (LinkListItemFfi) -> Unit) {
	// Otherwise the navigation bar half covers the last row; the top bar pads itself.
	LazyColumn(
		modifier = Modifier.fillMaxSize(),
		contentPadding = WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom).asPaddingValues()
	) {
		items(items) { item ->
			Row(
				modifier = Modifier
					.fillMaxWidth()
					.clickable(onClickLabel = onClickLabel) { onSelect(item) }
					.padding(16.dp)
			) {
				// TRANSLATORS: Fallback label for a link in the Elements screen when it has no visible text
				Text(text = item.text.ifBlank { t("Untitled Link") })
			}
		}
	}
}

private fun calculateDepth(items: List<HeadingTreeItemFfi>, parentIndex: Int): Int {
	var depth = 0
	var currentIndex = parentIndex
	while (currentIndex >= 0 && currentIndex < items.size) {
		depth++
		currentIndex = items[currentIndex].parentIndex
	}
	return depth
}
