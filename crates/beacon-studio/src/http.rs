//! Minimal, bounded HTTP/1.1 request parsing and response writing.
//!
//! Only the features the Studio needs are implemented: one request per
//! connection, `GET` and `POST`, fixed `Content-Length` bodies, and no chunked
//! transfer encoding. Every buffer and header count is capped.

use beacon_core::limits::{MAX_HTTP_BODY_BYTES, MAX_HTTP_HEADER_BYTES};
use std::collections::BTreeMap;
use std::io::{Read, Write};

/// Parsed request.
#[derive(Clone, Debug)]
pub struct Request {
    /// Upper-case method, currently `GET` or `POST`.
    pub method: String,
    /// Origin-form path without the query.
    pub path: String,
    /// Percent-decoded query parameters.
    pub query: BTreeMap<String, String>,
    /// Lower-case header names.
    pub headers: BTreeMap<String, String>,
    /// Raw body.
    pub body: Vec<u8>,
}

impl Request {
    /// First query value by key.
    pub fn query_get(&self, key: &str) -> Option<&str> {
        self.query.get(key).map(String::as_str)
    }

    /// First header value by lower-case name.
    pub fn header(&self, key: &str) -> Option<&str> {
        self.headers.get(key).map(String::as_str)
    }
}

/// A request parsing failure with an HTTP status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HttpError {
    /// Status code to return.
    pub status: u16,
    /// Short static reason.
    pub message: &'static str,
}

impl HttpError {
    fn new(status: u16, message: &'static str) -> Self {
        Self { status, message }
    }
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.status, self.message)
    }
}

impl std::error::Error for HttpError {}

/// Read one request from a stream. Enforces header, body, method, header-count
/// and path limits; malformed input returns an error rather than panicking.
pub fn read_request<R: Read>(reader: &mut R) -> Result<Request, HttpError> {
    let mut buffer = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    let header_end = loop {
        if let Some(end) = find_header_end(&buffer) {
            break end;
        }
        if buffer.len() > MAX_HTTP_HEADER_BYTES {
            return Err(HttpError::new(431, "request headers too large"));
        }
        let read = reader
            .read(&mut chunk)
            .map_err(|_| HttpError::new(400, "cannot read request"))?;
        if read == 0 {
            return Err(HttpError::new(400, "incomplete request"));
        }
        buffer.extend_from_slice(&chunk[..read]);
    };
    if header_end > MAX_HTTP_HEADER_BYTES {
        return Err(HttpError::new(431, "request headers too large"));
    }
    let head = std::str::from_utf8(&buffer[..header_end])
        .map_err(|_| HttpError::new(400, "request headers are not utf-8"))?;
    let mut lines = head.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| HttpError::new(400, "missing request line"))?;
    let mut parts = request_line.split(' ');
    let method = parts
        .next()
        .ok_or_else(|| HttpError::new(400, "missing method"))?;
    let target = parts
        .next()
        .ok_or_else(|| HttpError::new(400, "missing request target"))?;
    let version = parts
        .next()
        .ok_or_else(|| HttpError::new(400, "missing protocol version"))?;
    if parts.next().is_some() {
        return Err(HttpError::new(400, "malformed request line"));
    }
    let method = match method {
        "GET" => "GET",
        "POST" => "POST",
        _ => return Err(HttpError::new(405, "method not allowed")),
    };
    if !version.starts_with("HTTP/1.") {
        return Err(HttpError::new(505, "unsupported protocol version"));
    }
    if target.len() > 2048 || !target.starts_with('/') {
        return Err(HttpError::new(400, "invalid request target"));
    }
    if target.chars().any(|c| c.is_control()) {
        return Err(HttpError::new(
            400,
            "request target contains control characters",
        ));
    }
    let (raw_path, raw_query) = match target.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (target, None),
    };
    let path = if raw_path.is_empty() { "/" } else { raw_path };
    if path.len() > 2048 {
        return Err(HttpError::new(414, "path too long"));
    }
    let query = match raw_query {
        Some(query) => parse_query(query)?,
        None => BTreeMap::new(),
    };
    let mut headers = BTreeMap::new();
    let mut content_length: usize = 0;
    let mut header_count = 0usize;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        header_count += 1;
        if header_count > 64 {
            return Err(HttpError::new(431, "too many headers"));
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| HttpError::new(400, "malformed header"))?;
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(HttpError::new(400, "invalid header name"));
        }
        let value = value.trim();
        if value.len() > 4096 || value.chars().any(|c| c.is_control()) {
            return Err(HttpError::new(400, "invalid header value"));
        }
        if name == "transfer-encoding" && !value.eq_ignore_ascii_case("identity") {
            return Err(HttpError::new(400, "transfer encoding is not supported"));
        }
        if name == "content-length" {
            let parsed = value
                .parse::<usize>()
                .map_err(|_| HttpError::new(400, "invalid content length"))?;
            if parsed > MAX_HTTP_BODY_BYTES {
                return Err(HttpError::new(413, "request body too large"));
            }
            content_length = parsed;
        }
        headers.insert(name, value.to_string());
    }
    if method == "POST" && !headers.contains_key("content-length") {
        return Err(HttpError::new(411, "content length required"));
    }
    let body_start = header_end + 4;
    let mut body = Vec::with_capacity(content_length);
    let available = buffer.len().saturating_sub(body_start).min(content_length);
    body.extend_from_slice(&buffer[body_start..body_start + available]);
    while body.len() < content_length {
        let remaining = content_length - body.len();
        let size = remaining.min(chunk.len());
        let read = reader
            .read(&mut chunk[..size])
            .map_err(|_| HttpError::new(400, "cannot read body"))?;
        if read == 0 {
            return Err(HttpError::new(400, "incomplete body"));
        }
        body.extend_from_slice(&chunk[..read]);
    }
    Ok(Request {
        method: method.to_string(),
        path: path.to_string(),
        query,
        headers,
        body,
    })
}

