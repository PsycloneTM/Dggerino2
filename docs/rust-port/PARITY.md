# Rust port parity inventory

<!-- Generated from sections 13 and Appendices B–F of docs/RUST_PORT_PLAN.md.
     Regenerate with: python3 tools/gen_parity.py docs/RUST_PORT_PLAN.md <frozen C++ tree> -->

## Appendix B — Settings inventory (249)

Extracted from `src/singletons/Settings.hpp`. **Path** is the on-disk JSON path and must be preserved (ADR-003). **Used by** = work packages owning C++ files that read the setting (computed from the source; WP-303 additionally owns the UI control). `WP-701` = plugin setting. Platform: *non-Win* = only declared when `Q_OS_WIN` is not defined.

<!-- settings:start -->
| # | Name | Path | Type | Default | Used by | Status |
|---|---|---|---|---|---|---|
| 1 | `uiScale` | `/appearance/uiScale2` | `FloatSetting` | `1` | WP-202, WP-303 (+UI: GeneralPage) | TODO |
| 2 | `windowTopMost` | `/appearance/windowAlwaysOnTop` | `BoolSetting` | `false` | WP-202 (+UI: GeneralPage) | TODO |
| 3 | `showTimestamps` | `/appearance/messages/showTimestamps` | `BoolSetting` | `true` | WP-301, WP-307, WP-410 (+UI: GeneralPage) | TODO |
| 4 | `showHeaderTimestamps` | `/appearance/messages/header/showTimestamps` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 5 | `showAnnouncementHeader` | `/appearance/messages/announcements/showHeader` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 6 | `showSubscriptionHeader` | `/appearance/messages/subscriptions/showHeader` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 7 | `showWatchStreakHeader` | `/appearance/messages/watchstreaks/showHeader` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 8 | `animationsWhenFocused` | `/appearance/enableAnimationsWhenFocused` | `BoolSetting` | `false` | WP-105 (+UI: GeneralPage) | TODO |
| 9 | `hideMessageTimestampsWhenLive` | `/appearance/messages/hideMessageTimestampsWhenLive` | `BoolSetting` | `false` | WP-203, WP-301 (+UI: GeneralPage) | TODO |
| 10 | `timestampFormat` | `/appearance/messages/timestampFormat` | `QStringSetting` | `"h:mm"` | WP-103, WP-301, WP-307, WP-410 (+UI: GeneralPage) | TODO |
| 11 | `showLastMessageIndicator` | `/appearance/messages/showLastMessageIndicator` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 12 | `lastMessagePattern` | `/appearance/messages/lastMessagePattern` | `EnumSetting<LastMessageLineStyle>` | `LastMessageLineStyle::Solid` | WP-201 (+UI: GeneralPage) | TODO |
| 13 | `lastMessageColor` | `/appearance/messages/lastMessageColor` | `QStringSetting` | `"#7f2026"` | WP-201, WP-203 (+UI: GeneralPage) | TODO |
| 14 | `showEmptyInput` | `/appearance/showEmptyInputBox` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 15 | `showMessageLength` | `/appearance/messages/showMessageLength` | `BoolSetting` | `false` | WP-302 (+UI: GeneralPage) | TODO |
| 16 | `showSendWaitTimer` | `/appearance/messages/showSendWaitTimer` | `BoolSetting` | `false` | WP-302 (+UI: GeneralPage) | TODO |
| 17 | `messageOverflow` | `/appearance/messages/messageOverflow` | `EnumSetting<MessageOverflow>` | `MessageOverflow::Highlight` | WP-302 (+UI: GeneralPage) | TODO |
| 18 | `wrapAsciiArt` | `/appearance/messages/wrapAsciiArt` | `BoolSetting` | `false` | WP-404 (+UI: GeneralPage) | TODO |
| 19 | `showTwitchGifs` | `/appearance/messages/showTwitchGifs` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 20 | `twitchGifScale` | `/appearance/messages/twitchGifScale` | `FloatSetting` | `1.F` | WP-103, WP-301 (+UI: GeneralPage) | TODO |
| 21 | `separateMessages` | `/appearance/messages/separateMessages` | `BoolSetting` | `false` | WP-201, WP-301 (+UI: GeneralPage) | TODO |
| 22 | `fadeMessageHistory` | `/appearance/messages/fadeMessageHistory` | `BoolSetting` | `true` | WP-201, WP-301 (+UI: GeneralPage) | TODO |
| 23 | `hideModerated` | `/appearance/messages/hideModerated` | `BoolSetting` | `false` | WP-201, WP-401, WP-405, WP-301 (+UI: GeneralPage) | TODO |
| 24 | `hideModerationActions` | `/appearance/messages/hideModerationActions` | `BoolSetting` | `false` | WP-201 (+UI: GeneralPage) | TODO |
| 25 | `hideDeletionActions` | `/appearance/messages/hideDeletionActions` | `BoolSetting` | `false` | WP-501, WP-401, WP-405 (+UI: GeneralPage) | TODO |
| 26 | `colorizeNicknames` | `/appearance/messages/colorizeNicknames` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 27 | `usernameDisplayMode` | `/appearance/messages/usernameDisplayMode` | `EnumSetting<UsernameDisplayMode>` | `UsernameDisplayMode::UsernameAndLoc…` | WP-404, WP-501, WP-405, WP-410 (+UI: GeneralPage) | TODO |
| 28 | `tabDirection` | `/appearance/tabDirection` | `EnumSetting<NotebookTabLocation>` | `NotebookTabLocation::Top` | WP-202, WP-301 (+UI: GeneralPage) | TODO |
| 29 | `tabVisibility` | `/appearance/tabVisibility` | `EnumSetting<NotebookTabVisibility>` | `NotebookTabVisibility::AllTabs` | WP-301 (+UI: GeneralPage) | TODO |
| 30 | `growWrappedNotebookLines` | `/appearance/growWrappedNotebookLines` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 31 | `chatFontFamily` | `/appearance/currentFontFamily` | `QStringSetting` | `DEFAULT_FONT_FAMILY` | WP-202 (+UI: GeneralPage) | TODO |
| 32 | `chatFontSize` | `/appearance/currentFontSize` | `IntSetting` | `DEFAULT_FONT_SIZE` | WP-202 (+UI: GeneralPage) | TODO |
| 33 | `chatFontWeight` | `/appearance/currentFontWeight` | `IntSetting` | `QFont::Normal` | WP-202 (+UI: GeneralPage) | TODO |
| 34 | `hideReplyContext` | `/appearance/hideReplyContext` | `BoolSetting` | `false` | WP-401, WP-306, WP-203 (+UI: GeneralPage) | TODO |
| 35 | `showReplyButton` | `/appearance/showReplyButton` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 36 | `stripReplyMention` | `/appearance/stripReplyMention` | `BoolSetting` | `true` | WP-401, WP-306 (+UI: GeneralPage) | TODO |
| 37 | `collpseMessagesMinLines` | `/appearance/messages/collapseMessagesMinLines` | `IntSetting` | `0` | WP-201, WP-301 (+UI: GeneralPage) | TODO |
| 38 | `alternateMessages` | `/appearance/messages/alternateMessageBackground` | `BoolSetting` | `false` | WP-201, WP-301 (+UI: GeneralPage) | TODO |
| 39 | `boldScale` | `/appearance/boldScale` | `FloatSetting` | `63` | WP-202 (+UI: GeneralPage) | TODO |
| 40 | `showTabCloseButton` | `/appearance/showTabCloseButton` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 41 | `showTabLive` | `/appearance/showTabLiveButton` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 42 | `tabStyle` | `/appearance/tabStyle` | `EnumStringSetting<TabStyle>` | `TabStyle::Normal` | WP-301 (+UI: GeneralPage) | TODO |
| 43 | `hidePreferencesButton` | `/appearance/hidePreferencesButton` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 44 | `hideUserButton` | `/appearance/hideUserButton` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 45 | `enableSmoothScrolling` | `/appearance/smoothScrolling` | `BoolSetting` | `true` | WP-203 (+UI: GeneralPage) | TODO |
| 46 | `enableSmoothScrollingNewMessages` | `/appearance/smoothScrollingNewMessages` | `BoolSetting` | `false` | WP-203, WP-301 (+UI: GeneralPage) | TODO |
| 47 | `displaySevenTVPaints` | `/misc/displaySevenTVPaints` | `BoolSetting` | `true` | WP-201 (+UI: GeneralPage) | TODO |
| 48 | `displaySevenTVPaintShadows` | `/misc/displaySevenTVPaintShadows` | `BoolSetting` | `true` | WP-407 (+UI: GeneralPage) | TODO |
| 49 | `largeSevenTVPaintShadows` | `/misc/largeSevenTVPaintShadows` | `BoolSetting` | `true` | WP-407 (+UI: GeneralPage) | TODO |
| 50 | `boldUsernames` | `/appearance/messages/boldUsernames` | `BoolSetting` | `true` | WP-103, WP-301 (+UI: GeneralPage) | TODO |
| 51 | `colorUsernames` | `/appearance/messages/colorUsernames` | `BoolSetting` | `true` | WP-103, WP-301 (+UI: GeneralPage) | TODO |
| 52 | `findAllUsernames` | `/appearance/messages/findAllUsernames` | `BoolSetting` | `false` | WP-404 (+UI: GeneralPage) | TODO |
| 53 | `headerViewerCount` | `/appearance/splitheader/showViewerCount` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 54 | `headerStreamTitle` | `/appearance/splitheader/showTitle` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 55 | `headerGame` | `/appearance/splitheader/showGame` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 56 | `headerUptime` | `/appearance/splitheader/showUptime` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 57 | `customThemeMultiplier` | `/appearance/customThemeMultiplier` | `FloatSetting` | `-0.5f` | WP-108 (no direct reader found; verify when porting) | TODO |
| 58 | `overlayScaleFactor` | `/appearance/overlay/scaleFactor` | `FloatSetting` | `1` | WP-503 (+UI: GeneralPage) | Implemented |
| 59 | `overlayBackgroundOpacity` | `/appearance/overlay/backgroundOpacity` | `IntSetting` | `50` | WP-503, WP-203 (+UI: GeneralPage) | Implemented |
| 60 | `enableOverlayShadow` | `/appearance/overlay/shadow` | `BoolSetting` | `true` | WP-503 (+UI: GeneralPage) | Implemented |
| 61 | `overlayShadowOpacity` | `/appearance/overlay/shadowOpacity` | `IntSetting` | `255` | WP-503 (+UI: GeneralPage) | Implemented |
| 62 | `overlayShadowColor` | `/appearance/overlay/shadowColor` | `QStringSetting` | `"#000"` | WP-503 (+UI: GeneralPage) | Implemented |
| 63 | `overlayShadowOffsetX` | `/appearance/overlay/shadowOffsetX` | `IntSetting` | `2` | WP-503 (+UI: GeneralPage) | Implemented |
| 64 | `overlayShadowOffsetY` | `/appearance/overlay/shadowOffsetY` | `IntSetting` | `2` | WP-503 (+UI: GeneralPage) | Implemented |
| 65 | `overlayShadowRadius` | `/appearance/overlay/shadowRadius` | `IntSetting` | `8` | WP-503 (+UI: GeneralPage) | TODO |
| 66 | `showBadgesGlobalAuthority` | `/appearance/badges/GlobalAuthority` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 67 | `showBadgesPredictions` | `/appearance/badges/predictions` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 68 | `showBadgesChannelAuthority` | `/appearance/badges/ChannelAuthority` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 69 | `showBadgesSubscription` | `/appearance/badges/subscription` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 70 | `showBadgesVanity` | `/appearance/badges/vanity` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 71 | `showBadgesChatterino` | `/appearance/badges/chatterino` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 72 | `showBadgesFfz` | `/appearance/badges/ffz` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 73 | `useCustomFfzModeratorBadges` | `/appearance/badges/useCustomFfzModeratorBadges` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 74 | `useCustomFfzVipBadges` | `/appearance/badges/useCustomFfzVipBadges` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 75 | `showBadgesBttv` | `/appearance/badges/bttv` | `BoolSetting` | `true` | WP-108, WP-301 (+UI: GeneralPage) | TODO |
| 76 | `showBadgesSevenTV` | `/appearance/badges/seventv` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 77 | `animateSevenTVBadges` | `/appearance/badges/animateSeventv` | `BoolSetting` | `true` | WP-407 (+UI: GeneralPage) | TODO |
| 78 | `lastPopupSize` | `/appearance/lastPopup/size` | `QSizeSetting` | `{300, 500}` | WP-202 | TODO |
| 79 | `hideScrollbarThumb` | `/appearance/scrollbar/hideThumb` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 80 | `hideScrollbarHighlights` | `/appearance/scrollbar/hideHighlights` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 81 | `pulseTextInputOnSelfMessage` | `/appearance/pulseTextInputOnSelfMessage` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 82 | `alwaysShowPinnedMessage` | `/behaviour/alwaysShowPinnedMessage` | `BoolSetting` | `false` | WP-410 (+UI: GeneralPage) | TODO |
| 83 | `allowDuplicateMessages` | `/behaviour/allowDuplicateMessages` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 84 | `mentionUsersWithAt` | `/behaviour/mentionUsersWithAt` | `BoolSetting` | `false` | WP-108 (no direct reader found; verify when porting) | TODO |
| 85 | `showJoins` | `/behaviour/showJoins` | `BoolSetting` | `false` | WP-401 (+UI: GeneralPage) | TODO |
| 86 | `showParts` | `/behaviour/showParts` | `BoolSetting` | `false` | WP-401 (+UI: GeneralPage) | TODO |
| 87 | `mouseScrollMultiplier` | `/behaviour/mouseScrollMultiplier` | `FloatSetting` | `1.0` | WP-203 (+UI: GeneralPage) | TODO |
| 88 | `autoCloseUserPopup` | `/behaviour/autoCloseUserPopup` | `BoolSetting` | `true` | WP-305, WP-203 (+UI: GeneralPage) | TODO |
| 89 | `autoCloseThreadPopup` | `/behaviour/autoCloseThreadPopup` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 90 | `searchEnabled` | `/behaviour/search/enabled` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 91 | `searchEngineUrl` | `/behaviour/search/engineUrl` | `QStringSetting` | `""` | WP-203 (+UI: GeneralPage) | TODO |
| 92 | `searchEngineName` | `/behaviour/search/engineName` | `QStringSetting` | `""` | WP-203 (+UI: GeneralPage) | TODO |
| 93 | `searchIncognito` | `/behaviour/search/incognito` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 94 | `usernameRightClickBehavior` | `/behaviour/usernameRightClickBehavior` | `EnumSetting<UsernameRightClickBehavior>` | `UsernameRightClickBehavior::Mention` | WP-203 (+UI: GeneralPage) | TODO |
| 95 | `usernameRightClickModifierBehavior` | `/behaviour/usernameRightClickBehaviorWithModifier` | `EnumSetting<UsernameRightClickBehavior>` | `UsernameRightClickBehavior::Reply` | WP-203 (+UI: GeneralPage) | TODO |
| 96 | `usernameRightClickModifier` | `/behaviour/usernameRightClickModifier` | `EnumSetting<Qt::KeyboardModifier>` | `Qt::KeyboardModifier::ShiftModifier` | WP-203 (+UI: GeneralPage) | TODO |
| 97 | `autoSubToParticipatedThreads` | `/behaviour/autoSubToParticipatedThreads` | `BoolSetting` | `true` | WP-501, WP-401 (+UI: GeneralPage) | TODO |
| 98 | `deletedMessageLengthLimit` | `/behaviour/deletedMessageLengthLimit` | `IntSetting` | `50` | WP-404, WP-501, WP-405 (+UI: GeneralPage) | TODO |
| 99 | `onlyFetchChattersForSmallerStreamers` | `/behaviour/autocompletion/onlyFetchChattersForSmallerStreamers` | `BoolSetting` | `true` | WP-404 | TODO |
| 100 | `smallStreamerLimit` | `/behaviour/autocompletion/smallStreamerLimit` | `IntSetting` | `1000` | WP-404 | TODO |
| 101 | `prefixOnlyEmoteCompletion` | `/behaviour/autocompletion/prefixOnlyCompletion` | `BoolSetting` | `true` | WP-305, WP-302 (+UI: GeneralPage) | TODO |
| 102 | `userCompletionOnlyWithAt` | `/behaviour/autocompletion/userCompletionOnlyWithAt` | `BoolSetting` | `false` | WP-305 (+UI: GeneralPage) | TODO |
| 103 | `emoteCompletionWithColon` | `/behaviour/autocompletion/emoteCompletionWithColon` | `BoolSetting` | `true` | WP-302 (+UI: GeneralPage) | TODO |
| 104 | `showUsernameCompletionMenu` | `/behaviour/autocompletion/showUsernameCompletionMenu` | `BoolSetting` | `true` | WP-302 (+UI: GeneralPage) | TODO |
| 105 | `alwaysIncludeBroadcasterInUserCompletions` | `/behaviour/autocompletion/alwaysIncludeBroadcasterInUserCompletions` | `BoolSetting` | `true` | WP-305, WP-302 (+UI: GeneralPage) | TODO |
| 106 | `useSmartEmoteCompletion` | `/experiments/useSmartEmoteCompletion` | `BoolSetting` | `false` | WP-305, WP-302 (+UI: GeneralPage) | TODO |
| 107 | `enableSpellChecking` | `/behaviour/spellChecking/enabled` | `BoolSetting` | `false` | WP-302 (+UI: ExternalToolsPage) | DONE |
| 108 | `spellCheckingDefaultDictionary` | `/behaviour/spellChecking/defaultDictionary` | `QStringSetting` | `""` | WP-502 (+UI: ExternalToolsPage) | DONE |
| 109 | `nSpellCheckingSuggestions` | `/behaviour/spellChecking/suggestions/count` | `IntSetting` | `-1` | WP-302 (+UI: ExternalToolsPage) | DONE |
| 110 | `pauseOnHoverDuration` | `/behaviour/pauseOnHoverDuration` | `FloatSetting` | `0` | WP-203 (+UI: GeneralPage) | TODO |
| 111 | `pauseChatModifier` | `/behaviour/pauseChatModifier` | `EnumSetting<Qt::KeyboardModifier>` | `Qt::KeyboardModifier::NoModifier` | WP-301 (+UI: GeneralPage) | TODO |
| 112 | `autorun` | `/behaviour/autorun` | `BoolSetting` | `false` | WP-108 (no direct reader found; verify when porting) (+UI: GeneralPage) | TODO |
| 113 | `mentionUsersWithComma` | `/behaviour/mentionUsersWithComma` | `BoolSetting` | `true` | WP-302, WP-305, WP-101, WP-203 (+UI: GeneralPage) | TODO |
| 114 | `disableTabRenamingOnClick` | `/behaviour/disableTabRenamingOnClick` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 115 | `sharedChatSessionRefreshInterval` | `/behaviour/sharedChatSessionRefreshInterval` | `IntSetting` | `60` | WP-404 (+UI: GeneralPage) | TODO |
| 116 | `sharedChatAlwaysShowBadge` | `/behaviour/sharedChatAlwaysShowBadge` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 117 | `scaleEmotesByLineHeight` | `/emotes/scaleEmotesByLineHeight` | `BoolSetting` | `false` | WP-108 (no direct reader found; verify when porting) | TODO |
| 118 | `enableEmoteImages` | `/emotes/enableEmoteImages` | `BoolSetting` | `true` | WP-301 (+UI: GeneralPage) | TODO |
| 119 | `animateEmotes` | `/emotes/enableGifAnimations` | `BoolSetting` | `true` | WP-301, WP-105 (+UI: GeneralPage) | TODO |
| 120 | `enableZeroWidthEmotes` | `/emotes/enableZeroWidthEmotes` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 121 | `emoteScale` | `/emotes/scale` | `FloatSetting` | `1.f` | WP-105, WP-103, WP-301 (+UI: GeneralPage) | TODO |
| 122 | `gigantifiedEmoteScale` | `/emotes/gigantifiedScale` | `FloatSetting` | `4.F` | WP-103, WP-301 (+UI: GeneralPage) | TODO |
| 123 | `emoteTooltipScale` | `/emotes/tooltipScale` | `EnumStringSetting<EmoteTooltipScale>` | `EmoteTooltipScale::Medium` | WP-203 (+UI: GeneralPage) | TODO |
| 124 | `showUnlistedSevenTVEmotes` | `/emotes/showUnlistedSevenTVEmotes` | `BoolSetting` | `false` | WP-407 (+UI: GeneralPage) | TODO |
| 125 | `showUnlistedEmotesDontUse` | `/emotes/showUnlistedEmotes` | `BoolSetting` | `false` | WP-108 (no direct reader found; verify when porting) | TODO |
| 126 | `emojiSet` | `/emotes/emojiSet` | `EnumStringSetting<EmojiStyle>` | `EmojiStyle::Twitter` | WP-105 (+UI: GeneralPage) | TODO |
| 127 | `stackBits` | `/emotes/stackBits` | `BoolSetting` | `false` | WP-404 (+UI: GeneralPage) | TODO |
| 128 | `removeSpacesBetweenEmotes` | `/emotes/removeSpacesBetweenEmotes` | `BoolSetting` | `false` | WP-201, WP-301 (+UI: GeneralPage) | TODO |
| 129 | `enableBTTVGlobalEmotes` | `/emotes/bttv/global` | `BoolSetting` | `true` | WP-407, WP-410 (+UI: GeneralPage) | TODO |
| 130 | `enableBTTVChannelEmotes` | `/emotes/bttv/channel` | `BoolSetting` | `true` | WP-108, WP-404, WP-401, WP-410 (+UI: GeneralPage) | TODO |
| 131 | `enableBTTVLiveUpdates` | `/emotes/bttv/liveupdates` | `BoolSetting` | `true` | WP-108 (+UI: GeneralPage) | TODO |
| 132 | `sendBTTVActivity` | `/emotes/bttv/sendActivity` | `BoolSetting` | `true` | WP-108 (no direct reader found; verify when porting) (+UI: GeneralPage) | TODO |
| 133 | `enableFFZGlobalEmotes` | `/emotes/ffz/global` | `BoolSetting` | `true` | WP-407, WP-410 (+UI: GeneralPage) | TODO |
| 134 | `enableFFZChannelEmotes` | `/emotes/ffz/channel` | `BoolSetting` | `true` | WP-404, WP-401, WP-410 (+UI: GeneralPage) | TODO |
| 135 | `enableSevenTVGlobalEmotes` | `/emotes/seventv/global` | `BoolSetting` | `true` | WP-407, WP-410 (+UI: GeneralPage) | TODO |
| 136 | `enableSevenTVChannelEmotes` | `/emotes/seventv/channel` | `BoolSetting` | `true` | WP-404, WP-401, WP-410 (+UI: GeneralPage) | TODO |
| 137 | `enableSevenTVPersonalEmotes` | `/emotes/seventv/personal` | `BoolSetting` | `true` | WP-407 (+UI: GeneralPage) | TODO |
| 138 | `enableSevenTVEventAPI` | `/emotes/seventv/eventapi` | `BoolSetting` | `true` | WP-108, WP-501, WP-404 (+UI: GeneralPage) | TODO |
| 139 | `sendSevenTVActivity` | `/emotes/seventv/sendActivity` | `BoolSetting` | `true` | WP-501, WP-404 (+UI: GeneralPage) | TODO |
| 140 | `allowAvifImages` | `/emotes/allowAvif` | `BoolSetting` | `true` | WP-407 (+UI: GeneralPage) | TODO |
| 141 | `favouriteEmotes` | `/emotes/favouriteEmotes` | `ChatterinoSetting<QStringList>` | `{}` | WP-410 | TODO |
| 142 | `favouriteEmojis` | `/emotes/favouriteEmojis` | `ChatterinoSetting<QStringList>` | `{}` | WP-410 | TODO |
| 143 | `linksDoubleClickOnly` | `/links/doubleClickToOpen` | `BoolSetting` | `false` | WP-203 (+UI: GeneralPage) | TODO |
| 144 | `linkInfoTooltip` | `/links/linkInfoTooltip` | `BoolSetting` | `false` | WP-408, WP-203 (+UI: GeneralPage) | TODO |
| 145 | `thumbnailSize` | `/appearance/thumbnailSize` | `IntSetting` | `0` | WP-203 (+UI: GeneralPage) | TODO |
| 146 | `thumbnailSizeStream` | `/appearance/thumbnailSizeStream` | `IntSetting` | `2` | WP-301 (+UI: GeneralPage) | TODO |
| 147 | `unshortLinks` | `/links/unshortLinks` | `BoolSetting` | `false` | WP-408 (+UI: GeneralPage) | TODO |
| 148 | `lowercaseDomains` | `/links/linkLowercase` | `BoolSetting` | `true` | WP-404, WP-103, WP-301 (+UI: GeneralPage) | TODO |
| 149 | `enableStreamerMode` | `/streamerMode/enabled` | `EnumSetting<StreamerModeSetting>` | `StreamerModeSetting::DetectStreamin…` | WP-108, WP-202 (+UI: GeneralPage) | TODO |
| 150 | `streamerModeHideUsercardAvatars` | `/streamerMode/hideUsercardAvatars` | `BoolSetting` | `true` | WP-410 (+UI: GeneralPage) | TODO |
| 151 | `streamerModeHideLinkThumbnails` | `/streamerMode/hideLinkThumbnails` | `BoolSetting` | `true` | WP-203 (+UI: GeneralPage) | TODO |
| 152 | `streamerModeHideViewerCountAndDuration` | `/streamerMode/hideViewerCountAndDuration` | `BoolSetting` | `false` | WP-301 (+UI: GeneralPage) | TODO |
| 153 | `streamerModeHideModActions` | `/streamerMode/hideModActions` | `BoolSetting` | `true` | WP-108, WP-301 (+UI: GeneralPage) | TODO |
| 154 | `streamerModeHideRestrictedUsers` | `/streamerMode/hideRestrictedUsers` | `BoolSetting` | `true` | WP-108, WP-301 (+UI: GeneralPage) | TODO |
| 155 | `streamerModeMuteMentions` | `/streamerMode/muteMentions` | `BoolSetting` | `true` | WP-404 (+UI: GeneralPage) | TODO |
| 156 | `streamerModeSuppressLiveNotifications` | `/streamerMode/supressLiveNotifications` | `BoolSetting` | `false` | WP-306 (+UI: GeneralPage) | TODO |
| 157 | `streamerModeSuppressInlineWhispers` | `/streamerMode/suppressInlineWhispers` | `BoolSetting` | `true` | WP-409, WP-401 (+UI: GeneralPage) | TODO |
| 158 | `streamerModeHideBlockedTermText` | `/streamerMode/hideBlockedTermText` | `BoolSetting` | `true` | WP-405 (+UI: GeneralPage) | TODO |
| 159 | `streamerModeHideUserNotes` | `/streamerMode/hideUserNotes` | `BoolSetting` | `true` | WP-410 (+UI: GeneralPage) | TODO |
| 160 | `enableTwitchBlockedUsers` | `/ignore/enableTwitchBlockedUsers` | `BoolSetting` | `true` | WP-304 (+UI: IgnoresPage) | TODO |
| 161 | `showBlockedUsersMessages` | `/ignore/showBlockedUsers` | `IntSetting` | `0` | WP-304 (+UI: IgnoresPage) | TODO |
| 162 | `timeoutAction` | `/moderation/timeoutAction` | `QStringSetting` | `"Disable"` | WP-305 (via controller model) (+UI: ModerationPage) | TODO |
| 163 | `timeoutStackStyle` | `/moderation/timeoutStackStyle` | `IntSetting` | `static_cast<int>(TimeoutStackStyle:…` | WP-103 (+UI: GeneralPage) | TODO |
| 164 | `showBlockedTermAutomodMessages` | `/moderation/showBlockedTermAutomodMessages` | `EnumStringSetting<ShowModerationState>` | `ShowModerationState::Always` | WP-201, WP-301 (+UI: GeneralPage) | TODO |
| 165 | `longAlerts` | `/highlighting/alerts` | `BoolSetting` | `false` | WP-301 (+UI: HighlightingPage) | TODO |
| 166 | `highlightMentions` | `/highlighting/mentions` | `BoolSetting` | `true` | WP-203, WP-301 (+UI: GeneralPage) | TODO |
| 167 | `excludeUserMessagesFromFilter` | `/filtering/excludeUserMessages` | `BoolSetting` | `false` | WP-203 (+UI: FiltersPage) | TODO |
| 168 | `enableLogging` | `/logging/enabled` | `BoolSetting` | `false` | WP-306 (+UI: ModerationPage) | TODO |
| 169 | `onlyLogListedChannels` | `/logging/onlyLogListedChannels` | `BoolSetting` | `false` | WP-306 (+UI: ModerationPage) | TODO |
| 170 | `separatelyStoreStreamLogs` | `/logging/separatelyStoreStreamLogs` | `BoolSetting` | `false` | WP-306 (+UI: ModerationPage) | TODO |
| 171 | `logTimestampFormat` | `/logging/logTimestampFormat` | `QStringSetting` | `"hh:mm:ss"` | WP-306 (+UI: ModerationPage) | TODO |
| 172 | `tryUseTwitchTimestamps` | `/logging/tryUseTwitchTimestamps` | `BoolSetting` | `false` | WP-306 (+UI: ModerationPage) | TODO |
| 173 | `logPath` | `/logging/path` | `QStringSetting` | `""` | WP-504, WP-306 (+UI: ModerationPage) | Implemented, CI pending |
| 174 | `highlightAlwaysPlaySound` | `/highlighting/alwaysPlaySound` | `BoolSetting` | `false` | WP-404 (+UI: HighlightingPage) | TODO |
| 175 | `inlineWhispers` | `/whispers/enableInlineWhispers` | `BoolSetting` | `true` | WP-409, WP-401 (+UI: GeneralPage) | TODO |
| 176 | `notificationFlashTaskbar` | `/notifications/enableFlashTaskbar` | `BoolSetting` | `false` | WP-306 (+UI: NotificationPage) | TODO |
| 177 | `notificationPlaySound` | `/notifications/enablePlaySound` | `BoolSetting` | `false` | WP-306 (+UI: NotificationPage) | TODO |
| 178 | `notificationCustomSound` | `/notifications/customPlaySound` | `BoolSetting` | `false` | WP-306 (+UI: NotificationPage) | TODO |
| 179 | `notificationPathSound` | `/notifications/highlightSoundPath` | `QStringSetting` | `"qrc:/sounds/ping3.wav"` | WP-306 (+UI: NotificationPage) | TODO |
| 180 | `notificationOnAnyChannel` | `/notifications/onAnyChannel` | `BoolSetting` | `false` | WP-306 (+UI: NotificationPage) | TODO |
| 181 | `suppressInitialLiveNotification` | `/notifications/suppressInitialLive` | `BoolSetting` | `false` | WP-306 (+UI: NotificationPage) | TODO |
| 182 | `notificationToast` | `/notifications/enableToast` | `BoolSetting` | `false` | WP-306 (+UI: NotificationPage) | TODO |
| 183 | `openFromToast` | `/notifications/openFromToast` | `IntSetting` | `static_cast<int>(ToastReaction::Ope…` | WP-306 (+UI: NotificationPage) | TODO |
| 184 | `streamlinkUseCustomPath` | `/external/streamlink/useCustomPath` | `BoolSetting` | `false` | WP-506 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 185 | `streamlinkPath` | `/external/streamlink/customPath` | `QStringSetting` | `""` | WP-506 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 186 | `preferredQuality` | `/external/streamlink/quality` | `EnumStringSetting<StreamLinkPreferredQuality>` | `StreamLinkPreferredQuality::Choose` | WP-506 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 187 | `streamlinkOpts` | `/external/streamlink/options` | `QStringSetting` | `""` | WP-506 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 188 | `customURIScheme` | `/external/urischeme` | `QStringSetting` | `` | WP-306, WP-506, WP-410, WP-203 (+UI: ExternalToolsPage) | TODO |
| 189 | `imageUploaderEnabled` | `/external/imageUploader/enabled` | `BoolSetting` | `false` | WP-302, WP-504, WP-301 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 190 | `imageUploaderUrl` | `/external/imageUploader/url` | `QStringSetting` | `""` | WP-504 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 191 | `imageUploaderFormField` | `/external/imageUploader/formField` | `QStringSetting` | `""` | WP-504 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 192 | `imageUploaderHeaders` | `/external/imageUploader/headers` | `QStringSetting` | `""` | WP-504 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 193 | `imageUploaderLink` | `/external/imageUploader/link` | `QStringSetting` | `""` | WP-504 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 194 | `imageUploaderDeletionLink` | `/external/imageUploader/deletionLink` | `QStringSetting` | `""` | WP-504 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 195 | `betaUpdates` | `/misc/beta` | `BoolSetting` | `false` | WP-505 (+UI: GeneralPage) | DONE |
| 196 | `startUpNotification` | `/misc/startUpNotification` | `IntSetting` | `0` | WP-108 (no direct reader found; verify when porting) | TODO |
| 197 | `currentVersion` | `/misc/currentVersion` | `QStringSetting` | `""` | WP-108 | TODO |
| 198 | `overlayKnowledgeLevel` | `/misc/overlayKnowledgeLevel` | `IntSetting` | `0` | WP-503 | Implemented |
| 199 | `loadTwitchMessageHistoryOnConnect` | `/misc/twitch/loadMessageHistoryOnConnect` | `BoolSetting` | `true` | WP-501, WP-404 (+UI: GeneralPage) | TODO |
| 200 | `messageHistoryUrl` | `/misc/twitch/messageHistoryUrl` | `QStringSetting` | `""` | WP-408 (+UI: GeneralPage) | TODO |
| 201 | `twitchMessageHistoryLimit` | `/misc/twitch/messageHistoryLimit` | `IntSetting` | `800` | WP-404 (+UI: GeneralPage) | TODO |
| 202 | `scrollbackSplitLimit` | `/misc/scrollback/splitLimit` | `IntSetting` | `1000` | WP-103, WP-203, WP-301 (+UI: GeneralPage) | TODO |
| 203 | `scrollbackUsercardLimit` | `/misc/scrollback/usercardLimit` | `IntSetting` | `1000` | WP-410 (+UI: GeneralPage) | TODO |
| 204 | `displaySevenTVAnimatedProfile` | `/misc/displaySevenTVAnimatedProfile` | `BoolSetting` | `true` | WP-410 (+UI: GeneralPage) | TODO |
| 205 | `twitchReadConnectionMode` | `/misc/x-7tv/twitchReadConnectionMode` | `EnumStringSetting<TwitchReadConnectionMode>` | `TwitchReadConnectionMode::Authentic…` | WP-401 (+UI: GeneralPage) | TODO |
| 206 | `kickConnectionPreference` | `/misc/x-7tv/kick/connectionPreference` | `EnumStringSetting<KickConnectionPreference>` | `KickConnectionPreference::Default` | WP-501 (+UI: GeneralPage) | TODO |
| 207 | `chatSendProtocol` | `/misc/chatSendProtocol` | `EnumStringSetting<ChatSendProtocol>` | `ChatSendProtocol::Default` | WP-108 (no direct reader found; verify when porting) (+UI: GeneralPage) | TODO |
| 208 | `openLinksIncognito` | `/misc/openLinksIncognito` | `BoolSetting` | `0` | WP-307, WP-301, WP-305, WP-107 (+UI: GeneralPage) | TODO |
| 209 | `openStreamsIncognito` | `/misc/openStreamsIncognito` | `BoolSetting` | `true` | WP-410, WP-301 (+UI: GeneralPage) | TODO |
| 210 | `emotesTooltipPreview` | `/misc/emotesTooltipPreview` | `EnumSetting<ThumbnailPreviewMode>` | `ThumbnailPreviewMode::AlwaysShow` | WP-203 (+UI: GeneralPage) | TODO |
| 211 | `cachePath` | `/cache/path` | `QStringSetting` | `""` | WP-108 (no direct reader found; verify when porting) (+UI: GeneralPage) | TODO |
| 212 | `attachExtensionToAnyProcess` | `/misc/attachExtensionToAnyProcess` | `BoolSetting` | `false` | WP-503 (+UI: GeneralPage) | TODO |
| 213 | `askOnImageUpload` | `/misc/askOnImageUpload` | `BoolSetting` | `true` | WP-302 (+UI: ExternalToolsPage) | Implemented, CI pending |
| 214 | `informOnTabVisibilityToggle` | `/misc/askOnTabVisibilityToggle` | `BoolSetting` | `true` | WP-301 | TODO |
| 215 | `lockNotebookLayout` | `/misc/lockNotebookLayout` | `BoolSetting` | `false` | WP-301 | TODO |
| 216 | `showPronouns` | `/misc/showPronouns` | `BoolSetting` | `false` | WP-410 (+UI: GeneralPage) | TODO |
| 217 | `showTitleInLiveMessage` | `/extraChannels/live/showTitle` | `BoolSetting` | `false` | WP-404 (+UI: GeneralPage) | TODO |
| 218 | `showSendButton` | `/ui/showSendButton` | `BoolSetting` | `false` | WP-302 (+UI: GeneralPage) | TODO |
| 219 | `enabled` | `/plugins/repl/enabled` | `BoolSetting` | `false` | WP-701 | TODO |
| 220 | `fontFamily` | `/plugins/repl/fontFamily` | `QStringSetting` | `{}` | WP-701 | TODO |
| 221 | `fontStyle` | `/plugins/repl/fontStyle` | `QStringSetting` | `"Regular"` | WP-701 | TODO |
| 222 | `fontSize` | `/plugins/repl/fontSize` | `IntSetting` | `10` | WP-701 | TODO |
| 223 | `similarityEnabled` | `/similarity/similarityEnabled` | `BoolSetting` | `false` | WP-103 (+UI: GeneralPage) | TODO |
| 224 | `colorSimilarDisabled` | `/similarity/colorSimilarDisabled` | `BoolSetting` | `true` | WP-103 (+UI: GeneralPage) | TODO |
| 225 | `hideSimilar` | `/similarity/hideSimilar` | `BoolSetting` | `false` | WP-201, WP-501, WP-401, WP-202 (+UI: GeneralPage) | TODO |
| 226 | `hideSimilarBySameUser` | `/similarity/hideSimilarBySameUser` | `BoolSetting` | `true` | WP-103 (+UI: GeneralPage) | TODO |
| 227 | `hideSimilarMyself` | `/similarity/hideSimilarMyself` | `BoolSetting` | `false` | WP-103 (+UI: GeneralPage) | TODO |
| 228 | `shownSimilarTriggerHighlights` | `/similarity/shownSimilarTriggerHighlights` | `BoolSetting` | `false` | WP-501, WP-401 (+UI: GeneralPage) | TODO |
| 229 | `similarityPercentage` | `/similarity/similarityPercentage` | `FloatSetting` | `0.9f` | WP-103 (+UI: GeneralPage) | TODO |
| 230 | `hideSimilarMaxDelay` | `/similarity/hideSimilarMaxDelay` | `IntSetting` | `5` | WP-103 (+UI: GeneralPage) | TODO |
| 231 | `hideSimilarMaxMessagesToCheck` | `/similarity/hideSimilarMaxMessagesToCheck` | `IntSetting` | `3` | WP-103 (+UI: GeneralPage) | TODO |
| 232 | `timeoutButtons` | `/timeouts/timeoutButtons` | `ChatterinoSetting<std::vector<TimeoutButton>>` | `{{"s", 1}, {"s", 30}, {"m", 1}, {"m…` | WP-410 (+UI: ModerationPage) | TODO |
| 233 | `pluginsEnabled` | `/plugins/supportEnabled` | `BoolSetting` | `false` | WP-701 | TODO |
| 234 | `enabledPlugins` | `/plugins/enabledPlugins` | `ChatterinoSetting<QStringList>` | `{}` | WP-701 | TODO |
| 235 | `soundBackend` | `/sound/backend` | `EnumStringSetting<SoundBackend>` | `SoundBackend::Miniaudio` | WP-108 (+UI: GeneralPage) | TODO |
| 236 | `soundMiniaudioKeepEngineAlive` | `/sound/miniaudio/keepEngineAlive` | `BoolSetting` | `false` | WP-108 (+UI: GeneralPage) | TODO |
| 237 | `additionalExtensionIDs` | `/misc/additionalExtensionIDs` | `QStringSetting` | `""` | WP-503 (+UI: GeneralPage) | TODO |
| 238 | `customNativeMessagingManifestPath` | `/misc/extension/customManifestPath` | `QStringSetting` | `""` | WP-503 (+UI: GeneralPage) *non-Win* | TODO |
| 239 | `customNativeMessagingManifestFormat` | `/misc/extension/customManifestFormat` | `EnumStringSetting<BrowserManifestFormat>` | `BrowserManifestFormat::Chrome` | WP-503 (+UI: GeneralPage) *non-Win* | TODO |
| 240 | `xDggerinoNoHttp2` | `/x-dggerino/no-http2` | `BoolSetting` | `false` | WP-102 | TODO |
| 241 | `dggPollSize` | `/x-dggerino/poll-size` | `EnumStringSetting<DggPollSize>` | `DggPollSize::Large` | WP-307 (+UI: GeneralPage) | TODO |
| 242 | `blacklistedUsersSetting` | `/highlighting/blacklist` | `ChatterinoSetting<std::vector<HighlightBlacklistUser>>` | `` | WP-304 (via controller model) | TODO |
| 243 | `ignoredMessagesSetting` | `/ignore/phrases` | `ChatterinoSetting<std::vector<IgnorePhrase>>` | `` | WP-304 (via controller model) | TODO |
| 244 | `mutedChannelsSetting` | `/pings/muted` | `ChatterinoSetting<std::vector<QString>>` | `` | WP-306 (via controller model) | TODO |
| 245 | `filterRecordsSetting` | `/filtering/filters` | `ChatterinoSetting<std::vector<FilterRecordPtr>>` | `` | WP-304 (via controller model) | TODO |
| 246 | `nicknamesSetting` | `/nicknames` | `ChatterinoSetting<std::vector<Nickname>>` | `` | WP-304 (via controller model) | TODO |
| 247 | `moderationActionsSetting` | `/moderation/actions` | `ChatterinoSetting<std::vector<ModerationAction>>` | `` | WP-305 (via controller model) | TODO |
| 248 | `loggedChannelsSetting` | `/logging/channels` | `ChatterinoSetting<std::vector<ChannelLog>>` | `` | WP-306 (via controller model) | TODO |
| 249 | `settingsVersion` | `/misc/settingsVersion` | `IntSetting` | `0` | WP-108 (no direct reader found; verify when porting) | TODO |
<!-- settings:end -->

