//! Prayer times, worked out here from the sun. The city never leaves the PC.

use crate::alarm::Moment;
use crate::date::Day;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Prayer {
    Fajr,
    Dhuhr,
    Asr,
    Maghrib,
    Isha,
}

pub const ALL: [(&str, Prayer); 5] = [
    ("Fajr", Prayer::Fajr),
    ("Dhuhr", Prayer::Dhuhr),
    ("Asr", Prayer::Asr),
    ("Maghrib", Prayer::Maghrib),
    ("Isha", Prayer::Isha),
];

impl Prayer {
    pub fn name(self) -> &'static str {
        ALL[self as usize].0
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Home {
    pub city: String,
    pub country: String,
    /// Two letters, such as `ID`.
    pub code: String,
    pub lat: f64,
    pub lon: f64,
}

/// Where someone prays, and whose schedule they follow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prayers {
    pub home: Option<Home>,
    pub method: u32,
    /// Asr when a shadow is twice as long, as Hanafis pray it.
    pub late_asr: bool,
}

impl Default for Prayers {
    fn default() -> Self {
        Self { home: None, method: WORLD_LEAGUE, late_asr: false }
    }
}

enum Night {
    /// Degrees of the sun below the horizon.
    Angle(f64),
    /// Minutes after Maghrib, and in Ramadan.
    After(f64, f64),
}
use Night::{After, Angle};

pub struct Method {
    pub id: u32,
    pub name: &'static str,
    fajr: f64,
    isha: Night,
    /// Minutes the authority adds to each prayer, as measured against its published times.
    add: [f64; 5],
}

const WORLD_LEAGUE: u32 = 3;
const NONE: [f64; 5] = [0.0; 5];

const fn method(id: u32, name: &'static str, fajr: f64, isha: Night, add: [f64; 5]) -> Method {
    Method { id, name, fajr, isha, add }
}

/// Angles come from each authority. The first four were also checked against the times they publish.
pub const METHODS: &[Method] = &[
    method(20, "Kemenag, Indonesia", 20.0, Angle(18.0), [2.5, 3.5, 2.5, 3.3, 2.5]),
    method(17, "JAKIM, Malaysia", 18.0, Angle(18.0), [2.0, 2.8, 2.0, 2.0, 2.0]),
    method(11, "MUIS, Singapore", 20.0, Angle(18.0), [0.6, 1.7, 0.6, 0.7, 0.6]),
    method(13, "Diyanet, Türkiye", 18.0, Angle(17.0), [0.0, 4.7, 3.5, 6.4, -0.6]),
    method(3, "Muslim World League", 18.0, Angle(17.0), NONE),
    method(4, "Umm al-Qura, Makkah", 18.5, After(90.0, 120.0), NONE),
    method(5, "Egyptian Survey Authority", 19.5, Angle(17.5), NONE),
    method(1, "University of Islamic Sciences, Karachi", 18.0, Angle(18.0), NONE),
    method(2, "ISNA, North America", 15.0, Angle(15.0), NONE),
    method(8, "Gulf region", 19.5, After(90.0, 90.0), NONE),
    method(16, "Dubai", 18.2, Angle(18.2), NONE),
    method(9, "Kuwait", 18.0, Angle(17.5), NONE),
    method(10, "Qatar", 18.0, After(90.0, 90.0), NONE),
    method(23, "Ministry of Awqaf, Jordan", 18.0, Angle(18.0), [0.0, 0.0, 0.0, 5.0, 0.0]),
    method(21, "Morocco", 19.0, Angle(17.0), NONE),
    method(19, "Algeria", 18.0, Angle(17.0), NONE),
    method(18, "Tunisia", 18.0, Angle(18.0), NONE),
    method(12, "Musulmans de France", 12.0, Angle(12.0), NONE),
    method(14, "Muslims of Russia", 16.0, Angle(15.0), NONE),
];

pub fn method_name(id: u32) -> &'static str {
    find(id).name
}

