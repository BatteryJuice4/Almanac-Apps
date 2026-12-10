//! Feed dates to seconds since 1970 (UTC): RFC 822 (RSS: "Wed, 09 Dec 2026 10:00:00 +0000")
//! and ISO 8601 / RFC 3339 (Atom: "2026-12-09T10:00:00Z").

/// Days since 1970-01-01 of a date (proleptic Gregorian; Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The date (year, month, day) of a day since 1970-01-01.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

/// "Dec 9", or "Dec 9 2025" when the year is not `this_year`.
pub fn short(t: i64, this_year: i64) -> alloc::string::String {
    const NAMES: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (y, m, d) = civil_from_days(t.div_euclid(86400));
    if y == this_year {
        alloc::format!("{} {}", NAMES[m as usize - 1], d)
    } else {
        alloc::format!("{} {} {}", NAMES[m as usize - 1], d, y)
    }
}

fn num(s: &str) -> Option<i64> {
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn epoch(y: i64, mo: u32, d: u32, h: i64, mi: i64, s: i64, offset_min: i64) -> Option<i64> {
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 24 || mi > 59 || s > 60 {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + s - offset_min * 60)
}

/// "+0100", "-05:00", "Z", "GMT", "EST"...: minutes east of UTC.
fn zone(z: &str) -> Option<i64> {
    let z = z.trim();
    let named = match z.to_ascii_uppercase().as_str() {
        "" | "Z" | "UT" | "UTC" | "GMT" => Some(0),
        "EST" => Some(-300),
        "EDT" => Some(-240),
        "CST" => Some(-360),
        "CDT" => Some(-300),
        "MST" => Some(-420),
        "MDT" => Some(-360),
        "PST" => Some(-480),
        "PDT" => Some(-420),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    let (sign, rest) = match z.as_bytes().first()? {
        b'+' => (1, &z[1..]),
        b'-' => (-1, &z[1..]),
        _ => return None,
    };
    let digits: alloc::string::String = rest.chars().filter(|c| *c != ':').collect();
    if digits.len() != 4 {
        return None;
    }
    Some(sign * (num(&digits[..2])? * 60 + num(&digits[2..])?))
}

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// An RFC 822 date, the day's name optional, two-digit years read as 19xx/20xx.
pub fn rfc822(s: &str) -> Option<i64> {
    let s = s.trim();
    let s = s.split_once(',').map_or(s, |p| p.1).trim();
    let mut it = s.split_whitespace();
    let d = num(it.next()?)? as u32;
    let mon = it.next()?.to_ascii_lowercase();
    let mo = MONTHS.iter().position(|m| mon.starts_with(m))? as u32 + 1;
    let mut y = num(it.next()?)?;
    if y < 100 {
        y += if y < 70 { 2000 } else { 1900 };
    }
    let (mut h, mut mi, mut sec) = (0, 0, 0);
    if let Some(t) = it.next() {
        let mut p = t.split(':');
        h = num(p.next()?)?;
        mi = num(p.next().unwrap_or("0"))?;
        sec = num(p.next().unwrap_or("0"))?;
    }
    let off = zone(it.next().unwrap_or("GMT")).unwrap_or(0);
    epoch(y, mo, d, h, mi, sec, off)
}

/// An ISO 8601 date and time ("2026-12-09", "2026-12-09T10:00:00.5+01:00").
pub fn iso8601(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 10 {
        return None;
    }
    let y = num(&s[..4])?;
    let mo = num(s.get(5..7)?)? as u32;
    let d = num(s.get(8..10)?)? as u32;
    let rest = &s[10..];
    if rest.is_empty() {
        return epoch(y, mo, d, 0, 0, 0, 0);
    }
    let rest = rest.strip_prefix(['T', 't', ' '])?;
    let h = num(rest.get(..2)?)?;
    let mi = num(rest.get(3..5)?)?;
    let mut tail = rest.get(5..)?;
    let mut sec = 0;
    if let Some(t) = tail.strip_prefix(':') {
        sec = num(t.get(..2)?)?;
        tail = &t[2..];
        if let Some(f) = tail.strip_prefix(['.', ',']) {
            tail = f.trim_start_matches(|c: char| c.is_ascii_digit());
        }
    }
    epoch(y, mo, d, h, mi, sec, zone(tail)?)
}

/// Either kind.
pub fn parse(s: &str) -> Option<i64> {
    iso8601(s).or_else(|| rfc822(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11017);
        for d in [-1000, 0, 11016, 11017, 20796, 60000] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(short(1796810400, 2026), "Dec 9");
        assert_eq!(short(1796810400, 2027), "Dec 9 2026");
        assert_eq!(iso8601("2026-12-09T10:00:00Z"), Some(1796810400));
        assert_eq!(iso8601("2026-12-09T11:00:00+01:00"), Some(1796810400));
        assert_eq!(iso8601("2026-12-09T05:00:00.123-05:00"), Some(1796810400));
        assert_eq!(iso8601("2026-12-09"), Some(1796774400));
        assert_eq!(rfc822("Wed, 09 Dec 2026 10:00:00 +0000"), Some(1796810400));
        assert_eq!(rfc822("9 Dec 2026 05:00:00 EST"), Some(1796810400));
        assert_eq!(rfc822("Wed, 09 Dec 26 10:00 GMT"), Some(1796810400));
        assert_eq!(parse("Wed, 09 Dec 2026 10:00:00 GMT"), Some(1796810400));
        assert_eq!(parse("yesterday"), None);
        assert_eq!(iso8601("2026-13-09T10:00:00Z"), None);
    }
}