---

## Appendix C — Built-in command inventory (96 registrations)

From `CommandController.cpp` (`registerCommand`). Plus: `/w` and `.w` (the `TWITCH_WHISPER_COMMANDS` loop → `sendWhisper`), user-defined commands (`/commands` setting, WP-305), and command aliases/`$(…)` variable substitution handled by the framework (WP-305). `ban`, `timeout`, `unban`/`untimeout` and `delete` also dispatch to Kick via `builtin/kick/ModerationActions` (WP-501). `debug` = developer-only; port unless WP notes say otherwise. In **DGG channels** the commands in `isDggOwnCommand` (`/w /whisper /msg /message /tell /t /notify /ignore /unignore /unignoreall /mentions /m /die /suicide /bitly /embed /e /postembed /pe`) are handled by `DggChatServer::sendChatMessage`, not by the built-ins; any other slash command except `/me` is refused with a system message (WP-107).

<!-- commands:start -->
| # | Command | Handler | Defined in | Owner WP | Debug | Status |
|---|---|---|---|---|---|---|
| 1 | `/ignore` | `ignoreUser` | `builtin/twitch/Block.cpp` | WP-409 |  | PORTED |
| 2 | `/unignore` | `unignoreUser` | `builtin/twitch/Block.cpp` | WP-409 |  | PORTED |
| 3 | `/follow` | `follow` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 4 | `/unfollow` | `unfollow` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 5 | `/debug-args` | `listArgs` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 6 | `/debug-env` | `listEnvironmentVariables` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 7 | `/uptime` | `uptime` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 8 | `/block` | `blockUser` | `builtin/twitch/Block.cpp` | WP-409 |  | PORTED |
| 9 | `/unblock` | `unblockUser` | `builtin/twitch/Block.cpp` | WP-409 |  | PORTED |
| 10 | `/user` | `user` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 11 | `/usercard` | `openUsercard` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 12 | `/requests` | `requests` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 13 | `/lowtrust` | `lowtrust` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 14 | `/chatters` | `chatters` | `builtin/twitch/Chatters.cpp` | WP-409 |  | PORTED |
| 15 | `/test-chatters` | `testChatters` | `builtin/twitch/Chatters.cpp` | WP-409 | yes | PORTED |
| 16 | `/mods` | `getModerators` | `builtin/twitch/GetModerators.cpp` | WP-409 |  | PORTED |
| 17 | `/clip` | `clip` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 18 | `/marker` | `marker` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 19 | `/streamlink` | `streamlink` | `builtin/Misc.cpp` | WP-506 |  | Implemented, CI pending |
| 20 | `/popout` | `popout` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 21 | `/popup` | `popup` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 22 | `/clearmessages` | `clearmessages` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 23 | `/settitle` | `setTitle` | `builtin/twitch/UpdateChannel.cpp` | WP-409 |  | PORTED |
| 24 | `/setgame` | `setGame` | `builtin/twitch/UpdateChannel.cpp` | WP-409 |  | PORTED |
| 25 | `/openurl` | `openURL` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 26 | `/raw` | `sendRawMessage` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 27 | `/reply` | `sendReply` | `builtin/twitch/SendReply.cpp` | WP-409 |  | PORTED |
| 28 | `/fakemsg` | `injectFakeMessage` | `builtin/Misc.cpp` | WP-305 | yes | PORTED |
| 29 | `/debug-update-to-no-stream` | `injectStreamUpdateNoStream` | `builtin/Misc.cpp` | WP-305 | yes | PORTED |
| 30 | `/copy` | `copyToClipboard` | `builtin/Misc.cpp` | WP-305 |  | PORTED |
| 31 | `/color` | `updateUserColor` | `builtin/twitch/UpdateColor.cpp` | WP-409 |  | PORTED |
| 32 | `/clear` | `deleteAllMessages` | `builtin/twitch/DeleteMessages.cpp` | WP-409 |  | PORTED |
| 33 | `/delete` | `deleteOneMessage` | `builtin/twitch/DeleteMessages.cpp` | WP-409 |  | PORTED |
| 34 | `/mod` | `addModerator` | `builtin/twitch/AddModerator.cpp` | WP-409 |  | PORTED |
| 35 | `/unmod` | `removeModerator` | `builtin/twitch/RemoveModerator.cpp` | WP-409 |  | PORTED |
| 36 | `/announce` | `sendAnnouncement` | `builtin/twitch/Announce.cpp` | WP-409 |  | PORTED |
| 37 | `/announceblue` | `sendAnnouncementBlue` | `builtin/twitch/Announce.cpp` | WP-409 |  | PORTED |
| 38 | `/announcegreen` | `sendAnnouncementGreen` | `builtin/twitch/Announce.cpp` | WP-409 |  | PORTED |
| 39 | `/announceorange` | `sendAnnouncementOrange` | `builtin/twitch/Announce.cpp` | WP-409 |  | PORTED |
| 40 | `/announcepurple` | `sendAnnouncementPurple` | `builtin/twitch/Announce.cpp` | WP-409 |  | PORTED |
| 41 | `/vip` | `addVIP` | `builtin/twitch/AddVIP.cpp` | WP-409 |  | PORTED |
| 42 | `/unvip` | `removeVIP` | `builtin/twitch/RemoveVIP.cpp` | WP-409 |  | PORTED |
| 43 | `/unban` | `unbanUser` | `builtin/twitch/Unban.cpp` | WP-409 |  | PORTED |
| 44 | `/untimeout` | `unbanUser` | `builtin/twitch/Unban.cpp` | WP-409 |  | PORTED |
| 45 | `/raid` | `startRaid` | `builtin/twitch/Raid.cpp` | WP-409 |  | PORTED |
| 46 | `/unraid` | `cancelRaid` | `builtin/twitch/Raid.cpp` | WP-409 |  | PORTED |
| 47 | `/emoteonly` | `emoteOnly` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 48 | `/emoteonlyoff` | `emoteOnlyOff` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 49 | `/subscribers` | `subscribers` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 50 | `/subscribersoff` | `subscribersOff` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 51 | `/slow` | `slow` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 52 | `/slowoff` | `slowOff` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 53 | `/followers` | `followers` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 54 | `/followersoff` | `followersOff` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 55 | `/uniquechat` | `uniqueChat` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 56 | `/r9kbeta` | `uniqueChat` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 57 | `/uniquechatoff` | `uniqueChatOff` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 58 | `/r9kbetaoff` | `uniqueChatOff` | `builtin/twitch/ChatSettings.cpp` | WP-409 |  | PORTED |
| 59 | `/timeout` | `sendTimeout` | `builtin/twitch/Ban.cpp` | WP-409 |  | PORTED |
| 60 | `/ban` | `sendBan` | `builtin/twitch/Ban.cpp` | WP-409 |  | PORTED |
| 61 | `/banid` | `sendBanById` | `builtin/twitch/Ban.cpp` | WP-409 |  | PORTED |
| 62 | `/warn` | `sendWarn` | `builtin/twitch/Warn.cpp` | WP-409 |  | PORTED |
| 63 | `/monitor` | `monitorUser` | `builtin/twitch/LowTrust.cpp` | WP-409 |  | PORTED |
| 64 | `/restrict` | `restrictUser` | `builtin/twitch/LowTrust.cpp` | WP-409 |  | PORTED |
| 65 | `/unmonitor` | `unmonitorUser` | `builtin/twitch/LowTrust.cpp` | WP-409 |  | PORTED |
| 66 | `/unrestrict` | `unrestrictUser` | `builtin/twitch/LowTrust.cpp` | WP-409 |  | PORTED |
| 67 | `/vips` | `getVIPs` | `builtin/twitch/GetVIPs.cpp` | WP-409 |  | PORTED |
| 68 | `/commercial` | `startCommercial` | `builtin/twitch/StartCommercial.cpp` | WP-409 |  | PORTED |
| 69 | `/unstable-set-user-color` | `unstableSetUserClientSideColor` | `builtin/Misc.cpp` | WP-305 | yes | PORTED |
| 70 | `/debug-force-image-gc` | `forceImageGarbageCollection` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 71 | `/debug-force-image-unload` | `forceImageUnload` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 72 | `/debug-force-layout-channel-views` | `forceLayoutChannelViews` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 73 | `/debug-increment-image-generation` | `incrementImageGeneration` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 74 | `/debug-invalidate-buffers` | `invalidateBuffers` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 75 | `/debug-kick-raw-event` | `debugKickRawEvent` | `builtin/kick/KickRawEvent.cpp` | WP-501 | yes | TODO |
| 76 | `/debug-eventsub` | `eventsub` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 77 | `/debug-test` | `debugTest` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 78 | `/debug-relaunch-with-console` | `relaunchWithConsole` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 79 | `/debug-disable-logfile` | `disableLogfile` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 80 | `/debug-enable-logfile` | `enableLogfile` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 81 | `/debug-relaunch-with-logfile` | `relaunchWithLogfile` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | TODO |
| 82 | `/debug-seventv-presence` | `seventvPresence` | `builtin/chatterino/Debugging.cpp` | WP-305 | yes | PORTED |
| 83 | `/shield` | `shieldModeOn` | `builtin/twitch/ShieldMode.cpp` | WP-409 |  | PORTED |
| 84 | `/shieldoff` | `shieldModeOff` | `builtin/twitch/ShieldMode.cpp` | WP-409 |  | PORTED |
| 85 | `/shoutout` | `sendShoutout` | `builtin/twitch/Shoutout.cpp` | WP-409 |  | PORTED |
| 86 | `/poll` | `createPoll` | `builtin/twitch/Poll.cpp` | WP-409 |  | PORTED |
| 87 | `/cancelpoll` | `cancelPoll` | `builtin/twitch/Poll.cpp` | WP-409 |  | PORTED |
| 88 | `/endpoll` | `endPoll` | `builtin/twitch/Poll.cpp` | WP-409 |  | PORTED |
| 89 | `/prediction` | `createPrediction` | `builtin/twitch/Prediction.cpp` | WP-409 |  | PORTED |
| 90 | `/lockprediction` | `lockPrediction` | `builtin/twitch/Prediction.cpp` | WP-409 |  | PORTED |
| 91 | `/cancelprediction` | `cancelPrediction` | `builtin/twitch/Prediction.cpp` | WP-409 |  | PORTED |
| 92 | `/completeprediction` | `completePrediction` | `builtin/twitch/Prediction.cpp` | WP-409 |  | PORTED |
| 93 | `/pin` | `pin` | `builtin/twitch/Pin.cpp` | WP-409 |  | PORTED |
| 94 | `/unpin` | `unpin` | `builtin/twitch/Pin.cpp` | WP-409 |  | PORTED |
| 95 | `/c2-set-logging-rules` | `setLoggingRules` | `builtin/chatterino/Debugging.cpp` | WP-305 |  | TODO |
| 96 | `/c2-theme-autoreload` | `toggleThemeReload` | `builtin/chatterino/Debugging.cpp` | WP-305 |  | TODO |
<!-- commands:end -->