fn find(id: u32) -> &'static Method {
    METHODS.iter().find(|m| m.id == id).unwrap_or(&METHODS[4])
}

impl Prayers {
    /// Moves to a city. A new country brings its own schedule along.
    pub fn move_to(&mut self, home: Home) {
        if self.home.as_ref().is_none_or(|h| h.code != home.code) {
            self.method = match home.code.as_str() {
                "ID" => 20,
                "MY" => 17,
                "SG" | "BN" => 11,
                "TR" => 13,
                "SA" => 4,
                "EG" | "SY" | "LB" | "LY" | "SD" | "IQ" | "PS" => 5,
                "PK" | "BD" | "IN" | "AF" | "LK" | "NP" => 1,
                "US" | "CA" => 2,
                "BH" | "OM" => 8,
                "AE" => 16,
                "KW" => 9,
                "QA" => 10,
                "JO" => 23,
                "MA" => 21,
                "DZ" => 19,
                "TN" => 18,
                "FR" => 12,
                "RU" => 14,
                _ => WORLD_LEAGUE,
            };
            let hanafi = ["PK", "BD", "IN", "AF", "NP", "UZ", "KZ", "KG", "TJ", "TM"];
            self.late_asr = hanafi.contains(&home.code.as_str());
        }
        self.home = Some(home);
    }
}

/// What only the PC knows about a day.
#[derive(Clone, Copy)]
pub struct Calendar {
    /// Minutes ahead of UTC.
    pub ahead: fn(Day) -> i64,
    pub ramadan: fn(Day) -> bool,
}

pub struct Sky<'a> {
    pub prayers: &'a Prayers,
    pub calendar: Calendar,
}

impl Sky<'_> {
    /// `None` without a city, or where the sun does not rise or set that day.
    pub fn at(&self, day: Day, prayer: Prayer) -> Option<Moment> {
        self.times(day).map(|t| t[prayer as usize])
    }

    pub fn times(&self, day: Day) -> Option<[Moment; 5]> {
        let home = self.prayers.home.as_ref()?;
        let how = find(self.prayers.method);
        let shadow = if self.prayers.late_asr { 2.0 } else { 1.0 };
        let sun = Sun { day, lat: home.lat, lon: home.lon };

        let noon = sun.settle(12.0, |t| sun.noon(t));
        let rise = sun.settle(6.0, |t| sun.below(HORIZON, t, -1.0));
        let set = sun.settle(18.0, |t| sun.below(HORIZON, t, 1.0));
        let asr = sun.settle(15.0, |t| {
            let lean = (home.lat - sun.position(t).0).abs().to_radians().tan();
            sun.below(-(1.0 / (shadow + lean)).atan().to_degrees(), t, 1.0)
        });
        if !(rise.is_finite() && set.is_finite() && asr.is_finite()) {
            return None;
        }
        // Far north the night never gets dark enough in summer, so a share of the night stands in.
        let night = 24.0 - (set - rise);
        let share = |angle: f64| night * angle / 60.0;
        let fajr = sun.settle(5.0, |t| sun.below(how.fajr, t, -1.0)).max(rise - share(how.fajr));
        let isha = match how.isha {
            Angle(a) => sun.settle(19.0, |t| sun.below(a, t, 1.0)).min(set + share(a)),
            After(minutes, in_ramadan) => {
                set + if (self.calendar.ramadan)(day) { in_ramadan } else { minutes } / 60.0
            }
        };

        // These are hours of the sun's own time over Greenwich.
        let clock = (self.calendar.ahead)(day) as f64 - home.lon * 4.0;
        let hours = [fajr, noon, asr, set, isha];
        Some(std::array::from_fn(|i| day * 1440 + (hours[i] * 60.0 + clock + how.add[i]).round() as Moment))
    }
}

/// The sun's edge on the horizon, bent by the air.
const HORIZON: f64 = 0.833;

struct Sun {
    day: Day,
    lat: f64,
    lon: f64,
}

