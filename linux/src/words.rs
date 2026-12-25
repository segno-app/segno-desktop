//! Numbers, times and notices in words.

use gtk::glib;
use segno_client::{
    api::Time,
    http::Code,
    library::{Heading, ReadError, Section, Versions},
    machine::lane::{AddFailure, Notice},
    player::Reason,
};

/// Said by a screen reader after the name of the best match in Search.
pub const OPENS_WITH_RETURN: &str = "opens with Return";

pub const CONNECTION_LOST: &str = "The connection to Segno was lost. The app keeps trying.";
pub const APP_TOO_OLD: &str = "This app is too old for your Segno server. Update this app.";
pub const SERVER_TOO_OLD: &str = "Your Segno server is too old for this app. Update Segno on your server.";

/// Nothing when they fit together.
pub fn versions(versions: Versions) -> Option<&'static str> {
    match versions {
        Versions::Fit => None,
        Versions::AppTooOld => Some(APP_TOO_OLD),
        Versions::ServerTooOld => Some(SERVER_TOO_OLD),
    }
}

/// How long a song is, to the nearest second.
pub fn song_length(ms: u64) -> String {
    clock(ms + 500)
}

/// Where a song was left: "2:14 of 5:43".
pub fn place_in(position_ms: u64, length_ms: u64) -> String {
    format!("{} of {}", clock(position_ms), song_length(length_ms))
}

