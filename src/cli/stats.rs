use crate::filters::is_newline;
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::json::{self, Value};

/// Bytes per token used for the estimate. The metrics only know byte counts,
/// so token figures are a coarse ranking aid, never a billing number.
const BYTES_PER_TOKEN: u64 = 4;

const UNKNOWN: &str = "<unknown>";
const TOP_ROWS: usize = 10;

#[derive(Clone, Copy)]
enum Period {
    Day,
    Week,
    Month,
}

impl Period {
    fn start(self, seconds: libc::time_t) -> String {
        // Unix day zero was Thursday, three days after Monday.
        let seconds = if matches!(self, Self::Week) {
            seconds - ((seconds / 86_400 + 3) % 7) * 86_400
        } else {
            seconds
        };
        let mut date = utc_time(seconds);
        date.truncate(10);
        if matches!(self, Self::Month) {
            date.truncate(8);
            date.push_str("01");
        }
        date
    }
}

#[derive(Default, PartialEq)]
enum Format {
    #[default]
    Text,
    Json,
    Csv,
}

#[derive(Default)]
pub(super) struct Options {
    period: Option<Period>,
    by_filter: bool,
    format: Format,
    since: Option<libc::time_t>,
    until: Option<libc::time_t>,
}

impl Options {
    pub(super) fn parse(args: &[std::ffi::OsString]) -> Result<Self, &'static [u8]> {
        let mut opts = Self::default();
        let mut args = args.iter();
        while let Some(flag) = args.next() {
            let slot = match flag.as_encoded_bytes() {
                value @ (b"--daily" | b"--weekly" | b"--monthly") if opts.period.is_none() => {
                    opts.period = Some(match value {
                        b"--daily" => Period::Day,
                        b"--weekly" => Period::Week,
                        _ => Period::Month,
                    });
                    continue;
                }
                b"--by-filter" if !opts.by_filter => {
                    opts.by_filter = true;
                    continue;
                }
                b"--json" if opts.format == Format::Text => {
                    opts.format = Format::Json;
                    continue;
                }
                b"--csv" if opts.format == Format::Text => {
                    opts.format = Format::Csv;
                    continue;
                }
                b"--since" if opts.since.is_none() => &mut opts.since,
                b"--until" if opts.until.is_none() => &mut opts.until,
                _ => return Err(b"invalid --stats option or duplicate flag"),
            };
            let Some(day) = args.next().and_then(|v| midnight(v.as_encoded_bytes())) else {
                return Err(b"--stats requires a valid UTC date (YYYY-MM-DD, 1970-9999)");
            };
            *slot = Some(day);
        }
        if matches!((opts.since, opts.until), (Some(a), Some(b)) if a > b) {
            return Err(b"--since must not be after --until");
        }
        if opts.by_filter && opts.period.is_some() && opts.format != Format::Csv {
            return Err(
                b"invalid --stats option: combining --by-filter and periods requires --csv",
            );
        }
        Ok(opts)
    }

    fn requires_date(&self) -> bool {
        self.period.is_some() || self.since.is_some() || self.until.is_some()
    }
}

pub(super) fn midnight(date: &[u8]) -> Option<libc::time_t> {
    let [a, b, c, d, b'-', e, f, b'-', g, h] = *date else {
        return None;
    };
    if ![a, b, c, d, e, f, g, h].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let pair = |x: u8, y: u8| i32::from(x - b'0') * 10 + i32::from(y - b'0');
    let year = pair(a, b) * 100 + pair(c, d);
    let month = pair(e, f);
    let day = pair(g, h);
    // SAFETY: zero is valid for all fields of the Unix tm struct.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = year - 1900;
    tm.tm_mon = month - 1;
    tm.tm_mday = day;
    // SAFETY: timegm receives a writable tm and normalizes out-of-range dates.
    let seconds = unsafe { libc::timegm(&mut tm) };
    (seconds >= 0 && (tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday) == (year, month, day))
        .then_some(seconds)
}

#[derive(Default)]
struct Totals {
    runs: u64,
    hook_runs: u64,
    changed_runs: u64,
    lossy_capable_runs: u64,
    failed_runs: u64,
    raw_bytes: u64,
    displayed_bytes: u64,
    saved_bytes: u64,
}