impl Sun {
    /// Declination in degrees and the equation of time in hours, by the Astronomical Almanac's
    /// low precision formulas. They are good to a few seconds.
    fn position(&self, hour: f64) -> (f64, f64) {
        let d = self.day as f64 - 10_957.5 + (hour - self.lon / 15.0) / 24.0;
        let g = (357.529 + 0.985_600_28 * d).to_radians();
        let q = (280.459 + 0.985_647_36 * d).rem_euclid(360.0);
        let l = (q + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).to_radians();
        let e = (23.439 - 0.000_000_36 * d).to_radians();
        let ascension = (e.cos() * l.sin()).atan2(l.cos()).to_degrees() / 15.0;
        let equation = (q / 15.0 - ascension + 12.0).rem_euclid(24.0) - 12.0;
        ((e.sin() * l.sin()).asin().to_degrees(), equation)
    }

    fn noon(&self, hour: f64) -> f64 {
        12.0 - self.position(hour).1
    }

    /// When the sun is this far below the horizon, before noon (-1) or after it (1).
    /// Not a number on days when it never is.
    fn below(&self, angle: f64, hour: f64, side: f64) -> f64 {
        let (dec, lat) = (self.position(hour).0.to_radians(), self.lat.to_radians());
        let cos = (-angle.to_radians().sin() - dec.sin() * lat.sin()) / (dec.cos() * lat.cos());
        self.noon(hour) + side * cos.acos().to_degrees() / 15.0
    }

