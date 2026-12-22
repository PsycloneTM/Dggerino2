// SPDX-License-Identifier: MIT
//! The subset of Qt's `QTime` format strings used for timestamps (`en_US` locale).

use chat_model::element::TimeOfDay;
use std::fmt::Write as _;

/// Formats `time` like `QLocale("en_US").toString(time, format)`.
pub fn format_time(time: TimeOfDay, format: &str) -> String {
    let chars: Vec<char> = format.chars().collect();
    let twelve_hour = {
        let mut quoted = false;
        chars.iter().any(|&c| {
            quoted ^= c == '\'';
            !quoted && matches!(c, 'a' | 'A')
        })
    };
    let hour12 = match time.hour % 12 {
        0 => 12,
        h => h,
    };
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let run = chars[i..].iter().take_while(|&&x| x == c).count();
        let mut used = run.min(2);
        match c {
            'h' | 'H' | 'm' | 's' => {
                let value = match c {
                    'h' if twelve_hour => hour12,
                    'h' | 'H' => time.hour,
                    'm' => time.minute,
                    _ => time.second,
                };
                // writing to a String cannot fail
                let _ = write!(out, "{value:0used$}");
            }
            'a' | 'A' => {
                let marker = if time.hour < 12 { "am" } else { "pm" };
                if c == 'A' {
                    out.push_str(&marker.to_uppercase());
                } else {
                    out.push_str(marker);
                }
                used = if chars.get(i + 1).is_some_and(|n| matches!(n, 'p' | 'P')) {
                    2
                } else {
                    1
                };
            }
            '\'' => {
                if run >= 2 {
                    out.push('\'');
                    used = 2;
                } else {
                    let len = chars[i + 1..].iter().take_while(|&&x| x != '\'').count();
                    out.extend(&chars[i + 1..i + 1 + len]);
                    used = len + 2;
                }
            }
            _ => {
                out.push(c);
                used = 1;
            }
        }
        i += used;
    }
    out
}
