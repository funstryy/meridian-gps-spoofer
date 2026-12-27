use crate::geo::Coordinate;

/// Parses GPX 1.0 / 1.1 XML (`<trkpt>`, `<rtept>`, `<wpt>`) into a route name and list of coordinates.
pub fn parse_gpx(xml: &str) -> Result<(String, Vec<Coordinate>), String> {
    let name = extract_tag_text(xml, "name").unwrap_or_else(|| "Imported GPX Route".to_string());
    let mut points = Vec::new();

    for tag in ["trkpt", "rtept", "wpt"] {
        let mut search = xml;
        let open_needle = format!("<{tag}");
        while let Some(idx) = search.find(&open_needle) {
            let after = &search[idx + open_needle.len()..];
            let Some(gt_idx) = after.find('>') else {
                break;
            };
            let attrs = &after[..gt_idx];
            if let (Some(lat), Some(lng)) = (
                extract_attr_f64(attrs, "lat"),
                extract_attr_f64(attrs, "lon"),
            ) {
                // Check for optional <ele>...</ele> before closing tag
                let rest = &after[gt_idx + 1..];
                let close_needle = format!("</{tag}>");
                let alt = if !attrs.ends_with('/') {
                    if let Some(end_idx) = rest.find(&close_needle) {
                        extract_tag_text(&rest[..end_idx], "ele")
                            .and_then(|s| s.trim().parse::<f64>().ok())
                            .unwrap_or(12.0)
                    } else {
                        12.0
                    }
                } else {
                    12.0
                };
                points.push(Coordinate::with_alt(lat, lng, alt));
            }
            search = &after[gt_idx + 1..];
        }
        if !points.is_empty() {
            break;
        }
    }

    if points.is_empty() {
        return Err("No valid GPX trackpoints (<trkpt>), routepoints (<rtept>), or waypoints (<wpt>) found".to_string());
    }
    Ok((name, points))
}

/// Exports a list of coordinates to a standards-compliant GPX 1.1 XML document.
pub fn export_gpx(name: &str, points: &[Coordinate]) -> String {
    let escaped = escape_xml(name);
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<gpx version=\"1.1\" creator=\"Meridian GPS Studio\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n");
    out.push_str(&format!("  <metadata><name>{escaped}</name></metadata>\n"));
    out.push_str("  <trk>\n");
    out.push_str(&format!("    <name>{escaped}</name>\n"));
    out.push_str("    <trkseg>\n");
    for pt in points {
        out.push_str(&format!(
            "      <trkpt lat=\"{:.6}\" lon=\"{:.6}\"><ele>{:.1}</ele></trkpt>\n",
            pt.lat, pt.lng, pt.alt
        ));
    }
    out.push_str("    </trkseg>\n");
    out.push_str("  </trk>\n");
    out.push_str("</gpx>\n");
    out
}

fn extract_attr_f64(attrs: &str, key: &str) -> Option<f64> {
    let patterns = [format!("{key}=\""), format!("{key}='")];
    for pat in patterns {
        if let Some(pos) = attrs.find(&pat) {
            let quote = pat.chars().last().unwrap();
            let rest = &attrs[pos + pat.len()..];
            if let Some(end) = rest.find(quote) {
                return rest[..end].trim().parse::<f64>().ok();
            }
        }
    }
    None
}

fn extract_tag_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].trim().to_string())
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpx_roundtrip() {
        let pts = vec![
            Coordinate::with_alt(35.6595, 139.7004, 15.0),
            Coordinate::with_alt(35.6612, 139.7031, 18.5),
            Coordinate::with_alt(35.6640, 139.7060, 21.0),
        ];
        let xml = export_gpx("Shibuya Loop", &pts);
        let (name, parsed) = parse_gpx(&xml).expect("valid gpx");
        assert_eq!(name, "Shibuya Loop");
        assert_eq!(parsed.len(), 3);
        assert!((parsed[0].lat - 35.6595).abs() < 1e-5);
        assert!((parsed[2].alt - 21.0).abs() < 0.2);
    }
}
