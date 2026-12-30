//! Percent-encoding for URL query values (RFC 3986 unreserved set kept as-is).

/// Percent-encode `text` for use as a single query-string value.
///
/// Everything except `A-Z a-z 0-9 - . _ ~` is encoded as UTF-8 bytes (`%XX`).
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char);
            }
            other => {
                out.push('%');
                out.push(hex_digit(other >> 4));
                out.push(hex_digit(other & 0x0f));
            }
        }
    }
    out
}

fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        _ => (b'A' + (nibble - 10)) as char,
    }
}

/// Encode a data.go.kr service key for the `serviceKey=` query parameter.
///
/// The portal issues two flavours of the same key: a *decoding* key (plain
/// alphanumerics plus `+` and `/` from base64) and an *encoding* key (already
/// percent-encoded, containing `%`). Sending the decoding key un-encoded breaks
/// because `+` is read as a space, and double-encoding the encoding key breaks
/// too. This helper accepts either: a value that already contains `%` is passed
/// through untouched, anything else is percent-encoded.
pub fn service_key(key: &str) -> String {
    if key.contains('%') {
        key.to_string()
    } else {
        encode(key)
    }
}

/// Build `base?k=v&k=v...` from already-encoded pairs.
pub fn with_query(base: &str, pairs: &[(&str, &str)]) -> String {
    let mut out = String::from(base);
    for (i, (k, v)) in pairs.iter().enumerate() {
        out.push(if i == 0 { '?' } else { '&' });
        out.push_str(k);
        out.push('=');
        out.push_str(v);
    }
    out
}

/// Strip the query string (and any userinfo) so a URL is safe to show in errors.
///
/// API keys travel in query strings (V-World, data.go.kr) and must never end
/// up in a report, log line or error message.
pub fn redact_url(url: &str) -> String {
    let no_fragment = url.split('#').next().unwrap_or(url);
    let no_query = no_fragment.split('?').next().unwrap_or(no_fragment);
    match no_query.split_once("://") {
        Some((scheme, rest)) => {
            let host_and_path = match rest.split_once('@') {
                Some((_, after)) => after,
                None => rest,
            };
            format!("{scheme}://{host_and_path}")
        }
        None => no_query.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_korean_and_reserved() {
        assert_eq!(
            encode("서울 강서구"),
            "%EC%84%9C%EC%9A%B8%20%EA%B0%95%EC%84%9C%EA%B5%AC"
        );
        assert_eq!(encode("a-b._~"), "a-b._~");
        assert_eq!(encode("A/B+C=D"), "A%2FB%2BC%3DD");
    }

    #[test]
    fn service_key_passes_through_encoded_and_encodes_decoding() {
        assert_eq!(service_key("abc%2Bdef%3D"), "abc%2Bdef%3D");
        assert_eq!(service_key("abc+def/ghi=="), "abc%2Bdef%2Fghi%3D%3D");
    }

    #[test]
    fn with_query_joins_pairs() {
        let url = with_query("https://example.test/api", &[("a", "1"), ("b", "x%20y")]);
        assert_eq!(url, "https://example.test/api?a=1&b=x%20y");
        assert_eq!(
            with_query("https://example.test/api", &[]),
            "https://example.test/api"
        );
    }

    #[test]
    fn redacts_query_and_userinfo() {
        assert_eq!(
            redact_url("https://api.vworld.kr/req/address?service=address&key=SECRET123"),
            "https://api.vworld.kr/req/address"
        );
        assert_eq!(
            redact_url("https://user:pass@apis.data.go.kr/1613000/X/getX?serviceKey=SECRET#frag"),
            "https://apis.data.go.kr/1613000/X/getX"
        );
        assert_eq!(
            redact_url("https://example.test/plain"),
            "https://example.test/plain"
        );
    }
}
