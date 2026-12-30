# C++ UI source coverage checklist

Use with [UI_PARITY_UPDATES.md](UI_PARITY_UPDATES.md). This inventory prevents whole screens or shared widgets from being omitted. It is not a list of bugs or proof of file-by-file parity. Headers are represented by their implementation files; controller-provided UI and message layout require the additional rows below.

Every entry needs same-OS reference evidence on Windows 10/11, macOS, Linux X11/Wayland and FreeBSD. Current rendered evidence is limited to the Linux surfaces explicitly listed in the main report. A screenshot of a page does not cover every state of its source file.

| C++ source under `src/widgets/` | Linux X11 evidence | Windows / macOS / Wayland / FreeBSD |
| --- | --- | --- |
| `AccountSwitchPopup.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `AccountSwitchWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `AttachedWindow.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `BasePopup.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `BaseWidget.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `BaseWindow.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `buttons/Button.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `buttons/DimButton.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `buttons/DrawnButton.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `buttons/InitUpdateButton.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `buttons/LabelButton.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `buttons/PixmapButton.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `buttons/SignalLabel.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `buttons/SvgButton.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `buttons/TitlebarButton.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `buttons/TitlebarButtons.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `ChatterListWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `DggEmbedsWindow.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `DggViewerListWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/BadgePickerDialog.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/ChannelFilterEditorDialog.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/ColorPickerDialog.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/DggLoginPage.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/EditHotkeyDialog.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/EditUserNotesDialog.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/EmotePopup.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/font/FontDialog.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/font/FontFamilyWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/font/FontSettingDialog.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/font/FontSizeWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/font/FontWeightWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/font/IntItem.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/font/PreviewWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/KickLoginPage.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/LastRunCrashDialog.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/LoginDialog.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/QualityPopup.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/ReplyThreadPopup.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/RestoreBackupsDialog.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/SelectChannelDialog.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `dialogs/SelectChannelFiltersDialog.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/SettingsDialog.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `dialogs/StreamLinkErrorPopup.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/switcher/NewPopupItem.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/switcher/NewTabItem.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/switcher/QuickSwitcherModel.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/switcher/QuickSwitcherPopup.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/switcher/SwitchSplitItem.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/UpdateDialog.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/UserInfoPopup.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `dialogs/WelcomeDialog.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `DraggablePopup.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `FollowedChannelsWindow.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `FramelessEmbedWindow.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/ChannelView.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `helper/CmdDeleteKeyFilter.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/color/AlphaSlider.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/color/Checkerboard.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/color/ColorButton.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/color/ColorInput.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/color/ColorItemDelegate.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/color/HueSlider.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/color/SBCanvas.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/ComboBoxItemDelegate.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/DebugPopup.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/DggAccountSwitchWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/EditableModelView.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `helper/FontSettingWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/IconDelegate.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/InvisibleSizeGrip.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/KickAccountSwitchWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/LiveIndicator.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/MessageView.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `helper/MicroNotebook.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/NotebookTab.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/OverlayInteraction.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/RegExpItemDelegate.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/ResizingTextEdit.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/ScalingSpacerItem.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/ScrollbarHighlight.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/SearchPopup.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/SettingsDialogTab.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `helper/SizedNotebook.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/SvgWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `helper/TableStyles.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `helper/TrimRegExpValidator.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `Label.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `layout/FlowLayout.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `listview/GenericItemDelegate.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `listview/GenericListItem.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `listview/GenericListModel.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `listview/GenericListView.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `MarkdownLabel.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `Notebook.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `OverlayWindow.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `PluginRepl.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `Scrollbar.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `settingspages/AboutPage.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/AccountsPage.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/CommandPage.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/ExternalToolsPage.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/FiltersPage.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/GeneralPage.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/GeneralPageView.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/HighlightingPage.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/HighlightingWidget.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/IgnoresPage.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/KeyboardSettingsPage.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/ModerationPage.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/NicknamesPage.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/NotificationPage.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/PluginsPage.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `settingspages/SettingsPage.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `settingspages/SettingWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `splits/ClosedSplits.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `splits/DggPinnedBanner.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `splits/DggPollBanner.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `splits/DraggedSplit.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `splits/InputCompletionItem.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `splits/InputCompletionPopup.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `splits/InputHighlighter.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `splits/KickPredictionWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `splits/PinnedMessageWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `splits/Split.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `splits/SplitBanner.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `splits/SplitContainer.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `splits/SplitHeader.cpp` | Partial: initial visible states only; see report | Pending native comparison |
| `splits/SplitInput.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `splits/SplitOverlay.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `TooltipEntryWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `TooltipWidget.cpp` | Pending rendered comparison in this pass | Pending native comparison |
| `Window.cpp` | Partial: initial visible states only; see report | Pending native comparison |

## Additional UI sources outside widgets

| C++ source | Required comparison |
| --- | --- |
| `RunGui.cpp` | Fusion style, palette, DPI setup and macOS menu configuration |
| `singletons/Settings.hpp`, `Fonts.cpp`, `Theme.cpp` | OS defaults, font styles, scale, colours and themes |
| `controllers/highlights/ConfigureDialog.*` | Highlight editor and every builtin/custom outcome |
| `controllers/commands/`, `controllers/hotkeys/` | Menu actions, labels, enabled states and native shortcut notation |
| `messages/`, `messages/layouts/` | Identical-message layout, images, flags, selection and wrapping |
| `providers/dgg/`, `providers/twitch/`, `providers/kick/` | Service-specific headers, notices, cards, emotes and message states |
| `singletons/Toasts.*`, `util/MacOsHelpers.*`, `util/WindowsHelper.*`, clipboard/platform helpers | Native windows, notifications, clipboard/selection and platform integration visible to users |

For each entry, record OS/build/backend, reference commit, test state, evidence filename, accepted deviation (if any), finding ID and retest status. Do not mark a row complete merely because it builds, has unit tests or its first screen looks similar.
