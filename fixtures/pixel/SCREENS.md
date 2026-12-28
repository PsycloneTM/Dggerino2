# Screens and states to compare

Listed from the C++ sources. A box is ticked only when the scene matches in `tools/ui_tour.py`,
or when a person has compared it and said so. Every button, row and field is checked normal,
under the pointer, pressed, focused and disabled, where it can be.

## Main window (`Window.cpp`, `Notebook.cpp`, `NotebookTab.cpp`)
- [ ] Empty window (scene `empty-window`)
- [ ] Title bar: title, account name, settings, minimise, maximise, close
- [ ] Tabs: one, two, selected, unread, mentioned, live, renaming, dragging, wrapped rows
- [ ] Tabs on each side (top, left, right, bottom) and hidden
- [ ] Add tab button
- [ ] Tab menu: Rename, Close, Duplicate, Mark unread, Show while offline, Close all visible
- [ ] Tab strip menu: Lock layout, Top most, visibility (all, live only, hide all), Sort

## Split (`Split.cpp`, `SplitContainer.cpp`, `SplitOverlay.cpp`, `DraggedSplit.cpp`, `ClosedSplits.cpp`)
- [ ] One split (scene `one-split`), two and four splits, resize handles
- [ ] Empty split, Ctrl+Alt overlay, dragging a split, drop targets

## Split header (`SplitHeader.cpp`, `SplitBanner.cpp`)
- [ ] Title offline, live and focused, and its tooltip
- [ ] Buttons: pin, viewers, menu, add split
- [ ] Header menu and its submenus
- [ ] Banners: pinned (`DggPinnedBanner.cpp`, `PinnedMessageWidget.cpp`), poll
  (`DggPollBanner.cpp`), prediction (`KickPredictionWidget.cpp`)

## Input (`SplitInput.cpp`, `InputHighlighter.cpp`, `InputCompletionPopup.cpp`, `InputCompletionItem.cpp`)
- [ ] Empty, typing, too long, replying, spelling marks
- [ ] `@` and `:` completion lists
- [ ] Emote button, input menu

## Chat (`ChannelView.cpp`, `Scrollbar.cpp`)
- [ ] Each message kind: chat, `/me`, combo, mention, highlight, system, mute and ban, broadcast,
  subscription, gift, donation, whisper, history, deleted
- [ ] Selection, scrollbar and its marks, "More messages below"
- [ ] Tooltips (`TooltipWidget.cpp`, `TooltipEntryWidget.cpp`): emote, badge, link, timestamp
- [ ] Menus on a message, a name, a link, an emote and an image

## Popups
- [ ] `UserInfoPopup.cpp` user card and its menus
- [ ] `EmotePopup.cpp`: each tab, search, favourites
- [ ] `SearchPopup.cpp`
- [ ] `ReplyThreadPopup.cpp`
- [ ] `AccountSwitchPopup.cpp`, `AccountSwitchWidget.cpp`, `DggAccountSwitchWidget.cpp`
- [ ] `LoginDialog.cpp`, `DggLoginPage.cpp`
- [ ] `SelectChannelDialog.cpp`, `SelectChannelFiltersDialog.cpp`
- [ ] `ChannelFilterEditorDialog.cpp`
- [ ] `FollowedChannelsWindow.cpp`, `DggEmbedsWindow.cpp`, `DggViewerListWidget.cpp`,
  `ChatterListWidget.cpp`
- [ ] `OverlayWindow.cpp`, `AttachedWindow.cpp`, `FramelessEmbedWindow.cpp`
- [ ] `BadgePickerDialog.cpp`, `ColorPickerDialog.cpp`, `EditHotkeyDialog.cpp`,
  `EditUserNotesDialog.cpp`
- [ ] `WelcomeDialog.cpp`, `UpdateDialog.cpp`, `LastRunCrashDialog.cpp`,
  `RestoreBackupsDialog.cpp`, `StreamLinkErrorPopup.cpp`, `QualityPopup.cpp`
- [ ] Question boxes: close split, tab or window, clear cache, reset hotkeys, tabs hidden,
  windows out of bounds

## Settings (`SettingsDialog.cpp`, `SettingsDialogTab.cpp`)
- [ ] Sidebar, search, OK and Cancel
- [ ] `GeneralPage.cpp`: Interface, Chat, Messages, Emotes, Streamer Mode, Link Previews, Beta,
  Browser Integration, AppData & Cache, Sound, Advanced
- [ ] `AccountsPage.cpp`
- [ ] `NicknamesPage.cpp`
- [ ] `CommandPage.cpp`
- [ ] `HighlightingPage.cpp`: each tab
- [ ] `IgnoresPage.cpp`: each tab
- [ ] `FiltersPage.cpp`
- [ ] `KeyboardSettingsPage.cpp`
- [ ] `ModerationPage.cpp`: each tab
- [ ] `NotificationPage.cpp`
- [ ] `ExternalToolsPage.cpp`
- [ ] `PluginsPage.cpp` (`PluginRepl.cpp`)
- [ ] `AboutPage.cpp`

## Each of the above again
- [ ] Light, White, Black and a custom theme
- [ ] 125% and 150% display scaling, and Ctrl+plus zoom
