//! Alarms at set times of the day or beside a prayer, on chosen days of the week.

use crate::date;
use crate::prayer::{Prayer, Sky};
use crate::settings::or_default;
use serde::{Deserialize, Serialize};

/// More than this no longer fits the page.
pub const MOST: usize = 6;
pub const EVERY_DAY: u8 = 0b111_1111;
pub const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
/// An alarm missed while the PC slept still counts for this many minutes.
const LATE: Moment = 30;
/// How far an alarm can be from its prayer, in minutes, and the step between.
const BESIDE: std::ops::RangeInclusive<i32> = -120..=180;
pub const BESIDE_STEP: i32 = 5;

/// Minutes since 1 January 1970, as the clock on the wall shows them.
pub type Moment = i64;
const DAY: Moment = 24 * 60;

pub fn moment(year: u16, month: u16, day: u16, hour: u16, minute: u16) -> Moment {
    date::day(year, month, day) * DAY + hour as i64 * 60 + minute as i64
}

pub fn day(at: Moment) -> date::Day {
    at.div_euclid(DAY)
}

/// 0 is Monday.
pub fn weekday(at: Moment) -> usize {
    (at.div_euclid(DAY) + 3).rem_euclid(7) as usize
}

pub fn minute_of_day(at: Moment) -> u16 {
    at.rem_euclid(DAY) as u16
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Alarm {
    /// Minutes after midnight.
    pub minute: u16,
    /// One bit a day, starting with Monday.
    pub days: u8,
    pub on: bool,
    /// Rings beside this prayer instead of at `minute`.
    #[serde(default, deserialize_with = "or_default")]
    pub prayer: Option<Prayer>,
    /// Minutes after the prayer, or before it if negative.
    #[serde(default)]
    pub beside: i32,
}

impl Alarm {
    /// A new alarm starts at the next full hour.
    pub fn after(now: Moment) -> Self {
        let minute = (minute_of_day(now) / 60 + 1) % 24 * 60;
        Self { minute, days: EVERY_DAY, on: true, prayer: None, beside: 10 }
    }

    pub fn checked(mut self) -> Self {
        self.minute %= DAY as u16;
        self.days &= EVERY_DAY;
        self.beside = self.beside.clamp(*BESIDE.start(), *BESIDE.end());
        if self.days == 0 {
            self.days = EVERY_DAY;
        }
        self
    }

    /// Moves the time and wraps around midnight.
    pub fn shift(&mut self, minutes: i32) {
        self.minute = (self.minute as i32 + minutes).rem_euclid(DAY as i32) as u16;
    }

    pub fn shift_beside(&mut self, steps: i32) {
        self.beside = (self.beside + steps * BESIDE_STEP).clamp(*BESIDE.start(), *BESIDE.end());
    }

    /// `10 minutes after Fajr`, or nothing for an alarm at a set time.
    pub fn beside_label(&self) -> Option<String> {
        let prayer = self.prayer?.name();
        let minutes = wait(self.beside.unsigned_abs() as Moment);
        Some(match self.beside.signum() {
            0 => format!("At {prayer}"),
            1 => format!("{minutes} after {prayer}"),
            _ => format!("{minutes} before {prayer}"),
        })
    }

    pub fn has_day(&self, day: usize) -> bool {
        self.days >> day & 1 == 1
    }

    /// The last day stays, because an alarm without days would look on and never ring.
    pub fn flip_day(&mut self, day: usize) {
        let days = self.days ^ 1 << day;
        if days != 0 {
            self.days = days;
        }
    }

    pub fn days_label(&self) -> String {
        if self.days == EVERY_DAY {
            return "Every day".into();
        }
        let on: Vec<usize> = (0..7).filter(|d| self.has_day(*d)).collect();
        match on[..] {
            [first, .., last] if on.len() > 2 && last - first + 1 == on.len() => {
                format!("{} to {}", DAYS[first], DAYS[last])
            }
            _ => on.iter().map(|d| DAYS[*d]).collect::<Vec<_>>().join(", "),
        }
    }

    /// When it rings on a day. `None` without a city to work out the prayer for.
    pub fn time_on(&self, day: date::Day, sky: &Sky) -> Option<Moment> {
        match self.prayer {
            None => Some(day * DAY + self.minute as Moment),
            Some(prayer) => Some(sky.at(day, prayer)? + self.beside as Moment),
        }
    }

    /// The first time it rings after `at`.
    pub fn next(&self, at: Moment, sky: &Sky) -> Option<Moment> {
        if !self.on {
            return None;
        }
        // From yesterday, because an hour after Isha can be past midnight.
        let days = (-1..=7).map(|d| day(at) + d).filter(|d| self.has_day(weekday(d * DAY)));
        // Each day's comes after the one before, so the first one found is the soonest.
        days.filter_map(|d| self.time_on(d, sky)).find(|t| *t > at)
    }
}

pub fn soonest(alarms: &[Alarm], now: Moment, sky: &Sky) -> Option<Moment> {
    alarms.iter().filter_map(|a| a.next(now, sky)).min()
}

/// How long until something happens, in words.
pub fn wait(minutes: Moment) -> String {
    let count = |n: i64, unit: &str| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    match (minutes / DAY, minutes / 60 % 24, minutes % 60) {
        (0, 0, m) => count(m, "minute"),
        (0, h, 0) => count(h, "hour"),
        (0, h, m) => format!("{} {}", count(h, "hour"), count(m, "minute")),
        (d, 0, _) => count(d, "day"),
        (d, h, _) => format!("{} {}", count(d, "day"), count(h, "hour")),
    }
}

/// Notices when an alarm's time goes by.
pub struct Watch {
    seen: Moment,
}

impl Watch {
    pub fn new(now: Moment) -> Self {
        Self { seen: now }
    }

    pub fn rings(&mut self, alarms: &[Alarm], now: Moment, sky: &Sky) -> bool {
        // When summer time ends, the repeated hour must not ring twice. A bigger jump back means
        // that someone set the clock.
        if now < self.seen - 180 {
            self.seen = now;
        }
        if now <= self.seen {
            return false;
        }
        let from = self.seen.max(now - LATE);
        self.seen = now;
        alarms.iter().filter_map(|a| a.next(from, sky)).any(|t| t <= now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prayer::{Calendar, Prayers, tests::home};
    use std::sync::LazyLock;

    /// Jakarta, where Fajr is at 04:12 and Isha at 19:24 on 24 December 2026.
    fn sky() -> Sky<'static> {
        static JAKARTA: LazyLock<Prayers> = LazyLock::new(|| {
            let mut p = Prayers::default();
            p.move_to(home("ID", -6.21, 106.85));
            p
        });
        Sky { prayers: &JAKARTA, calendar: Calendar { ahead: |_| 420, ramadan: |_| false } }
    }

    fn at(day: u16, hour: u16, minute: u16) -> Moment {
        moment(2026, 12, day, hour, minute) // The 24th is a Thursday.
    }

    fn alarm(hour: u16, minute: u16, days: u8) -> Alarm {
        Alarm { minute: hour * 60 + minute, days, on: true, prayer: None, beside: 10 }
    }

    #[test]
    fn knows_the_calendar() {
        assert_eq!(moment(1970, 1, 1, 0, 0), 0);
        assert_eq!(moment(2000, 3, 1, 0, 0) - moment(2000, 2, 28, 0, 0), 2 * DAY);
        assert_eq!(moment(2026, 3, 1, 0, 0) - moment(2026, 2, 28, 0, 0), DAY);
        assert_eq!(moment(2027, 1, 1, 0, 0) - moment(2026, 12, 31, 23, 59), 1);
        assert_eq!(moment(2026, 12, 24, 5, 7) / DAY, 20_811);
        assert_eq!(DAYS[weekday(at(24, 23, 59))], "Thu");
    }

    #[test]
    fn rings_once_when_the_time_goes_by() {
        let alarms = [alarm(5, 30, EVERY_DAY)];
        let mut w = Watch::new(at(24, 5, 29));
        assert!(!w.rings(&alarms, at(24, 5, 29), &sky()));
        assert!(w.rings(&alarms, at(24, 5, 30), &sky()));
        assert!(!w.rings(&alarms, at(24, 5, 30), &sky()));
        assert!(!w.rings(&alarms, at(24, 5, 31), &sky()));
        // Setting an alarm to this very minute waits for tomorrow.
        assert!(!w.rings(&[alarm(5, 31, EVERY_DAY)], at(24, 5, 31), &sky()));
    }

    #[test]
    fn after_sleep_only_a_recent_alarm_rings() {
        let alarms = [alarm(5, 30, EVERY_DAY)];
        assert!(Watch::new(at(23, 22, 0)).rings(&alarms, at(24, 5, 50), &sky()));
        assert!(!Watch::new(at(23, 22, 0)).rings(&alarms, at(24, 9, 0), &sky()));
    }

    #[test]
    fn the_clock_may_go_back() {
        let alarms = [alarm(1, 30, EVERY_DAY)];
        let mut w = Watch::new(at(24, 1, 29));
        assert!(w.rings(&alarms, at(24, 1, 30), &sky()));
        w.rings(&alarms, at(24, 1, 59), &sky());
        assert!(!w.rings(&alarms, at(24, 1, 0), &sky()));
        assert!(!w.rings(&alarms, at(24, 1, 30), &sky()), "the repeated hour");
        // Someone corrects a clock that was days ahead.
        assert!(!w.rings(&alarms, at(20, 1, 29), &sky()));
        assert!(w.rings(&alarms, at(20, 1, 30), &sky()));
    }

    #[test]
    fn only_on_its_days() {
        let monday_and_thursday = alarm(5, 0, 0b000_1001);
        assert_eq!(monday_and_thursday.next(at(24, 4, 0), &sky()), Some(at(24, 5, 0)));
        assert_eq!(monday_and_thursday.next(at(24, 5, 0), &sky()), Some(at(28, 5, 0)));
        let only_today = alarm(5, 0, 0b000_1000);
        assert_eq!(only_today.next(at(24, 5, 0), &sky()), Some(at(31, 5, 0)));
        assert_eq!(Alarm { on: false, ..only_today.clone() }.next(at(24, 4, 0), &sky()), None);
        assert_eq!(soonest(&[only_today, monday_and_thursday], at(24, 6, 0), &sky()), Some(at(28, 5, 0)));
    }

    #[test]
    fn days_read_naturally() {
        let label = |days| alarm(5, 0, days).days_label();
        assert_eq!(label(EVERY_DAY), "Every day");
        assert_eq!(label(0b001_1111), "Mon to Fri");
        assert_eq!(label(0b110_0000), "Sat, Sun");
        assert_eq!(label(0b000_1001), "Mon, Thu");
        let mut a = alarm(5, 0, 1);
        a.flip_day(0);
        assert_eq!(a.days, 1, "the last day stays");
        a.flip_day(6);
        assert_eq!(a.days_label(), "Mon, Sun");
    }

    #[test]
    fn waits_read_naturally() {
        assert_eq!(wait(1), "1 minute");
        assert_eq!(wait(120), "2 hours");
        assert_eq!(wait(61), "1 hour 1 minute");
        assert_eq!(wait(2 * DAY + 5), "2 days");
        assert_eq!(wait(DAY + 60), "1 day 1 hour");
    }

    #[test]
    fn time_wraps_around_midnight() {
        let mut a = alarm(0, 0, EVERY_DAY);
        a.shift(-1);
        assert_eq!(a.minute, 1439);
        a.shift(60);
        assert_eq!(a.minute, 59);
        assert_eq!(Alarm::after(at(24, 23, 10)).minute, 0);
        assert_eq!(Alarm { minute: 5000, days: 0, ..a }.checked().days, EVERY_DAY);
    }

    #[test]
    fn follows_a_prayer_as_it_moves() {
        let a = Alarm { prayer: Some(Prayer::Fajr), beside: 10, ..alarm(0, 0, EVERY_DAY) };
        let fajr = |day| sky().at(date::day(2026, 12, day), Prayer::Fajr).unwrap();
        assert_eq!(a.next(at(24, 0, 0), &sky()), Some(fajr(24) + 10));
        assert_eq!(a.next(fajr(24) + 10, &sky()), Some(fajr(25) + 10));
        let mut w = Watch::new(fajr(24) + 9);
        assert!(w.rings(std::slice::from_ref(&a), fajr(24) + 10, &sky()));
        assert_eq!(a.beside_label().unwrap(), "10 minutes after Fajr");
        let nowhere = Prayers::default();
        assert_eq!(a.next(at(24, 0, 0), &Sky { prayers: &nowhere, ..sky() }), None, "no city");
    }

    #[test]
    fn past_midnight_still_belongs_to_the_evening_before() {
        // Thursdays only, five hours after an Isha that is late already.
        let late = Alarm { prayer: Some(Prayer::Isha), beside: 300, ..alarm(0, 0, 0b000_1000) };
        let rings = late.next(at(25, 0, 0), &sky()).unwrap();
        assert_eq!((day(rings), DAYS[weekday(rings)]), (day(at(25, 0, 0)), "Fri"));
    }

    #[test]
    fn stays_near_its_prayer() {
        let mut a = Alarm { prayer: Some(Prayer::Maghrib), ..alarm(0, 0, EVERY_DAY) };
        a.shift_beside(-2);
        assert_eq!(a.beside_label().unwrap(), "At Maghrib");
        a.shift_beside(-1);
        assert_eq!(a.beside_label().unwrap(), "5 minutes before Maghrib");
        a.shift_beside(1000);
        assert_eq!(a.beside_label().unwrap(), "3 hours after Maghrib");
        // From a file made before there were prayer alarms, and from a later one.
        let old: Alarm = serde_json::from_str(r#"{"minute": 300, "days": 127, "on": true}"#).unwrap();
        assert_eq!((old.prayer, old.minute), (None, 300));
        let odd: Alarm = serde_json::from_str(r#"{"minute": 300, "days": 127, "on": true, "prayer": "Duha"}"#).unwrap();
        assert_eq!(odd.prayer, None);
    }
}