    /// The sun moves a little until the time found, so the answer is worked out again from there.
    fn settle(&self, guess: f64, time: impl Fn(f64) -> f64) -> f64 {
        (0..3).fold(guess, |t, _| time(t))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::date;

    pub fn home(code: &str, lat: f64, lon: f64) -> Home {
        Home { city: "City".into(), country: "Country".into(), code: code.into(), lat, lon }
    }

    /// Times of a day as `HH:MM`, with the schedule of the city's own country.
    fn times(code: &str, at: (f64, f64), day: (u16, u16, u16), calendar: Calendar) -> [i64; 5] {
        let mut prayers = Prayers::default();
        prayers.move_to(home(code, at.0, at.1));
        let day = date::day(day.0, day.1, day.2);
        Sky { prayers: &prayers, calendar }.times(day).unwrap().map(|t| t - day * 1440)
    }

    fn ahead(hours: i64) -> Calendar {
        const AHEAD: [fn(Day) -> i64; 13] =
            [|_| 0, |_| 60, |_| 120, |_| 180, |_| 240, |_| 300, |_| 360, |_| 420, |_| 480, |_| 540, |_| 600, |_| -240, |_| -300];
        let i = match hours {
            -4 => 11,
            -5 => 12,
            h => h as usize,
        };
        Calendar { ahead: AHEAD[i], ramadan: |_| false }
    }

    fn close(what: &str, got: [i64; 5], want: &str, within: i64) {
        let want: Vec<i64> = want
            .split(' ')
            .map(|t| t.split_once(':').map(|(h, m)| h.parse::<i64>().unwrap() * 60 + m.parse::<i64>().unwrap()).unwrap())
            .collect();
        for (i, (got, want)) in got.iter().zip(&want).enumerate() {
            // A time after midnight belongs to the evening before.
            let off = (got - want + 720).rem_euclid(1440) - 720;
            assert!(off.abs() <= within, "{what}, {}: {:02}:{:02}, off by {off}", ALL[i].0, got / 60, got % 60);
        }
    }

    /// Times published by the authorities themselves.
    #[test]
    fn agrees_with_official_schedules() {
        let jakarta = (-6.21, 106.85);
        close("Kemenag", times("ID", jakarta, (2026, 12, 1), ahead(7)), "04:06 11:45 15:10 17:58 19:13", 1);
        close("Kemenag", times("ID", jakarta, (2026, 6, 1), ahead(7)), "04:36 11:54 15:15 17:47 19:01", 1);
        close("JAKIM", times("MY", (3.139, 101.69), (2026, 12, 24), ahead(8)), "06:02 13:15 16:38 19:13 20:27", 1);
        close("Diyanet", times("TR", (41.01, 28.95), (2026, 12, 18), ahead(3)), "06:44 13:05 15:24 17:44 19:11", 1);
        close("MUIS", times("SG", (1.29, 103.85), (2024, 1, 1), ahead(8)), "05:44 13:10 16:34 19:10 20:25", 1);
    }

    /// Times from AlAdhan, a widely used calculator.
    #[test]
    fn agrees_with_another_calculator() {
        let spring = (2027, 3, 21);
        close("Makkah", times("SA", (21.43, 39.83), spring, ahead(3)), "05:08 12:28 15:52 18:32 20:02", 1);
        close("Makkah", times("SA", (21.43, 39.83), (2026, 12, 24), ahead(3)), "05:34 12:20 15:24 17:45 19:15", 1);
        close("Cairo", times("EG", (30.06, 31.25), spring, ahead(2)), "04:31 12:02 15:29 18:07 19:24", 1);
        close("Karachi", times("PK", (24.86, 67.01), spring, ahead(5)), "05:20 12:39 17:01 18:43 19:59", 1);
        close("Karachi", times("PK", (24.86, 67.01), (2027, 6, 21), ahead(5)), "04:14 12:34 17:16 19:24 20:53", 1);
        close("New York", times("US", (40.71, -74.01), spring, ahead(-4)), "05:43 13:03 16:29 19:09 20:25", 1);
        close("New York", times("US", (40.71, -74.01), (2027, 6, 21), ahead(-4)), "03:45 12:58 16:58 20:31 22:11", 1);
        close("London", times("GB", (51.51, -0.13), (2026, 12, 24), ahead(0)), "06:01 12:00 13:39 15:55 17:53", 1);
        close("Oslo in June", times("NO", (59.91, 10.75), (2027, 6, 21), ahead(2)), "02:21 13:19 18:00 22:44 00:12", 2);
    }

    #[test]
    fn isha_is_later_in_a_saudi_ramadan() {
        let ramadan = Calendar { ramadan: |_| true, ..ahead(3) };
        close("Makkah", times("SA", (21.43, 39.83), (2027, 2, 8), ramadan), "05:38 12:35 15:49 18:15 20:15", 1);
    }

    #[test]
    fn no_times_where_the_sun_stays_up() {
        let mut prayers = Prayers::default();
        let day = date::day(2027, 6, 21);
        assert!(Sky { prayers: &prayers, calendar: ahead(2) }.times(day).is_none(), "no city yet");
        prayers.move_to(home("NO", 69.65, 18.96));
        let sky = Sky { prayers: &prayers, calendar: ahead(2) };
        assert!(sky.times(day).is_none());
        assert!(sky.times(date::day(2027, 3, 21)).is_some());
    }

    #[test]
    fn always_in_order() {
        for (lat, lon) in [(-6.2, 106.8), (60.2, 24.9), (-45.9, 170.5), (21.4, 39.8), (0.0, -179.0), (55.8, 49.1)] {
            let mut prayers = Prayers::default();
            prayers.move_to(home("XX", lat, lon));
            let near = Calendar { ahead: |_| 0, ramadan: |_| false };
            for day in 20_800..21_170 {
                let t = Sky { prayers: &prayers, calendar: near }.times(day).unwrap();
                assert!(t.is_sorted(), "{lat},{lon} on {}: {t:?}", date::name(day));
            }
        }
    }

    #[test]
    fn a_new_country_brings_its_schedule_but_a_new_city_does_not() {
        let mut p = Prayers::default();
        p.move_to(home("PK", 24.9, 67.0));
        assert_eq!((p.method, p.late_asr), (1, true));
        (p.method, p.late_asr) = (3, false);
        p.move_to(home("PK", 31.6, 74.3));
        assert_eq!((p.method, p.late_asr), (3, false), "their own choice stays");
        p.move_to(home("ID", -6.2, 106.8));
        assert_eq!((method_name(p.method), p.late_asr), ("Kemenag, Indonesia", false));
    }
}
