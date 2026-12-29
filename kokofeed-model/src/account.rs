use serde::{Deserialize, Serialize};

/// Milliseconds since the Unix epoch, UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Timestamp(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Network {
    Bluesky,
    Mastodon,
}

/// Identifies one signed-in account inside this app. Generated locally.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AccountId(pub String);

/// An id as the network knows it: an `at://` URI or DID on Bluesky, a numeric string on Mastodon.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RemoteId(pub String);

/// Where a signed-in account stands. Anything but `Active` needs a human-readable state in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Active,
    /// The refresh token expired or the session ended. Sign in again.
    Expired,
    /// The person revoked this app on the server.
    Revoked,
    SignedOut,
}

/// An account the person is signed in to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: AccountId,
    pub network: Network,
    /// The PDS host on Bluesky, the instance domain on Mastodon.
    pub server: String,
    /// Handle without a leading `@`, for example `alice.bsky.social` or `alice@mastodon.social`.
    pub handle: String,
    /// The DID on Bluesky, the numeric account id on Mastodon.
    pub remote_id: RemoteId,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub state: SessionState,
}

/// Any person or bot, as shown on a post or in search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub network: Network,
    pub remote_id: RemoteId,
    pub handle: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    pub bio: Option<crate::RichText>,
    pub followers: Option<u64>,
    pub following: Option<u64>,
    pub posts: Option<u64>,
    pub is_bot: bool,
    pub viewer: ProfileViewer,
    pub labels: Vec<ContentLabel>,
}

/// How the signed-in account relates to a profile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileViewer {
    pub following: bool,
    /// A follow you have asked for that the person has not accepted yet. Mastodon answers a
    /// follow to a locked account this way instead of with `following`; Bluesky has no such state.
    pub requested: bool,
    pub followed_by: bool,
    pub muted: bool,
    pub blocked: bool,
    pub blocked_by: bool,
}

/// A moderation label on a post or profile. Bluesky labelers set these; Mastodon
/// has no equivalent, so its content warnings map to [`crate::ContentWarning`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentLabel {
    pub value: String,
    /// The DID of the labeler that applied it.
    pub source: String,
}

impl Timestamp {
    /// Read an RFC 3339 time such as `2026-12-01T13:25:00.123Z` or `2026-12-01T15:25:00+02:00`.
    /// Returns `None` for anything else, including impossible dates.
    pub fn parse_rfc3339(text: &str) -> Option<Timestamp> {
        let b = text.as_bytes();
        let num = |from: usize, len: usize| -> Option<i64> {
            let digits = b.get(from..from + len)?;
            digits.iter().all(u8::is_ascii_digit).then(|| {
                digits
                    .iter()
                    .fold(0i64, |n, d| n * 10 + i64::from(d - b'0'))
            })
        };
        let sep = |at: usize, want: &[u8]| b.get(at).filter(|c| want.contains(c)).is_some();
        let (year, month, day) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
        let (hour, minute, second) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
        if !(sep(4, b"-") && sep(7, b"-") && sep(10, b"Tt") && sep(13, b":") && sep(16, b":")) {
            return None;
        }
        let mut at = 19;
        let mut millis = 0i64;
        if sep(at, b".") {
            let start = at + 1;
            let mut end = start;
            while b.get(end).is_some_and(u8::is_ascii_digit) {
                end += 1;
            }
            if end == start {
                return None;
            }
            let frac = b.get(start..end.min(start + 3))?;
            millis = frac.iter().fold(0i64, |n, d| n * 10 + i64::from(d - b'0'))
                * 10i64.pow(3 - frac.len() as u32);
            at = end;
        }
        let offset_minutes = match b.get(at)? {
            b'Z' | b'z' if at + 1 == b.len() => 0,
            sign @ (b'+' | b'-') if at + 6 == b.len() && sep(at + 3, b":") => {
                let m = num(at + 1, 2)? * 60 + num(at + 4, 2)?;
                if *sign == b'-' {
                    -m
                } else {
                    m
                }
            }
            _ => return None,
        };
        let leap_ok = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let days_in_month = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap_ok => 29,
            2 => 28,
            _ => return None,
        };
        if day < 1 || day > days_in_month || hour > 23 || minute > 59 || second > 60 {
            return None;
        }
        let secs = days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second
            - offset_minutes * 60;
        Some(Timestamp(secs * 1000 + millis))
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