---

## Appendix D — Hotkey action inventory (76)

From `controllers/hotkeys/ActionNames.hpp` (WP-305 model/dispatch; action implementations live in the handler file shown). Default bindings are in `HotkeyController.cpp` (WP-305) and must be ported verbatim.

<!-- hotkeys:start -->
| # | Category | Action | Display name | Handled in | Status |
|---|---|---|---|---|---|
| 1 | PopupWindow | `reject` | Confirmable popups: Cancel | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 2 | PopupWindow | `accept` | Confirmable popups: Confirm | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 3 | PopupWindow | `delete` | Close | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 4 | PopupWindow | `openTab` | Select Tab | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 5 | PopupWindow | `scrollPage` | Scroll | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 6 | PopupWindow | `search` | Focus search box | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 7 | PopupWindow | `execModeratorAction` | Usercard: execute moderation action | ReplyThreadPopup, UserInfoPopup | TODO |
| 8 | PopupWindow | `pin` | Usercard, reply thread: pin window | ReplyThreadPopup, UserInfoPopup | TODO |
| 9 | Split | `changeChannel` | Change channel | Split, SplitHeader | TODO |
| 10 | Split | `clearMessages` | Clear messages | Split, SplitHeader | TODO |
| 11 | Split | `createClip` | Create a clip | Split, SplitHeader | TODO |
| 12 | Split | `delete` | Close | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 13 | Split | `focus` | Focus neighbouring split | Split | TODO |
| 14 | Split | `openInBrowser` | Open channel in browser | Split, SplitHeader | TODO |
| 15 | Split | `openPlayerInBrowser` | Open stream in browser player | Split, SplitHeader | TODO |
| 16 | Split | `openInCustomPlayer` | Open stream in custom player | Split, SplitHeader | TODO |
| 17 | Split | `openInStreamlink` | Open stream in streamlink | Split, SplitHeader | TODO |
| 18 | Split | `openModView` | Open mod view in browser | Split, SplitHeader | TODO |
| 19 | Split | `openViewerList` | Open chatter list | Split, SplitHeader | TODO |
| 20 | Split | `pickFilters` | Pick filters | Split, SplitHeader | TODO |
| 21 | Split | `reconnect` | Reconnect to chat | Split, SplitHeader | TODO |
| 22 | Split | `reloadEmotes` | Reload emotes | Split, SplitHeader | TODO |
| 23 | Split | `runCommand` | Run a command | Split | TODO |
| 24 | Split | `scrollPage` | Scroll | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 25 | Split | `scrollToBottom` | Scroll to the bottom | Split | TODO |
| 26 | Split | `scrollToTop` | Scroll to the top | Split | TODO |
| 27 | Split | `setChannelNotification` | Set channel live notification | Split, SplitHeader | TODO |
| 28 | Split | `setModerationMode` | Set moderation mode | Split, SplitHeader | TODO |
| 29 | Split | `showSearch` | Search current channel | Split, SplitHeader | TODO |
| 30 | Split | `showGlobalSearch` | Search all channels | Split | TODO |
| 31 | Split | `debug` | Show debug popup | Split | TODO |
| 32 | Split | `popupOverlay` | New overlay popup | Split, SplitHeader | Implemented |
| 33 | Split | `toggleOverlayInertia` | Toggle overlay click-through | OverlayWindow, Split | Implemented |
| 34 | Split | `setHighlightSounds` | Set highlight sounds | Split, SplitHeader | TODO |
| 35 | Split | `openSubscriptionPage` | Open subscription page | Split, SplitHeader | TODO |
| 36 | Split | `changeMultichannelContext` | Change multi channel context | Split | TODO |
| 37 | SplitInput | `cancelReply` | Cancel reply | SplitInput | TODO |
| 38 | SplitInput | `clear` | Clear message | SplitInput | TODO |
| 39 | SplitInput | `copy` | Copy | SplitInput | TODO |
| 40 | SplitInput | `cursorToStart` | To start of message | SplitInput | TODO |
| 41 | SplitInput | `cursorToEnd` | To end of message | SplitInput | TODO |
| 42 | SplitInput | `nextMessage` | Choose next sent message | SplitInput | TODO |
| 43 | SplitInput | `openEmotesPopup` | Open emotes list | SplitInput | TODO |
| 44 | SplitInput | `paste` | Paste | SplitInput | TODO |
| 45 | SplitInput | `previousMessage` | Choose previously sent message | SplitInput | TODO |
| 46 | SplitInput | `redo` | Redo | SplitInput | TODO |
| 47 | SplitInput | `selectReplyTarget` | Select message to reply to | SplitInput | TODO |
| 48 | SplitInput | `selectAll` | Select all | SplitInput | TODO |
| 49 | SplitInput | `selectWord` | Select word | SplitInput | TODO |
| 50 | SplitInput | `sendMessage` | Send message | SplitInput | TODO |
| 51 | SplitInput | `undo` | Undo | SplitInput | TODO |
| 52 | SplitInput | `incremental-search-history` | Incrementally search through the input history | SplitInput | TODO |
| 53 | Window | `addCheerMessage` | Debug: Add cheer test message | Window | TODO |
| 54 | Window | `addEmoteMessage` | Debug: Add emote test message | Window | TODO |
| 55 | Window | `addLinkMessage` | Debug: Add test message with a link | Window | TODO |
| 56 | Window | `addMiscMessage` | Debug: Add misc test message | Window | TODO |
| 57 | Window | `addRewardMessage` | Debug: Add reward test message | Window | TODO |
| 58 | Window | `addSubMessage` | Debug: Add sub test message | Window | TODO |
| 59 | Window | `moveTab` | Move tab | Window | TODO |
| 60 | Window | `newSplit` | Create a new split | Window | TODO |
| 61 | Window | `newTab` | Create a new tab | Window | TODO |
| 62 | Window | `openSettings` | Open settings | GeneralPage, Window | TODO |
| 63 | Window | `openAccountSelector` | Open account selector | Window | TODO |
| 64 | Window | `openFollowedChannels` | Open Following window | SplitHeader, Window | TODO |
| 65 | Window | `openTab` | Select tab | ChatterListWidget, DggEmbedsWindow, DggViewerListWidget | TODO |
| 66 | Window | `openQuickSwitcher` | Open the quick switcher | Window | TODO |
| 67 | Window | `popup` | New popup | NotebookTab, SplitHeader, Window | TODO |
| 68 | Window | `quit` | Quit Chatterino | Window | TODO |
| 69 | Window | `removeTab` | Remove current tab | GeneralPage, NotebookTab, Window | TODO |
| 70 | Window | `reopenSplit` | Reopen closed split | Window | TODO |
| 71 | Window | `selectTabHistoryBack` | Select previous tab from visit history | Window | TODO |
| 72 | Window | `selectTabHistoryForward` | Select next tab from visit history | Window | TODO |
| 73 | Window | `setStreamerMode` | Set streamer mode | Window | TODO |
| 74 | Window | `toggleLocalR9K` | Toggle local unique chat (R9K) | GeneralPage, Window | TODO |
| 75 | Window | `zoom` | Zoom in/out | OverlayWindow, Window | TODO |
| 76 | Window | `setTabVisibility` | Set tab visibility | Notebook, Window | TODO |
<!-- hotkeys:end -->

