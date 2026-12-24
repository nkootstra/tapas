use crate::filters::{is_newline, is_space, starts_with_any};

/// Removes connection and TLS notes, byte counts and certificates from a verbose
/// trace. Headers and every other `*` line, errors among them, stay.
pub(super) fn compact_curl_trace(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut in_certificate = false;

    for raw in input.split(is_newline) {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw);
        if find_subslice(line, b"-----BEGIN CERTIFICATE-----").is_some() {
            in_certificate = true;
        }
        if in_certificate {
            in_certificate = find_subslice(line, b"-----END CERTIFICATE-----").is_none();
            continue;
        }
        if !(line.is_empty()
            || matches!(line, b"*" | b"> " | b">" | b"< " | b"<")
            || line.starts_with(b"{ [")
            || line.starts_with(b"} [")
            || is_connection_noise(line))
        {
            append_line(&mut output, line);
        }
    }
    output
}

fn is_curl_request_line(line: &[u8]) -> bool {
    let Some(after) = line.strip_prefix(b"> ") else {
        return false;
    };
    let Some(space) = after.iter().position(|byte| *byte == b' ') else {
        return false;
    };
    space > 0 && after[..space].iter().all(u8::is_ascii_uppercase)
}

fn is_connection_noise(line: &[u8]) -> bool {
    starts_with_any(
        line,
        &[
            b"*   Trying ".as_slice(),
            b"* Trying ",
            b"* Connected to ",
            b"* Connection #",
            b"* Closing connection",
            b"* closing connection #",
            b"* shutting down connection #",
            b"* Re-using existing ",
            b"* Host ",
            b"* IPv4:",
            b"* IPv6:",
            b"* Request completely sent off",
            b"* upload completely sent off",
            b"* HTTP 1.0, assume close after body",
            b"* Mark bundle ",
            b"* TLSv",
            b"* (304) ",
            b"* SSL connection using ",
            b"* SSL certificate verify ok",
            b"*  SSL certificate verify ok",
            b"*   SSL certificate verify ok",
            b"* successfully set certificate verify locations",
            b"* ALPN",
            b"* Using HTTP",
            b"* using HTTP",
            b"* [HTTP/",
            b"* Server certificate:",
            b"*  subject:",
            b"*   subject:",
            b"*  issuer:",
            b"*   issuer:",
            b"*  start date:",
            b"*   start date:",
            b"*  expire date:",
            b"*   expire date:",
            b"*  common name:",
            b"*   common name:",
            b"*  subjectAltName:",
            b"*   subjectAltName:",
            b"*   using ",
            b"*   Certificate level ",
            b"* Server auth using ",
            b"* schannel: encrypted data",
            b"* schannel: decrypted data",
            b"* CAfile:",
            b"*  CAfile:",
            b"* CApath:",
            b"*  CApath:",
        ],
    )
}

/// Summarizes one request with a 2xx response on one line. Another status keeps
/// its response headers below that line. Redirects, several requests and interim
/// responses get the trace instead.
pub(super) fn compact_curl(trace: &[u8]) -> Vec<u8> {
    let mut method = b"".as_slice();
    let mut path = b"".as_slice();
    let mut host = b"".as_slice();
    let mut status = b"".as_slice();
    let mut content_type = b"".as_slice();
    let mut content_length = b"".as_slice();
    let mut request_count = 0usize;
    let mut status_count = 0usize;
    let mut redirected = false;
    for raw in trace.split(is_newline) {
        let line = raw.trim_ascii();
        if let Some(request) = line.strip_prefix(b"> ") {
            let fields = request.trim_ascii().split(is_space).collect::<Vec<_>>();
            if fields.len() >= 3
                && fields[0].iter().all(u8::is_ascii_uppercase)
                && fields[2].starts_with(b"HTTP/")
            {
                request_count += 1;
                method = fields[0];
                path = fields[1];
            }
        }
        if host.is_empty()
            && let Some(value) = strip_prefix_ignore_ascii_case(line, b"> Host:")
        {
            host = value.trim_ascii();
        }
        if line.starts_with(b"< HTTP/") {
            status_count += 1;
            status = line[2..].trim_ascii();
        }
        redirected |= strip_prefix_ignore_ascii_case(line, b"< location:").is_some();
        if content_type.is_empty()
            && let Some(value) = strip_prefix_ignore_ascii_case(line, b"< content-type:")
        {
            content_type = value
                .trim_ascii()
                .split(|byte| *byte == b';')
                .next()
                .unwrap_or_default();
        }
        if content_length.is_empty()
            && let Some(value) = strip_prefix_ignore_ascii_case(line, b"< content-length:")
        {
            content_length = value.trim_ascii();
        }
    }
    if request_count != 1 || status_count != 1 || redirected {
        return compact_curl_trace(trace);
    }
    let success = status
        .split(is_space)
        .nth(1)
        .is_some_and(|code| code.starts_with(b"2"));

    let mut output = b"curl ".to_vec();
    output.extend_from_slice(method);
    output.push(b' ');
    output.extend_from_slice(host);
    if !path.is_empty() {
        if !host.is_empty() && !path.starts_with(b"/") {
            output.push(b' ');
        }
        output.extend_from_slice(path);
    }
    output.extend_from_slice(b" -> ");
    output.extend_from_slice(status);
    if success {
        if !content_type.is_empty() {
            output.push(b' ');
            output.extend_from_slice(content_type);
        }
        if !content_length.is_empty() {
            output.extend_from_slice(b" len=");
            output.extend_from_slice(content_length);
        }
    }
    output.push(b'\n');
    for raw in trace.split(is_newline) {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw);
        let header =
            !success && line.starts_with(b"< ") && !line.starts_with(b"< HTTP/") && line.len() > 2;
        let note = line.starts_with(b"*") && line != b"*" && !is_connection_noise(line);
        if header || note {
            append_line(&mut output, line);
        }
    }
    output
}

pub(super) fn is_single_verbose_invocation(argv: &[&[u8]]) -> bool {
    crate::invocation_policy::curl_verbosity(&argv[1..]) == 1
}

pub(super) fn matches_classic_verbose_trace(input: &[u8]) -> bool {
    if input.is_empty() || std::str::from_utf8(input).is_err() {
        return false;
    }
    let mut requests = 0usize;
    let mut statuses = 0usize;
    for raw in input.split(is_newline) {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw);
        if line.is_empty() {
            continue;
        }
        match line[0] {
            b'*' => {}
            b'>' => requests += usize::from(is_curl_request_line(line)),
            b'<' => statuses += usize::from(line.starts_with(b"< HTTP/")),
            b'{' | b'}' if line.starts_with(b"{ [") || line.starts_with(b"} [") => {}
            _ => return false,
        }
    }
    requests > 0 && statuses > 0 && statuses >= requests
}
use super::table::strip_prefix_ignore_ascii_case;
use super::{append_line, find_subslice};