fn find_header_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

fn parse_query(raw: &str) -> Result<BTreeMap<String, String>, HttpError> {
    let mut map = BTreeMap::new();
    if raw.is_empty() {
        return Ok(map);
    }
    let pairs: Vec<&str> = raw.split('&').collect();
    if pairs.len() > 32 {
        return Err(HttpError::new(400, "too many query parameters"));
    }
    for pair in pairs {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = percent_decode(key)?;
        let value = percent_decode(value)?;
        if key.len() > 256 || value.len() > 2048 {
            return Err(HttpError::new(400, "query parameter too large"));
        }
        map.insert(key, value);
    }
    Ok(map)
}

/// Percent-decode a query component, treating `+` as a space.
pub fn percent_decode(raw: &str) -> Result<String, HttpError> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' => {
                if index + 2 >= bytes.len() {
                    return Err(HttpError::new(400, "truncated percent escape"));
                }
                let high = hex(bytes[index + 1])
                    .ok_or_else(|| HttpError::new(400, "invalid percent escape"))?;
                let low = hex(bytes[index + 2])
                    .ok_or_else(|| HttpError::new(400, "invalid percent escape"))?;
                out.push(high << 4 | low);
                index += 3;
            }
            byte if byte < 0x20 => {
                return Err(HttpError::new(400, "control character in query"));
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| HttpError::new(400, "query is not utf-8"))
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// A response ready to write.
#[derive(Clone, Debug)]
pub struct Response {
    /// HTTP status.
    pub status: u16,
    /// Content type.
    pub content_type: &'static str,
    /// Extra headers.
    pub headers: Vec<(&'static str, String)>,
    /// Response body.
    pub body: Vec<u8>,
}

impl Response {
    /// Build a response from a static content type and owned body.
    pub fn new(status: u16, content_type: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            content_type,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    /// Add a header.
    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }
}

/// Write a complete HTTP/1.1 response with conservative security headers.
pub fn write_response<W: Write>(writer: &mut W, response: &Response) -> std::io::Result<()> {
    let mut head = String::with_capacity(256);
    head.push_str("HTTP/1.1 ");
    head.push_str(&response.status.to_string());
    head.push(' ');
    head.push_str(reason(response.status));
    head.push_str("\r\n");
    head.push_str("Content-Type: ");
    head.push_str(response.content_type);
    head.push_str("\r\n");
    head.push_str("Content-Length: ");
    head.push_str(&response.body.len().to_string());
    head.push_str("\r\n");
    head.push_str("Connection: close\r\n");
    head.push_str("Server: beacon\r\n");
    head.push_str("X-Content-Type-Options: nosniff\r\n");
    head.push_str("Referrer-Policy: no-referrer\r\n");
    head.push_str("X-Frame-Options: DENY\r\n");
    head.push_str("Cache-Control: no-store\r\n");
    for (name, value) in &response.headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    writer.write_all(head.as_bytes())?;
    writer.write_all(&response.body)?;
    writer.flush()
}

/// Reason phrase for a status code.
pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "Unknown",
    }
}