---

## Appendix E — DGG protocol inventory (WP-106 / WP-107)

Server events routed by `DggChatServer` (handler table, `DggChatServer.cpp`):

<!-- dgg-events:start -->
| Event | C++ handler | Owner |
|---|---|---|
| `MSG` | `onChatMessage` | WP-107 |
| `MUTE` | `onModeration` | WP-107 |
| `UNMUTE` | `onModeration` | WP-107 |
| `BAN` | `onModeration` | WP-107 |
| `UNBAN` | `onModeration` | WP-107 |
| `SUBONLY` | `onModeration` | WP-107 |
| `DEATH` | `onDeath` | WP-107 |
| `BROADCAST` | `onBroadcast` | WP-107 |
| `XPOST` | `onXPost` | WP-107 |
| `PIN` | `onPin` | WP-107 |
| `POLLSTART` | `onPoll` | WP-107 |
| `POLLSTOP` | `onPoll` | WP-107 |
| `VOTECAST` | `onPoll` | WP-107 |
| `VOTECOUNTED` | `onPoll` | WP-107 |
| `NAMES` | `onNames` | WP-107 |
| `ME` | `onMe` | WP-107 |
| `PRIVMSG` | `onWhisper` | WP-107 |
| `PRIVMSGSENT` | `ignored (nullptr)` | WP-107 |
| `ERR` | `onError` | WP-107 |
| `REFRESHCHATASSETS` | `onRefreshAssets` | WP-107 |
| `UPDATEUSER` | `onUserUpdated` | WP-107 |
| `JOIN` | `onUserPresence` | WP-107 |
| `QUIT` | `onUserPresence` | WP-107 |
| `USERSDELTA` | `onUserPresence` | WP-107 |
<!-- dgg-events:end -->