/// A place in a song: "4:05", or "1:02:07". The part of a second is dropped.
pub fn clock(ms: u64) -> String {
    let seconds = ms / 1_000;
    let (hours, minutes, seconds) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// "Pixel is offline · stopped at 1:41".
pub fn lost(device: &str, is_back: bool, ms: u64) -> String {
    let device = if device.is_empty() { "The other device" } else { device };
    let what = if is_back { "lost connection" } else { "is offline" };
    format!("{device} {what} · stopped at {}", clock(ms))
}

/// "42m", or "1h 18m".
pub fn length(ms: u64) -> String {
    let minutes = (ms + 30_000) / 60_000;
    if minutes >= 60 {
        format!("{}h {}m", minutes / 60, minutes % 60)
    } else {
        format!("{}m", minutes.max(1))
    }
}

pub fn songs(count: usize) -> String {
    counted(count, "song")
}

pub fn stars(count: u8) -> String {
    if count == 1 { "1 Star".into() } else { format!("{count} Stars") }
}

pub fn albums(count: usize) -> String {
    counted(count, "album")
}

fn counted(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn month(number: i32) -> &'static str {
    usize::try_from(number - 1).ok().and_then(|index| MONTHS.get(index)).copied().unwrap_or_default()
}

fn local(time: Time) -> Option<glib::DateTime> {
    glib::DateTime::from_unix_local(i64::try_from(time.0 / 1_000).ok()?).ok()
}

/// The day of the year.
pub fn today() -> i32 {
    glib::DateTime::now_local().map_or(0, |now| now.day_of_year())
}

/// "Nov 2026"
pub fn month_and_year(time: Time) -> String {
    let short = |time: glib::DateTime| {
        format!("{} {}", month(time.month()).get(..3).unwrap_or_default(), time.year())
    };
    local(time).map(short).unwrap_or_default()
}

/// "3 · last yesterday", "2 · last in November". Nothing when there is none.
pub fn plays(count: u32, last: Option<Time>) -> String {
    let last = last.and_then(|last| Some((local(last)?, glib::DateTime::now_local().ok()?)));
    match last {
        _ if count == 0 => String::new(),
        Some((then, now)) => format!("{count} · last {}", day_between(&then, &now)),
        None => count.to_string(),
    }
}

/// For words that stand alone.
pub fn capital(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// When a queue or an album was played last: "now", "5 minutes ago", "2 hours ago", "yesterday", "3 days ago", "in March".
pub fn ago(time: Time) -> String {
    let Some((then, now)) = local(time).zip(glib::DateTime::now_local().ok()) else { return String::new() };
    ago_between(&then, &now)
}

fn ago_between(then: &glib::DateTime, now: &glib::DateTime) -> String {
    let day = day_between(then, now);
    if day != "today" {
        return day;
    }
    match now.difference(then).as_minutes() {
        ..=0 => "now".into(),
        1 => "a minute ago".into(),
        minutes @ ..60 => format!("{minutes} minutes ago"),
        60..120 => "an hour ago".into(),
        minutes => format!("{} hours ago", minutes / 60),
    }
}

fn day_between(then: &glib::DateTime, now: &glib::DateTime) -> String {
    let midnight = |time: &glib::DateTime| {
        glib::DateTime::from_utc(time.year(), time.month(), time.day_of_month(), 0, 0, 0.0)
    };
    let days = match (midnight(now), midnight(then)) {
        (Ok(now), Ok(then)) => now.difference(&then).as_days(),
        _ => return String::new(),
    };
    match days {
        ..=0 => "today".into(),
        1 => "yesterday".into(),
        2..7 => format!("{days} days ago"),
        7..14 => "a week ago".into(),
        14..30 => format!("{} weeks ago", days / 7),
        _ if then.year() == now.year() => format!("in {}", month(then.month())),
        _ => format!("in {} {}", month(then.month()), then.year()),
    }
}

/// The seconds the desktop's time zone is ahead of UTC at this moment.
pub fn zone_offset(at: Time) -> i32 {
    let at = i64::try_from(at.0 / 1_000).ok().and_then(|at| glib::DateTime::from_unix_local(at).ok());
    at.map_or(0, |at| i32::try_from(at.utc_offset().as_seconds()).unwrap_or_default())
}

pub fn heading(heading: &Heading) -> String {
    match heading {
        Heading::Letter(letter) => letter.clone(),
        Heading::Year(Some(year)) => year.to_string(),
        Heading::Year(None) => "Undated".into(),
        Heading::Today => "Today".into(),
        Heading::Yesterday => "Yesterday".into(),
        Heading::ThisWeek => "This Week".into(),
        Heading::EarlierInMonth(number) => format!("Earlier in {}", month(i32::from(*number))),
        Heading::Month(number) => month(i32::from(*number)).into(),
        Heading::UnknownDate => "Unknown Date".into(),
    }
}

/// The heading of a part of a discography, and the kind of one album in it. A plain album needs no word.
pub fn section(section: Section) -> (&'static str, Option<&'static str>) {
    match section {
        Section::Albums => ("Albums", None),
        Section::Eps => ("EPs", Some("EP")),
        Section::Singles => ("Singles", Some("Single")),
        Section::Live => ("Live", Some("Live")),
        Section::Compilations => ("Compilations", Some("Compilation")),
        Section::Soundtracks => ("Soundtracks", Some("Soundtrack")),
        Section::Remixes => ("Remixes", Some("Remix")),
        Section::Demos => ("Demos", Some("Demo")),
        Section::Bootlegs => ("Bootlegs", Some("Bootleg")),
        Section::Interviews => ("Interviews", Some("Interview")),
        Section::AppearsOn => ("Appears On", Some("Appears On")),
    }
}

pub fn read_error(error: ReadError) -> (&'static str, &'static str) {
    match error {
        ReadError::NoAnswer => ("Segno Did Not Answer", "The page appears by itself when it is back."),
        ReadError::Gone => ("No Longer There", "It has been removed from the library."),
        ReadError::Failed => ("Could Not Be Read", "Segno gave an answer that the app does not understand."),
    }
}

/// One line for each.
pub fn notice(notice: &Notice) -> String {
    match notice {
        Notice::DidNotRespond { device } => format!("“{device}” did not respond"),
        Notice::CouldNot { device, reason } => match reason.as_str() {
            "song_unavailable" => format!("“{device}” could not play this song"),
            "offline" | "device_offline" | "no_answer" => format!("“{device}” is offline"),
            _ => format!("“{device}” could not do that"),
        },
        Notice::SegnoDidNotAnswer => "Segno did not answer".into(),
        Notice::Refused(code) => refused(code).into(),
        Notice::QueueChanged => "The queue changed meanwhile, so nothing was done".into(),
        Notice::NotAdded(AddFailure::NoAnswer) => "Segno did not answer".into(),
        Notice::NotAdded(AddFailure::Gone) => "It is no longer in the library".into(),
        Notice::NotAdded(AddFailure::Failed) => {
            "Segno gave an answer that the app does not understand".into()
        }
        Notice::NotAdded(AddFailure::Empty) => "There are no songs in it".into(),
        Notice::NothingToPlay => "None of these songs is in the library any more".into(),
        Notice::DidNotStart => "The song did not start".into(),
        Notice::PlaybackFailed(Reason::Broken) => "The connection broke off, so the music is paused".into(),
        Notice::PlaybackFailed(Reason::Unplayable) => "This song cannot be played".into(),
        Notice::PlaybackFailed(Reason::NoOutput) => "There is no sound output, so the music is paused".into(),
        Notice::Skipped { title } => format!("“{title}” cannot be played, so it was skipped"),
        Notice::Disliked { .. } => "The album will not play on this DJ again".into(),
        Notice::NotRated => "The rating could not be saved".into(),
        Notice::Internal => "Something went wrong in the app. The details are in its log".into(),
    }
}

fn refused(code: &Code) -> &'static str {
    match code {
        Code::EmptyQueue => "There is nothing to play",
        Code::EndOfQueue => "This is the last song of the queue",
        Code::NothingToPlay => "The DJ found nothing to play",
        Code::NoPlayer => "No device can play now",
        Code::DeviceOffline => "This device is offline",
        Code::SingleRelease => "There is only one album by this artist",
        Code::NotFound => "It is no longer in the library",
        Code::IndexMismatch | Code::VersionConflict | Code::UnknownItems => "The queue changed meanwhile",
        Code::Unavailable => "Segno is not ready yet",
        _ => "Segno refused this",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!([clock(0), clock(245_999), clock(3_727_000)], ["0:00", "4:05", "1:02:07"]);
        assert_eq!(
            [song_length(342_499), song_length(342_733), song_length(59_500)],
            ["5:42", "5:43", "1:00"]
        );
        assert_eq!(place_in(134_999, 342_733), "2:14 of 5:43");
        assert_eq!([length(10_000), length(2_520_000), length(4_680_000)], ["1m", "42m", "1h 18m"]);
        assert_eq!(lost("Pixel", false, 101_900), "Pixel is offline · stopped at 1:41");
        assert_eq!(lost("Pixel", true, 0), "Pixel lost connection · stopped at 0:00");
        assert_eq!([songs(1), albums(12)], ["1 song", "12 albums"]);
    }

    #[test]
    fn days() {
        let day = |year, month, day, hour| glib::DateTime::from_utc(year, month, day, hour, 0, 0.0).unwrap();
        let now = day(2026, 12, 22, 1);
        let cases = [
            (day(2026, 12, 22, 0), "today"),
            (day(2026, 12, 21, 23), "yesterday"),
            (day(2026, 12, 20, 9), "2 days ago"),
            (day(2026, 12, 15, 9), "a week ago"),
            (day(2026, 12, 8, 9), "2 weeks ago"),
            (day(2026, 11, 23, 9), "4 weeks ago"),
            (day(2026, 11, 22, 9), "in November"),
            (day(2025, 12, 23, 9), "in December 2025"),
        ];
        for (then, expected) in cases {
            assert_eq!(day_between(&then, &now), expected);
        }
        let ago = |minutes: i32| {
            ago_between(&day(2026, 12, 22, 20).add_minutes(-minutes).unwrap(), &day(2026, 12, 22, 20))
        };
        assert_eq!([ago(0), ago(1), ago(59)], ["now", "a minute ago", "59 minutes ago"]);
        assert_eq!([ago(119), ago(300), ago(1_260)], ["an hour ago", "5 hours ago", "yesterday"]);
    }
}
