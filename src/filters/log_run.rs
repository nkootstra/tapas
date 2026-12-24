use super::memchr;

/// A run of equal log lines that follow each other. Finished and followed logs both
/// use it, so they read the same.
///
/// The first line of a day keeps its date and time zone. Later ones keep the time:
///
/// ```text
/// 2026-12-24T10:00:01Z INFO started
/// 10:00:05 WARN retrying ×3 until 13:59:59
/// ```
#[derive(Default)]
pub(crate) struct LogRun {
    compose: bool,
    service: Vec<u8>,
    text: Vec<u8>,
    first: Stamp,
    last: Stamp,
    repeats: usize,
    /// The day and time zone that were printed last.
    shown: Option<([u8; 10], Vec<u8>)>,
}

#[derive(Clone, Default, PartialEq)]
struct Stamp {
    /// `2026-12-24T10:00:01`, empty for a line without a time.
    seconds: Vec<u8>,
    zone: Vec<u8>,
}

impl LogRun {
    pub(crate) fn new(compose: bool) -> Self {
        Self {
            compose,
            ..Self::default()
        }
    }

    /// Adds `line` to the run. Any other line first ends the run into `output`.
    /// Returns whether the line joined the run.
    pub(crate) fn push(&mut self, line: &[u8], output: &mut Vec<u8>) -> bool {
        let (service, line) = self
            .compose
            .then(|| split_service(line))
            .flatten()
            .map_or((&b""[..], line), |(service, payload)| (service, payload));
        let (stamp, text) = split_stamp(line);
        if self.repeats > 0 && self.service == service && self.text == text {
            self.repeats += 1;
            self.last = stamp;
            return true;
        }
        self.finish(output);
        self.service = service.to_vec();
        self.text = text.to_vec();
        self.first = stamp.clone();
        self.last = stamp;
        self.repeats = 1;
        false
    }

    pub(crate) fn finish(&mut self, output: &mut Vec<u8>) {
        if self.repeats == 0 {
            return;
        }
        if !self.service.is_empty() {
            output.extend_from_slice(&self.service);
            output.push(b'|');
            if !self.text.is_empty() {
                output.push(b' ');
            }
        }
        let first = std::mem::take(&mut self.first);
        if !first.seconds.is_empty() {
            self.write_stamp(&first, output);
            output.push(b' ');
        }
        output.extend_from_slice(&self.text);
        if self.repeats > 1 {
            output.extend_from_slice(" ×".as_bytes());
            output.extend_from_slice(self.repeats.to_string().as_bytes());
            let last = std::mem::take(&mut self.last);
            if !last.seconds.is_empty() && last != first {
                output.extend_from_slice(b" until ");
                self.write_stamp(&last, output);
            }
        }
        output.push(b'\n');
        self.repeats = 0;
    }

    fn write_stamp(&mut self, stamp: &Stamp, output: &mut Vec<u8>) {
        let (day, time) = stamp.seconds.split_at(10);
        if self
            .shown
            .as_ref()
            .is_some_and(|(shown, zone)| shown == day && *zone == stamp.zone)
        {
            output.extend_from_slice(&time[1..]);
            return;
        }
        output.extend_from_slice(&stamp.seconds);
        output.extend_from_slice(&stamp.zone);
        self.shown = day
            .try_into()
            .ok()
            .map(|day: [u8; 10]| (day, stamp.zone.clone()));
    }
}

/// `api-1  | text`
fn split_service(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let pipe = memchr(b'|', line)?;
    let service = line[..pipe].trim_ascii();
    let payload = &line[pipe + 1..];
    (!service.is_empty()).then_some((service, payload.strip_prefix(b" ").unwrap_or(payload)))
}

/// Splits `2026-12-24T10:00:01.123Z text`. A date alone, or one that is glued to
/// other text, is part of the text.
fn split_stamp(line: &[u8]) -> (Stamp, &[u8]) {
    let none = (Stamp::default(), line);
    let Some((seconds, mut rest)) = line.split_at_checked(19) else {
        return none;
    };
    let shaped = seconds.iter().enumerate().all(|(index, byte)| match index {
        4 | 7 => *byte == b'-',
        10 => matches!(*byte, b'T' | b' '),
        13 | 16 => *byte == b':',
        _ => byte.is_ascii_digit(),
    });
    if !shaped {
        return none;
    }
    if let [b'.' | b',', fraction @ ..] = rest {
        let digits = fraction.iter().take_while(|b| b.is_ascii_digit()).count();
        if digits == 0 {
            return none;
        }
        rest = &fraction[digits..];
    }
    let zone = match rest {
        [b'Z', ..] => 1,
        [b'+' | b'-', a, b, b':', c, d, ..] if [a, b, c, d].iter().all(|b| b.is_ascii_digit()) => 6,
        [b'+' | b'-', a, b, c, d, ..] if [a, b, c, d].iter().all(|b| b.is_ascii_digit()) => 5,
        [b'+' | b'-', a, b, ..] if a.is_ascii_digit() && b.is_ascii_digit() => 3,
        _ => 0,
    };
    let (zone, rest) = rest.split_at(zone);
    let [b' ' | b'\t', text @ ..] = rest else {
        return none;
    };
    if text.trim_ascii().is_empty() {
        return none;
    }
    let stamp = Stamp {
        seconds: seconds.to_vec(),
        zone: zone.to_vec(),
    };
    (stamp, text)
}