Client → server frames sent: `CASTVOTE`, `DIE`, `MSG`, `PRIVMSG` (`MSG`, `PRIVMSG` whisper, `CASTVOTE`, `DIE`). Other DGG behaviours that must have explicit rows in PARITY when split out: history hold-back until manifests load, `/mentions` (disabled by server — keep the explanatory message), stream polling every 60 s vs live-socket freshness, login-key auth (never logged), combos, flairs, rainbow nicks, pinned message, polls (+`dggPollSize`), site embeds window, viewer list, `no-http2` workaround (`x-dggerino/no-http2`).

---

## Appendix F — Test inventory (549 cases) and where each is ported

Every C++ test **case** (`TEST/TEST_F/TEST_P`) is in scope for porting unless its file is `OUT`. Counts are extracted from the source; the checker re-counts them. Rust test names follow §6.4.

**Status (2026-12-24):** `DONE` and other earlier notes are kept as recorded. `TODO` rows were re-checked by test name only, which says nothing about passing: `PORTED` means every case has a same-named Rust test. A row still `TODO` may have renamed Rust tests.

<!-- tests:start -->
| C++ test file | Cases | Crate | WP | Status |
|---|---|---|---|---|
| `tests/src/AccessGuard.cpp` | 2 | chat-util | WP-101 | DROPPED (no Rust type: std, serde or bitflags replace it) |
| `tests/src/Aliases.cpp` | 4 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/ApngDecoder.cpp` | 7 | chat-images | WP-105 | PORTED (covered by `apng_parity`) |
| `tests/src/AsciiArt.cpp` | 3 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/BalancedResolverResults.cpp` | 14 | chat-net | WP-102 | PORTED (covered by crate tests) |
| `tests/src/BasicPubSub.cpp` | 3 | chat-net | WP-102 | PORTED (covered by `chat-net/src/pubsub.rs` tests) |
| `tests/src/BttvLiveUpdates.cpp` | 1 | emote-providers | WP-407 | PORTED (`tests/providers.rs`; the test server is written in Rust) |
| `tests/src/CancellationToken.cpp` | 11 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/ChannelChatters.cpp` | 5 | chat-model | WP-103 | DONE |
| `tests/src/ChannelHelpers.cpp` | 2 | chat-model | WP-103 | DONE |
| `tests/src/ChatterSet.cpp` | 3 | chat-model | WP-103 | DONE |
| `tests/src/ColorInput.cpp` | 1 | app-ui | WP-303 | PORTED (the case as a unit test in `live/dialogs.rs`) |
| `tests/src/Commands.cpp` | 5 | chat-rules | WP-305 | PORTED (`E2E` is `commands::end_to_end` in `twitch-chat/tests/server.rs`) |
| `tests/src/Contributors.cpp` | 1 | app-ui | WP-303 | PORTED (the case as a unit test in `live/pages.rs`) |
| `tests/src/DggAccount.cpp` | 2 | dgg | WP-106 | DONE |
| `tests/src/DggEmoteCss.cpp` | 51 | emote-css | WP-104 | DONE |
| `tests/src/DggFrame.cpp` | 8 | dgg | WP-106 | DONE |
| `tests/src/DggLiveSocket.cpp` | 3 | dgg | WP-106 | DONE |
| `tests/src/DggManifest.cpp` | 8 | dgg | WP-106 | DONE |
| `tests/src/DggMentions.cpp` | 11 | dgg | WP-106 | DONE |
| `tests/src/DggMessage.cpp` | 55 | dgg | WP-107 | DONE |
| `tests/src/DggStream.cpp` | 14 | dgg | WP-106 | DONE |
| `tests/src/Emojis.cpp` | 2 | chat-images | WP-105 | PORTED (written 2026-12-24, not run) |
| `tests/src/EventSubMessages.cpp` | 2 | twitch-eventsub | WP-405 | DONE |
| `tests/src/ExponentialBackoff.cpp` | 3 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/Filters.cpp` | 5 | chat-rules | WP-304 | TODO (3/5 matched by name; the 3 pass) |
| `tests/src/FlagsEnum.cpp` | 12 | chat-util | WP-101 | DROPPED (no Rust type: std, serde or bitflags replace it) |
| `tests/src/FormatTime.cpp` | 6 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/FunctionRef.cpp` | 6 | chat-util | WP-101 | DROPPED (no Rust type: std, serde or bitflags replace it) |
| `tests/src/Helix.cpp` | 1 | twitch-helix | WP-402 | DONE |
| `tests/src/Helpers.cpp` | 15 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/HighlightCommon.cpp` | 3 | chat-rules | WP-304 | TODO |
| `tests/src/HighlightController.cpp` | 3 | chat-rules | WP-304 | DONE |
| `tests/src/HighlightOutcome.cpp` | 6 | chat-rules | WP-304 | TODO |
| `tests/src/HighlightSounds.cpp` | 1 | chat-rules | WP-306 | PORTED (passes) |
| `tests/src/Hotkeys.cpp` | 1 | chat-rules | WP-305 | PORTED (all 12 argument examples pass) |
| `tests/src/IgnoreController.cpp` | 1 | chat-rules | WP-304 | DONE |
| `tests/src/Image.cpp` | 4 | chat-images | WP-105 | PORTED (written 2026-12-24, not run) |
| `tests/src/ImageUploader.cpp` | 9 | platform | WP-504 | Implemented, CI pending |
| `tests/src/IncognitoBrowser.cpp` | 1 | platform | WP-506 | DONE (Windows unit tests, 2026-12-28) |
| `tests/src/InputCompletion.cpp` | 16 | chat-rules | WP-302 | 15 strategy cases covered by chat-rules and app-ui tests. EmptyPopupDoesNotConsumeEnter is covered through GPUI key delivery in app-ui |
| `tests/src/InputHighlighter.cpp` | 3 | app-ui | WP-302 | DONE |
| `tests/src/IrcHelpers.cpp` | 1 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/IrcMessageHandler.cpp` | 4 | twitch-irc | WP-401 | DONE in twitch-chat (all 120 snapshots match) |
| `tests/src/LimitedQueue.cpp` | 6 | chat-model | WP-103 | DONE |
| `tests/src/LinkInfo.cpp` | 3 | emote-providers | WP-408 | PORTED |
| `tests/src/LinkParser.cpp` | 4 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/MessageLayout.cpp` | 1 | chat-layout | WP-201 | PORTED |
| `tests/src/MessageLayoutContainer.cpp` | 4 | chat-layout | WP-201 | TODO (3/4 matched by name) |
| `tests/src/MessageSimilarity.cpp` | 1 | chat-model | WP-103 | DONE |
| `tests/src/ModerationAction.cpp` | 1 | chat-rules | WP-305 | PORTED (six parsing examples pass. Checks the custom icon URL only, without image comparison) |
| `tests/src/NativeMessaging.cpp` | 4 | platform | WP-503 | TODO |
| `tests/src/NetworkCommon.cpp` | 4 | chat-net | WP-102 | PORTED (written 2026-12-24, not run) |
| `tests/src/NetworkRequest.cpp` | 11 | chat-net | WP-102 | PORTED (with `src/request.rs` tests; no `finally` or multipart cases; written 2026-12-24, not run) |
| `tests/src/NetworkResult.cpp` | 3 | chat-net | WP-102 | DROPPED (no Qt error codes; `format_error` differs, see `DEVIATIONS.md`) |
| `tests/src/NotebookTab.cpp` | 9 | app-ui | WP-301 | PORTED (five tab-mark cases as unit tests, four scroll cases as GPUI interaction tests) |
| `tests/src/NotificationController.cpp` | 2 | chat-rules | WP-306 | PORTED (passes; `StatusMessagesRespectUsernameStyle` in `twitch-chat`, for the lines, not through a whole channel) |
| `tests/src/OnceFlag.cpp` | 4 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/Plugins.cpp` | 36 | — | WP-701 | TODO |
| `tests/src/QMagicEnum.cpp` | 10 | chat-util | WP-101 | DROPPED (no Rust type: std, serde or bitflags replace it) |
| `tests/src/RatelimitBucket.cpp` | 1 | chat-util | WP-101 | PORTED (written 2026-12-24, not run) |
| `tests/src/Scrollbar.cpp` | 2 | app-ui | WP-203 | PORTED |
| `tests/src/Selection.cpp` | 10 | chat-model | WP-103 | DONE |
| `tests/src/Settings.cpp` | 5 | app-core | WP-308 | PORTED (passes) |
| `tests/src/SeventvEventAPI.cpp` | 2 | emote-providers | WP-407 | PORTED (`tests/providers.rs`; the test server is written in Rust) |
| `tests/src/SignalVector.cpp` | 3 | chat-model | WP-103 | DONE |
| `tests/src/SplitInput.cpp` | 26 | app-ui | WP-302 | PARTIAL (unit tests cover whisper targets, selection and undo, completion undo, popup key routing, multiline and Unicode cycling, and duplicate choices; the popup, send and undo cases also pass through GPUI key delivery. The reply cases pass too, with WP-410) |
| `tests/src/SpriteSheet.cpp` | 14 | chat-images | WP-105 | PORTED (written 2026-12-24, not run) |
| `tests/src/TabHistory.cpp` | 15 | chat-util | WP-301 | PORTED (all 15 pass in `tests/tab_history_parity.rs`) |
| `tests/src/TwitchChannel.cpp` | 3 | twitch-chat | WP-404 | DONE |
| `tests/src/TwitchIrc.cpp` | 3 | twitch-irc | WP-401 | DONE |
| `tests/src/TwitchPubSubClient.cpp` | 4 | twitch-chat | WP-406 | PORTED (`tests/pubsub.rs`; the test server is written in Rust) |
| `tests/src/TwitchUserColor.cpp` | 5 | twitch-chat | WP-404 | DONE |
| `tests/src/Updates.cpp` | 3 | platform | WP-505 | DONE (in `app-core`, Windows unit tests, 2026-12-28) |
| `tests/src/UtilSerializeList.cpp` | 3 | chat-util | WP-101 | DROPPED (no Rust type: std, serde or bitflags replace it) |
| `tests/src/UtilTwitch.cpp` | 6 | twitch-chat | WP-404 | DONE |
| `tests/src/WebSocketPool.cpp` | 2 | chat-net | WP-102 | PORTED (with `src/websocket.rs` echo tests; written 2026-12-24, not run) |
| `tests/src/XDGDesktopFile.cpp` | 1 | platform | WP-506 | DONE (Windows unit tests, 2026-12-28) |
| `tests/src/XDGDirectory.cpp` | 12 | platform | WP-506 | DONE (Windows unit tests, 2026-12-28) |
| `tests/src/XDGHelper.cpp` | 1 | platform | WP-506 | DONE (Windows unit tests, 2026-12-28) |
| `tests/src/controllers/plugins/LuaUtilitiesTest.cpp` | 6 | — | WP-701 | TODO |
<!-- tests:end -->

In-scope cases: **549**, of which 42 are the plugins' (WP-701).