#[derive(Default)]
struct Bucket {
    displayed_bytes: u64,
    runs: u64,
    changed_runs: u64,
    raw_bytes: u64,
    saved_bytes: u64,
}

impl Bucket {
    fn record(&mut self, raw: u64, shown: u64, changed: bool) {
        self.runs += 1;
        self.changed_runs += u64::from(changed);
        self.raw_bytes += raw;
        self.displayed_bytes += shown;
        self.saved_bytes += raw.saturating_sub(shown);
    }

    fn net(&self) -> i128 {
        i128::from(self.raw_bytes) - i128::from(self.displayed_bytes)
    }

    fn net_savings(&self) -> u64 {
        self.raw_bytes.saturating_sub(self.displayed_bytes)
    }
}

#[derive(Default)]
struct Report {
    options: Options,
    excluded_undated: u64,
    totals: Totals,
    groups: BTreeMap<String, Bucket>,
    periods: BTreeMap<String, Bucket>,
    skipped_lines: u64,
    dated_runs: u64,
    window: Option<(libc::time_t, libc::time_t)>,
}

impl Report {
    fn add_line(&mut self, line: &[u8]) {
        let Ok(value) = json::parse(line) else {
            self.skipped_lines += 1;
            return;
        };
        let (Some(command), Some(raw), Some(displayed)) = (
            value.get(b"command").and_then(Value::as_str),
            number(&value, b"raw_bytes"),
            number(&value, b"displayed_bytes"),
        ) else {
            self.skipped_lines += 1;
            return;
        };
        let name = if self.options.by_filter {
            // Recorded identifiers include stream:logs and test-tools. Keep
            // malformed labels and terminal controls out of the ranking.
            value
                .get(b"filter_name")
                .and_then(Value::as_str)
                .filter(|s| {
                    !s.is_empty()
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
                })
                .unwrap_or(UNKNOWN)
        } else {
            command
        };
        let changed = flag(&value, b"changed");
        // Zero signals an unavailable clock. Limit dates to four-digit years.
        if let Some(ts @ 1..=253_402_300_799) = number(&value, b"ts")
            && let Ok(ts) = libc::time_t::try_from(ts)
        {
            if self.options.since.is_some_and(|start| ts < start)
                || self
                    .options
                    .until
                    .is_some_and(|end| ts > end.saturating_add(86_399))
            {
                return;
            }
            let (first, last) = self.window.get_or_insert((ts, ts));
            *first = (*first).min(ts);
            *last = (*last).max(ts);
            self.dated_runs += 1;
            if let Some(period) = self.options.period {
                let mut key = period.start(ts);
                if self.options.by_filter {
                    // Only CSV combines these dimensions. UTC dates never contain
                    // a space, so the first space separates the two fields.
                    key.push(' ');
                    key.push_str(name);
                }
                self.periods
                    .entry(key)
                    .or_default()
                    .record(raw, displayed, changed);
                if self.options.format == Format::Csv {
                    return;
                }
            }
        } else if self.options.requires_date() {
            self.excluded_undated += 1;
            return;
        }
        let saved = raw.saturating_sub(displayed);

        let totals = &mut self.totals;
        totals.runs += 1;
        totals.hook_runs += u64::from(flag(&value, b"hook"));
        totals.changed_runs += u64::from(changed);
        totals.failed_runs += u64::from(number(&value, b"exit_code").is_some_and(|code| code != 0));
        totals.lossy_capable_runs += u64::from(
            value
                .get(b"evidence")
                .and_then(Value::as_str)
                .is_some_and(|evidence| evidence == "potentially_lossy")
                && changed,
        );
        totals.raw_bytes += raw;
        totals.displayed_bytes += displayed;
        totals.saved_bytes += saved;

        self.groups
            .entry(name.to_owned())
            .or_default()
            .record(raw, displayed, changed);
    }

    fn unknown_filter_runs(&self) -> u64 {
        self.groups.get(UNKNOWN).map_or(0, |row| row.runs)
    }

    fn ranked_by(&self, savings: fn(&Bucket) -> u64) -> Vec<(&str, &Bucket)> {
        // Keep only the top rows while reading the groups, which arrive in name
        // order, so equal savings stay alphabetical without a general sort.
        let mut ranked: Vec<(&str, &Bucket)> = Vec::new();
        for (name, row) in &self.groups {
            let saved = savings(row);
            if saved == 0 || self.options.by_filter && name == UNKNOWN {
                continue;
            }
            let at = ranked.partition_point(|(_, above)| savings(above) >= saved);
            ranked.insert(at, (name, row));
            ranked.truncate(TOP_ROWS);
        }
        ranked
    }
}

