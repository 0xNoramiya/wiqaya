//! Calendar days, as numbers to count with, as `YYYY-MM-DD` keys, and as words.

/// Days since 1 January 1970 in local time.
pub type Day = i64;

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December",
];

/// Counts years from March, so that leap days come last.
pub fn day(year: u16, month: u16, day: u16) -> Day {
    let y = year as i64 - (month <= 2) as i64;
    let m = (month as i64 + 9) % 12;
    365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day as i64 - 1 - 719_468
}

/// Year, month and day of the month.
pub fn parts(day: Day) -> (u16, u16, u16) {
    let days = day + 719_468;
    let era = days.div_euclid(146_097);
    let d = days.rem_euclid(146_097);
    let y = (d - d / 1_460 + d / 36_524 - d / 146_096) / 365;
    let d = d - (365 * y + y / 4 - y / 100);
    let m = (5 * d + 2) / 153;
    let month = (m + 2) % 12 + 1;
    let year = era * 400 + y + (month <= 2) as i64;
    (year as u16, month as u16, (d - (153 * m + 2) / 5 + 1) as u16)
}

pub fn key(year: u16, month: u16, day: u16) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn name(day: Day) -> String {
    let (y, m, d) = parts(day);
    format!("{d} {} {y}", MONTHS[m as usize - 1])
}

/// `2026-03-04` as `4 March 2026`. Anything else comes back unchanged.
pub fn long(key: &str) -> String {
    let mut parts = key.split('-').map(|p| p.parse::<usize>().ok());
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(Some(y)), Some(Some(m @ 1..=12)), Some(Some(d)), None) => {
            format!("{d} {} {y}", MONTHS[m - 1])
        }
        _ => key.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_naturally() {
        assert_eq!(long(&key(2026, 3, 4)), "4 March 2026");
        assert_eq!(long("someday"), "someday");
        assert_eq!(long("2026-13-01"), "2026-13-01");
        assert_eq!(name(day(2027, 3, 9)), "9 March 2027");
    }

    #[test]
    fn days_and_dates_agree() {
        assert_eq!(day(1970, 1, 1), 0);
        assert_eq!(day(2026, 12, 24), 20_811);
        for n in -800..60_000 {
            let (y, m, d) = parts(n);
            assert_eq!(day(y, m, d), n, "{y}-{m}-{d}");
        }
        assert_eq!(parts(day(2028, 2, 29)), (2028, 2, 29));
    }
}