/// Constant-time comparison for fixed-size secret strings. Length differences
/// are visible, which is acceptable for a random 64-character token.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for index in 0..a.len() {
        diff |= a[index] ^ b[index];
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use beacon_core::rng::Rng;
    use std::io::Cursor;

    fn parse_raw(raw: &[u8]) -> Result<Request, HttpError> {
        read_request(&mut Cursor::new(raw))
    }

    #[test]
    fn parses_simple_get() {
        let request =
            parse_raw(b"GET /api/state?token=abc&x=1 HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/api/state");
        assert_eq!(request.query_get("token"), Some("abc"));
        assert_eq!(request.query_get("x"), Some("1"));
        assert_eq!(request.header("host"), Some("x"));
        assert!(request.body.is_empty());
    }

    #[test]
    fn parses_post_body_and_headers() {
        let raw = b"POST /api/command?token=t HTTP/1.1\r\nContent-Length: 7\r\nX-Test: yes\r\n\r\n{\"a\":1}";
        let request = parse_raw(raw).unwrap();
        assert_eq!(request.method, "POST");
        assert_eq!(request.body, b"{\"a\":1}");
        assert_eq!(request.header("x-test"), Some("yes"));
    }

    #[test]
    fn body_split_across_reads() {
        struct Slow<'a> {
            data: &'a [u8],
            step: usize,
        }
        impl Read for Slow<'_> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let n = self.data.len().min(self.step).min(buf.len());
                if n == 0 {
                    return Ok(0);
                }
                buf[..n].copy_from_slice(&self.data[..n]);
                self.data = &self.data[n..];
                Ok(n)
            }
        }
        let raw = b"POST /x HTTP/1.1\r\nContent-Length: 10\r\n\r\n0123456789";
        let mut slow = Slow { data: raw, step: 3 };
        let request = read_request(&mut slow).unwrap();
        assert_eq!(request.body, b"0123456789");
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("a%20b+c").unwrap(), "a b c");
        assert_eq!(percent_decode("%C3%A9").unwrap(), "é");
        assert!(percent_decode("%").is_err());
        assert!(percent_decode("%2").is_err());
        assert!(percent_decode("%GG").is_err());
        assert!(percent_decode("a%00b").is_ok());
        assert!(percent_decode("%FF").is_err());
    }

    #[test]
    fn rejects_malformed_requests() {
        let cases: &[&[u8]] = &[
            b"",
            b"GET\r\n\r\n",
            b"GET / HTTP/1.1\r\nBadHeader\r\n\r\n",
            b"PUT / HTTP/1.1\r\n\r\n",
            b"GET relative HTTP/1.1\r\n\r\n",
            b"POST / HTTP/1.1\r\nContent-Length: 3\r\n\r\nab",
            b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            b"GET / HTTP/2.0\r\n\r\n",
            b"GET / HTTP/1.1\r\nContent-Length: x\r\n\r\n",
        ];
        for raw in cases {
            assert!(parse_raw(raw).is_err(), "accepted {raw:?}");
        }
    }

    #[test]
    fn rejects_oversized_body() {
        let raw = format!(
            "POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            MAX_HTTP_BODY_BYTES + 1
        );
        assert_eq!(parse_raw(raw.as_bytes()).unwrap_err().status, 413);
    }

    #[test]
    fn rejects_oversized_headers() {
        let mut raw = b"GET / HTTP/1.1\r\n".to_vec();
        raw.extend_from_slice(&vec![b'a'; MAX_HTTP_HEADER_BYTES + 10]);
        assert!(parse_raw(&raw).is_err());
    }

    #[test]
    fn response_has_security_headers_and_length() {
        let mut out = Vec::new();
        write_response(
            &mut out,
            &Response::new(200, "text/plain", "hello".as_bytes().to_vec()).header("X-Custom", "1"),
        )
        .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("Content-Length: 5\r\n"));
        assert!(text.contains("X-Content-Type-Options: nosniff"));
        assert!(text.contains("X-Custom: 1"));
        assert!(text.ends_with("\r\n\r\nhello"));
    }

    #[test]
    fn reason_and_token_compare() {
        assert_eq!(reason(401), "Unauthorized");
        assert_eq!(reason(999), "Unknown");
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "ab"));
    }

    #[test]
    fn random_bytes_never_panic() {
        let mut rng = Rng::new(0x4854_5450);
        for _ in 0..2000 {
            let length = rng.below(300) as usize;
            let mut raw = vec![0u8; length];
            for byte in &mut raw {
                *byte = rng.below(256) as u8;
            }
            let _ = read_request(&mut Cursor::new(raw));
        }
    }

    #[test]
    fn header_limit_is_enforced() {
        let mut raw = String::from("GET / HTTP/1.1\r\n");
        for index in 0..70 {
            raw.push_str(&format!("X-{index}: v\r\n"));
        }
        raw.push_str("\r\n");
        assert_eq!(parse_raw(raw.as_bytes()).unwrap_err().status, 431);
    }

    #[test]
    fn query_count_is_limited() {
        let mut raw = String::from("GET /?");
        for index in 0..40 {
            if index > 0 {
                raw.push('&');
            }
            raw.push_str(&format!("k{index}=v"));
        }
        raw.push_str(" HTTP/1.1\r\n\r\n");
        assert_eq!(parse_raw(raw.as_bytes()).unwrap_err().status, 400);
    }
}
