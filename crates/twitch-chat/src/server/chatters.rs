// SPDX-License-Identifier: MIT
//! What the chatter list of a Twitch channel shows. Ported from
//! `src/widgets/ChatterListWidget.cpp`.

use std::collections::HashSet;
use std::sync::Arc;

use chat_util::helpers::localize_number;
use twitch_helix::{ChannelUser, ErrorKind, HelixError};

use super::TwitchServer;
use super::commands::reason;
use crate::channel::TwitchChannel;

const MAX_CHATTERS: usize = 50_000;
const MAX_MODERATORS: usize = 1000;

/// A line of the chatter list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatterLine {
    /// Names a group.
    Heading(String),
    /// A chatter, or a remark.
    Name(String),
    /// Ends a group.
    Gap,
}

use ChatterLine::{Gap, Heading, Name};

/// The names of those who are always in a group, for the broadcaster.
struct Roles {
    moderators: HashSet<String>,
    vips: HashSet<String>,
}

fn logins(users: Vec<ChannelUser>) -> HashSet<String> {
    users.into_iter().map(|user| user.user_login).collect()
}

/// Adds a group, unless nobody is in it.
fn add(lines: &mut Vec<ChatterLine>, title: &str, names: Vec<String>) {
    if names.is_empty() {
        return;
    }
    let count = localize_number(names.len().try_into().unwrap_or_default());
    lines.push(Heading(format!("{title} ({count})")));
    lines.extend(names.into_iter().map(Name));
    lines.push(Gap);
}

/// Lists the chatters in groups. `roles` is `None` if the user may not know them.
fn list(broadcaster: &str, chatters: HashSet<String>, roles: Option<&Roles>) -> Vec<ChatterLine> {
    let mut chatters: Vec<_> = chatters.into_iter().collect();
    chatters.sort_unstable();
    let mut lines = Vec::new();
    if let Ok(index) = chatters.binary_search_by(|name| name.as_str().cmp(broadcaster)) {
        let name = Name(chatters.remove(index));
        lines.extend([Heading("Broadcaster".to_owned()), name, Gap]);
    }
    if let Some(roles) = roles {
        let (moderators, others): (Vec<_>, Vec<_>) = chatters
            .into_iter()
            .partition(|name| roles.moderators.contains(name));
        let (vips, others): (Vec<_>, Vec<_>) = others
            .into_iter()
            .partition(|name| roles.vips.contains(name));
        add(&mut lines, "Moderators", moderators);
        add(&mut lines, "VIPs", vips);
        add(&mut lines, "Chatters", others);
        return lines;
    }
    for (title, remark) in [
        ("Moderators", "Moderators cannot check who is a moderator"),
        ("VIPs", "Moderators cannot check who is a VIP"),
    ] {
        lines.extend([Heading(title.to_owned()), Name(remark.to_owned()), Gap]);
    }
    add(&mut lines, "Chatters", chatters);
    lines
}

/// `what` failed with `error`; `refused` is said if the user may not do it.
fn failure(what: &str, error: &HelixError, refused: &str) -> String {
    let reason = match error.kind {
        ErrorKind::UserNotAuthorized | ErrorKind::UserNotBroadcaster if !refused.is_empty() => {
            refused
        }
        _ => reason(error),
    };
    format!("{what}{reason}")
}

impl<Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> TwitchServer<Img, Set> {
    /// Fetches the chatters of a channel. Only its moderators may see them.
    pub fn list_chatters(
        &self,
        channel: &Arc<TwitchChannel<Img, Set>>,
        done: impl FnOnce(Vec<ChatterLine>) + Send + 'static,
    ) {
        if !channel.channel().has_mod_rights() {
            return done(vec![
                Name("Due to Twitch restrictions, this feature is only".to_owned()),
                Name("available for moderators.".to_owned()),
                Name("If you would like to see the Chatter list, you must".to_owned()),
                Name("use the Twitch website.".to_owned()),
            ]);
        }
        let channel = channel.clone();
        self.spawn(|server| async move {
            let lines = server.chatter_lines(&channel).await;
            done(lines.unwrap_or_else(|error| vec![Name(error)]));
        });
    }

    async fn chatter_lines(
        &self,
        channel: &TwitchChannel<Img, Set>,
    ) -> Result<Vec<ChatterLine>, String> {
        let (user, room) = (self.user(), channel.room_id());
        let roles = if user.is_named(channel.name()) {
            let moderators = self.helix.get_moderators(&room, MAX_MODERATORS).await;
            let moderators = moderators.map_err(|error| {
                let refused = "Due to Twitch restrictions, this command can only be used by the \
                               broadcaster. To see the list of mods you must use the Twitch \
                               website.";
                failure("Failed to get moderators: ", &error, refused)
            })?;
            let vips = self.helix.get_channel_vips(&room).await;
            let vips = vips.map_err(|error| {
                let refused = match error.kind {
                    ErrorKind::UserNotBroadcaster => {
                        "Due to Twitch restrictions, this command can only be used by the \
                         broadcaster. To see the list of VIPs you must use the Twitch website."
                    }
                    _ => "",
                };
                failure("Failed to list VIPs - ", &error, refused)
            })?;
            Some(Roles {
                moderators: logins(moderators),
                vips: logins(vips),
            })
        } else {
            None
        };
        let chatters = self.helix.get_chatters(&room, &user.user_id, MAX_CHATTERS);
        let chatters = chatters.await.map_err(|error| {
            let refused = "Due to Twitch restrictions, this command can only be used by \
                           moderators. To see the list of chatters you must use the Twitch \
                           website.";
            failure("Failed to get chatters: ", &error, refused)
        })?;
        Ok(list(channel.name(), chatters.logins, roles.as_ref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(names: &[&str]) -> HashSet<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    #[test]
    fn chatters_are_grouped() {
        let chatters = ["zoe", "forsen", "mod", "vip", "adam"];
        let roles = Roles {
            moderators: set(&["mod", "away"]),
            vips: set(&["vip"]),
        };
        let heading = |title: &str| Heading(title.to_owned());
        let name = |name: &str| Name(name.to_owned());
        assert_eq!(
            list("forsen", set(&chatters), Some(&roles)),
            [
                heading("Broadcaster"),
                name("forsen"),
                Gap,
                heading("Moderators (1)"),
                name("mod"),
                Gap,
                heading("VIPs (1)"),
                name("vip"),
                Gap,
                heading("Chatters (2)"),
                name("adam"),
                name("zoe"),
                Gap,
            ]
        );
    }

    #[test]
    fn moderators_see_no_roles() {
        let lines = list("forsen", set(&["b", "a"]), None);
        assert_eq!(lines[0], Heading("Moderators".to_owned()));
        let last: Vec<_> = lines[6..].to_vec();
        let names = [Name("a".to_owned()), Name("b".to_owned())];
        assert_eq!(last[0], Heading("Chatters (2)".to_owned()));
        assert_eq!(last[1..3], names);
    }
}
