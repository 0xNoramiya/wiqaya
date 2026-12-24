//! Cities to work out prayer times for. From GeoNames, CC BY 4.0.

use crate::prayer::Home;

const CITIES: &str = include_str!("../../assets/cities.txt");

/// Up to `most` cities, the biggest first. An empty query gives those of `code`'s country.
/// `london, ca` looks in Canada only.
pub fn find(query: &str, code: &str, most: usize) -> Vec<Home> {
    let (countries, cities) = CITIES.split_once("\n\n").unwrap_or_default();
    let country = |code: &str| countries.lines().find_map(|l| l.strip_prefix(code)?.strip_prefix('=')).unwrap_or("");
    let (name, land) = query.split_once(',').unwrap_or((query, ""));
    let (name, land) = (fold(name), fold(land));

    let (mut starting, mut inside) = (Vec::new(), Vec::new());
    for line in cities.lines() {
        let mut parts = line.split('|');
        let mut next = || parts.next().unwrap_or("");
        let (city, plain, of, lat, lon) = (next(), next(), next(), next(), next());
        if name.is_empty() && land.is_empty() && of != code {
            continue;
        }
        if !land.is_empty() && fold(of) != land && !fold(country(of)).starts_with(&land) {
            continue;
        }
        let (a, b) = (fold(city), fold(plain));
        let list = if a.starts_with(&name) || b.starts_with(&name) {
            &mut starting
        } else if a.contains(&format!(" {name}")) || b.contains(&format!(" {name}")) {
            &mut inside
        } else {
            continue;
        };
        if list.len() < most {
            let degrees = |s: &str| s.parse::<f64>().unwrap_or(0.0) / 100.0;
            list.push(Home {
                city: city.into(),
                country: country(of).into(),
                code: of.into(),
                lat: degrees(lat),
                lon: degrees(lon),
            });
        }
        if starting.len() == most {
            break;
        }
    }
    starting.extend(inside);
    starting.truncate(most);
    starting
}

/// The biggest cities of a country where a clock `ahead` minutes ahead of UTC could be right.
/// None for a PC that was set up for another country than the one it is in.
pub fn near(code: &str, ahead: i64, most: usize) -> Vec<Home> {
    let mut cities = find("", code, usize::MAX);
    // The sun is an hour later every 15 degrees. Some countries are up to 3 hours off.
    cities.retain(|c| ((c.lon * 4.0 - ahead as f64 + 720.0).rem_euclid(1_440.0) - 720.0).abs() <= 180.0);
    cities.truncate(most);
    cities
}

/// So that `new-york`, `New York` and `NEW  YORK` are the same.
fn fold(text: &str) -> String {
    let words = text.to_lowercase().replace(['\'', '’', '`'], "").replace('-', " ");
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(query: &str) -> Vec<String> {
        find(query, "ID", 5).into_iter().map(|h| format!("{}, {}", h.city, h.code)).collect()
    }

    #[test]
    fn finds_cities() {
        assert_eq!(names("")[0], "Jakarta, ID");
        assert!(names("").iter().all(|n| n.ends_with("ID")));
        assert_eq!(names("london")[0], "London, GB");
        assert_eq!(names("London, canada")[0], "London, CA");
        assert_eq!(names("new-YORK")[0], "New York City, US");
        assert_eq!(names("makk")[0], "Makkah, SA");
        assert_eq!(names("lumpur"), ["Kuala Lumpur, MY"]);
        assert!(names("xyzzy").is_empty());
        let first = |code, hours: f64| near(code, (hours * 60.0) as i64, 9).first().map(|h| h.city.clone());
        assert_eq!(first("ID", 7.0).as_deref(), Some("Jakarta"));
        assert_eq!(first("US", -5.0).as_deref(), Some("New York City"));
        assert_eq!(first("US", -8.0).as_deref(), Some("Los Angeles"));
        assert_eq!(first("US", 8.0), None);
        assert!(first("ES", 2.0).is_some() && first("CN", 8.0).is_some() && first("NZ", 13.0).is_some());
        let jakarta = &find("jakarta", "", 1)[0];
        assert_eq!((jakarta.country.as_str(), jakarta.lat, jakarta.lon), ("Indonesia", -6.21, 106.85));
    }

    #[test]
    fn plain_letters_are_enough() {
        for (typed, want) in [("sao paulo", "BR"), ("istanbul", "TR"), ("malmo", "SE")] {
            assert_eq!(find(typed, "", 1)[0].code, want, "{typed}");
        }
    }

    #[test]
    fn every_line_is_a_real_place() {
        let (countries, cities) = CITIES.split_once("\n\n").unwrap();
        assert!(cities.lines().count() > 10_000);
        for line in cities.lines() {
            let p: Vec<_> = line.split('|').collect();
            assert_eq!(p.len(), 5, "{line}");
            let (lat, lon): (i32, i32) = (p[3].parse().unwrap(), p[4].parse().unwrap());
            assert!(lat.abs() < 9_000 && lon.abs() <= 18_000 && !p[0].is_empty(), "{line}");
            assert!(countries.contains(&format!("{}=", p[2])), "{line}");
        }
    }
}
