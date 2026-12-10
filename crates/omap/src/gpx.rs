//! The points of a GPX file's tracks (trkpt), and of its routes (rtept) if it has no
//! track: enough for the GPS app's files and most others. Not a full XML reader.
use alloc::string::String;
use alloc::vec::Vec;

fn attr(tag: &str, name: &str) -> Option<f64> {
    let mut rest = tag;
    while let Some(p) = rest.find(name) {
        let before = rest[..p].chars().last();
        let after = &rest[p + name.len()..];
        rest = after;
        if before.is_some_and(|c| c.is_ascii_alphanumeric()) {
            continue;
        }
        let after = after.trim_start();
        let Some(after) = after.strip_prefix('=') else { continue };
        let after = after.trim_start();
        let q = after.chars().next()?;
        if q != '"' && q != '\'' {
            return None;
        }
        let end = after[1..].find(q)?;
        return after[1..1 + end].trim().parse().ok();
    }
    None
}

fn points(text: &str, tag: &str) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let open = alloc::format!("<{}", tag);
    let mut rest = text;
    while let Some(p) = rest.find(&open) {
        rest = &rest[p + open.len()..];
        if !rest.starts_with([' ', '\t', '\n', '\r']) {
            continue;
        }
        let end = rest.find('>').unwrap_or(rest.len());
        if let (Some(lat), Some(lon)) = (attr(&rest[..end], "lat"), attr(&rest[..end], "lon")) {
            if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
                out.push((lat, lon));
            }
        }
        rest = &rest[end..];
    }
    out
}

/// The track's points (degrees), and its name if it has one.
pub fn parse(text: &str) -> (Vec<(f64, f64)>, Option<String>) {
    let mut pts = points(text, "trkpt");
    if pts.is_empty() {
        pts = points(text, "rtept");
    }
    let name = text.find("<name>").and_then(|p| {
        let r = &text[p + 6..];
        r.find("</name>").map(|e| String::from(r[..e].trim()))
    });
    (pts, name.filter(|n| !n.is_empty()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn tracks() {
        let t = r#"<?xml version="1.0"?><gpx><trk><name>Walk</name><trkseg>
<trkpt lat="51.75" lon="-1.25"><ele>60</ele></trkpt>
<trkpt lon='-1.24' lat='51.76'/>
<trkpt lat="bad" lon="1"/><trkptx lat="1" lon="1"/>
</trkseg></trk></gpx>"#;
        let (p, n) = super::parse(t);
        assert_eq!(p, [(51.75, -1.25), (51.76, -1.24)]);
        assert_eq!(n.as_deref(), Some("Walk"));
        let (p, n) = super::parse(r#"<gpx><rte><rtept lat="1.5" lon="2.5"/></rte></gpx>"#);
        assert_eq!((p, n), (alloc::vec![(1.5, 2.5)], None));
    }
}