fn number(value: &Value, key: &[u8]) -> Option<u64> {
    match value.get(key)? {
        Value::Number(digits) => std::str::from_utf8(digits).ok()?.parse().ok(),
        _ => None,
    }
}

fn flag(value: &Value, key: &[u8]) -> bool {
    matches!(value.get(key), Some(Value::Bool(true)))
}

/// Metrics files to read, oldest first: the rotated file, then the live one.
fn metrics_files() -> Vec<PathBuf> {
    let path = super::compaction::metrics_read_path();
    let Some(path) = path else {
        return Vec::new();
    };
    let mut rotated = path.as_os_str().to_os_string();
    rotated.push(".1");
    vec![PathBuf::from(rotated), path]
}

fn load(files: &[PathBuf], options: Options) -> Report {
    let mut report = Report {
        options,
        ..Report::default()
    };
    for file in files {
        let Ok(contents) = std::fs::read(file) else {
            continue;
        };
        for line in contents.split(is_newline) {
            if !line.iter().all(u8::is_ascii_whitespace) {
                report.add_line(line);
            }
        }
    }
    report
}

pub(super) fn run(
    options: Options,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> io::Result<i32> {
    let files = metrics_files();
    let report = load(&files, options);
    match report.options.format {
        Format::Json => write_json(&report, stdout)?,
        Format::Text => write_text(&report, files.last().map(PathBuf::as_path), stdout)?,
        Format::Csv => {
            write_csv(&report, stdout)?;
            if report.excluded_undated > 0 || report.skipped_lines > 0 {
                writeln!(
                    stderr,
                    "Undated runs excluded: {}. Unreadable lines: {}.",
                    report.excluded_undated, report.skipped_lines
                )?;
            }
        }
    }
    Ok(0)
}

fn write_csv(report: &Report, out: &mut dyn Write) -> io::Result<()> {
    let (label, rows) = if report.options.period.is_some() {
        if report.options.by_filter {
            ("start_utc,filter_name", &report.periods)
        } else {
            ("start_utc", &report.periods)
        }
    } else {
        (
            if report.options.by_filter {
                "filter_name"
            } else {
                "command"
            },
            &report.groups,
        )
    };
    write!(out, "{label},runs,raw_bytes,displayed_bytes,net_bytes\r\n")?;
    for (name, row) in rows {
        let name = if report.options.by_filter && report.options.period.is_some() {
            let (start, filter) = name.split_once(' ').unwrap();
            write!(out, "\"{start}\",")?;
            filter
        } else {
            name.as_str()
        };
        // CSV quoting alone does not prevent spreadsheet formula evaluation.
        let guard = if name.trim_start().starts_with(['=', '+', '-', '@'])
            || name.starts_with(['\t', '\r', '\n'])
        {
            "'"
        } else {
            ""
        };
        write!(
            out,
            "\"{guard}{}\",{},{},{},{}\r\n",
            name.replace('"', "\"\""),
            row.runs,
            row.raw_bytes,
            row.displayed_bytes,
            row.net()
        )?;
    }
    Ok(())
}

fn percent(part: u64, whole: u64) -> String {
    if whole == 0 {
        return "0.0".to_owned();
    }
    let tenths = (u128::from(part) * 1000 + u128::from(whole) / 2) / u128::from(whole);
    format!("{}.{}", tenths / 10, tenths % 10)
}

fn utc_time(seconds: libc::time_t) -> String {
    let mut time = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: both pointers are valid for the call. gmtime_r initializes
    // the caller-owned tm on success, without using shared static storage.
    let time = unsafe {
        if libc::gmtime_r(&seconds, time.as_mut_ptr()).is_null() {
            return "unknown".to_owned();
        }
        time.assume_init()
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        time.tm_year + 1900,
        time.tm_mon + 1,
        time.tm_mday,
        time.tm_hour,
        time.tm_min,
        time.tm_sec
    )
}

fn write_text(report: &Report, path: Option<&Path>, out: &mut dyn Write) -> io::Result<()> {
    let totals = &report.totals;
    if totals.runs > 0 {
        writeln!(out, "Tapas output savings")?;
    }
    if report.options.requires_date() {
        writeln!(out, "Undated runs excluded: {}", report.excluded_undated)?;
        if totals.runs == 0 {
            if report.options.since.is_none() && report.options.until.is_none() {
                writeln!(out, "No dated runs available to group.")?;
            } else {
                writeln!(out, "No retained runs match the UTC date range.")?;
            }
            return Ok(());
        }
    }
    if totals.runs == 0 {
        writeln!(out, "No Tapas runs have been recorded yet.")?;
        writeln!(
            out,
            "Runs rewritten by an agent hook are recorded to {}.",
            path.map_or_else(
                || "~/.tapas/metrics.jsonl".to_owned(),
                |p| p.display().to_string()
            )
        )?;
        writeln!(
            out,
            "Set TAPAS_COMPACTION_METRICS_PATH to record every run, including typed ones."
        )?;
        return Ok(());
    }
    let observed = match report.window {
        Some((first, last)) if first == last => format!("{} UTC", utc_time(first)),
        Some((first, last)) => format!("{} to {} UTC", utc_time(first), utc_time(last)),
        None => "unknown".to_owned(),
    };
    writeln!(
        out,
        "  observed  {observed} ({} of {} runs dated)",
        report.dated_runs, totals.runs
    )?;
    writeln!(
        out,
        "  runs      {} recorded, {} changed the output, {} inferred hook launch{}",
        totals.runs,
        totals.changed_runs,
        totals.hook_runs,
        if totals.hook_runs == 1 { "" } else { "es" }
    )?;
    let raw = totals.raw_bytes;
    let shown = totals.displayed_bytes;
    let delta = raw.abs_diff(shown);
    let direction = if shown > raw { "added" } else { "saved" };
    write!(
        out,
        "  bytes     {raw} raw -> {shown} shown, {delta} {direction}"
    )?;
    if raw > 0 {
        write!(out, " ({}%)", percent(delta, raw))?;
    }
    writeln!(out)?;
    writeln!(
        out,
        "  tokens    ~{} {direction} (estimate: bytes / {BYTES_PER_TOKEN})",
        delta / BYTES_PER_TOKEN
    )?;
    if totals.lossy_capable_runs > 0 {
        writeln!(
            out,
            "  caution   {} changed runs used a filter that may omit facts",
            totals.lossy_capable_runs
        )?;
    }
    if !report.periods.is_empty() {
        writeln!(
            out,
            "\nStart (UTC)    Runs        Raw      Shown        Net"
        )?;
        for (start, row) in &report.periods {
            writeln!(
                out,
                "{start} {:>8} {:>10} {:>10} {:>10}",
                row.runs,
                row.raw_bytes,
                row.displayed_bytes,
                row.net()
            )?;
        }
    }
    if report.options.by_filter {
        writeln!(
            out,
            "Runs with unknown filter: {}",
            report.unknown_filter_runs()
        )?;
    }
    let ranked = report.ranked_by(Bucket::net_savings);
    if !ranked.is_empty() {
        let label = if report.options.by_filter {
            "filters"
        } else {
            "commands"
        };
        writeln!(out, "\nTop {label} by bytes saved")?;
        for (name, command) in ranked {
            writeln!(
                out,
                "  {name:<14} {:>10} saved ({:>5}%) over {} of {} runs",
                command.net_savings(),
                percent(command.net_savings(), command.raw_bytes),
                command.changed_runs,
                command.runs
            )?;
        }
    }
    writeln!(
        out,
        "\nTotals cover retained records only. Rotation can discard older runs.\nThese figures do not measure session coverage."
    )?;
    if report.skipped_lines > 0 {
        writeln!(
            out,
            "{} unreadable lines were skipped.",
            report.skipped_lines
        )?;
    }
    Ok(())
}

fn write_json(report: &Report, out: &mut dyn Write) -> io::Result<()> {
    let totals = &report.totals;
    let (label, key, field, savings): (_, _, _, fn(&Bucket) -> u64) = if report.options.by_filter {
        ("filters", "filter_name", "net_bytes", Bucket::net_savings)
    } else {
        ("commands", "command", "saved_bytes", |row| row.saved_bytes)
    };
    write!(
        out,
        concat!(
            "{{\"runs\":{},\"hook_runs\":{},\"changed_runs\":{},\"failed_runs\":{},",
            "\"lossy_capable_changed_runs\":{},\"raw_bytes\":{},\"displayed_bytes\":{},",
            "\"saved_bytes\":{},\"estimated_saved_tokens\":{},\"skipped_lines\":{},",
            "\"{}\":["
        ),
        totals.runs,
        totals.hook_runs,
        totals.changed_runs,
        totals.failed_runs,
        totals.lossy_capable_runs,
        totals.raw_bytes,
        totals.displayed_bytes,
        totals.saved_bytes,
        totals.saved_bytes / BYTES_PER_TOKEN,
        report.skipped_lines,
        label
    )?;
    for (index, (name, command)) in report.ranked_by(savings).into_iter().enumerate() {
        if index > 0 {
            out.write_all(b",")?;
        }
        let mut quoted = Vec::new();
        json::write_string(name.as_bytes(), &mut quoted);
        write!(out, "{{\"{key}\":")?;
        out.write_all(&quoted)?;
        write!(
            out,
            ",\"runs\":{},\"changed_runs\":{},\"raw_bytes\":{},\"{field}\":{}}}",
            command.runs,
            command.changed_runs,
            command.raw_bytes,
            savings(command)
        )?;
    }
    out.write_all(b"]")?;
    if report.options.by_filter {
        write!(
            out,
            ",\"unknown_filter_runs\":{}",
            report.unknown_filter_runs()
        )?;
    }
    if report.options.requires_date() {
        write!(out, ",\"excluded_undated\":{}", report.excluded_undated)?;
    }
    if report.options.period.is_some() {
        out.write_all(b",\"periods\":[")?;
        for (index, (start, row)) in report.periods.iter().enumerate() {
            if index > 0 {
                out.write_all(b",")?;
            }
            write!(
                out,
                r#"{{"start":"{start}","runs":{},"raw_bytes":{},"displayed_bytes":{},"net_bytes":{}}}"#,
                row.runs,
                row.raw_bytes,
                row.displayed_bytes,
                row.net()
            )?;
        }
        out.write_all(b"]")?;
    }
    out.write_all(b"}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(command: &str, raw: u64, shown: u64, changed: bool, evidence: &str) -> String {
        format!(
            "{{\"ts\":1,\"command\":\"{command}\",\"filter_name\":\"f\",\"evidence\":\"{evidence}\",\"raw_bytes\":{raw},\"displayed_bytes\":{shown},\"diagnostic_bytes\":0,\"lines_dropped\":0,\"changed\":{changed},\"exit_code\":0,\"capture_complete\":true,\"capture_overflowed\":false,\"hook\":true}}"
        )
    }

    #[test]
    fn aggregates_runs_and_ranks_commands_by_bytes_saved() {
        let mut report = Report::default();
        report.add_line(line("cargo", 1000, 200, true, "fact_complete").as_bytes());
        report.add_line(line("cargo", 500, 500, false, "byte_exact").as_bytes());
        report.add_line(line("git", 4000, 100, true, "potentially_lossy").as_bytes());
        report.add_line(b"not json");
        report.add_line(b"{\"command\":\"x\"}");

        assert_eq!(report.totals.runs, 3);
        assert_eq!(report.totals.changed_runs, 2);
        assert_eq!(report.totals.saved_bytes, 800 + 3900);
        assert_eq!(report.totals.lossy_capable_runs, 1);
        assert_eq!(report.skipped_lines, 2);
        let ranked = report.ranked_by(Bucket::net_savings);
        assert_eq!(ranked[0].0, "git");
        assert_eq!(ranked[1].0, "cargo");
    }

    #[test]
    fn a_larger_display_than_raw_never_counts_as_negative_savings() {
        let mut report = Report::default();
        report.add_line(line("ls", 10, 30, true, "fact_complete").as_bytes());
        assert_eq!(report.totals.saved_bytes, 0);
        assert!(report.ranked_by(|command| command.saved_bytes).is_empty());
    }

    #[test]
    fn percentages_round_to_one_decimal_without_dividing_by_zero() {
        assert_eq!(percent(0, 0), "0.0");
        assert_eq!(percent(1, 3), "33.3");
        assert_eq!(percent(2, 3), "66.7");
        assert_eq!(percent(5, 5), "100.0");
    }
}
