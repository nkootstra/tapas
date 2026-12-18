use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::json::{self, Value};

/// Bytes per token used for the estimate. The metrics only know byte counts,
/// so token figures are a coarse ranking aid, never a billing number.
const BYTES_PER_TOKEN: u64 = 4;

const TOP_COMMANDS: usize = 10;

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
struct Command {
    displayed_bytes: u64,
    runs: u64,
    changed_runs: u64,
    raw_bytes: u64,
    saved_bytes: u64,
}

impl Command {
    fn net_savings(&self) -> u64 {
        self.raw_bytes.saturating_sub(self.displayed_bytes)
    }
}

#[derive(Default)]
struct Report {
    totals: Totals,
    commands: BTreeMap<String, Command>,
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
        // Zero signals an unavailable clock. Limit dates to four-digit years.
        if let Some(ts @ 1..=253_402_300_799) = number(&value, b"ts")
            && let Ok(ts) = libc::time_t::try_from(ts)
        {
            let (first, last) = self.window.get_or_insert((ts, ts));
            *first = (*first).min(ts);
            *last = (*last).max(ts);
            self.dated_runs += 1;
        }
        let saved = raw.saturating_sub(displayed);
        let changed = flag(&value, b"changed");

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

        let entry = self.commands.entry(command.to_owned()).or_default();
        entry.runs += 1;
        entry.changed_runs += u64::from(changed);
        entry.raw_bytes += raw;
        entry.displayed_bytes += displayed;
        entry.saved_bytes += saved;
    }

    fn ranked_by(&self, savings: impl Fn(&Command) -> u64) -> Vec<(&str, &Command)> {
        let mut ranked: Vec<_> = self
            .commands
            .iter()
            .filter(|(_, command)| savings(command) > 0)
            .map(|(name, command)| (name.as_str(), command))
            .collect();
        ranked.sort_by(|left, right| {
            savings(right.1)
                .cmp(&savings(left.1))
                .then_with(|| left.0.cmp(right.0))
        });
        ranked.truncate(TOP_COMMANDS);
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

fn load(files: &[PathBuf]) -> Report {
    let mut report = Report::default();
    for file in files {
        let Ok(contents) = std::fs::read(file) else {
            continue;
        };
        for line in contents.split(|byte| *byte == b'\n') {
            if !line.iter().all(u8::is_ascii_whitespace) {
                report.add_line(line);
            }
        }
    }
    report
}

pub(super) fn run(json_output: bool, stdout: &mut dyn Write) -> io::Result<i32> {
    let files = metrics_files();
    let report = load(&files);
    if json_output {
        write_json(&report, stdout)?;
    } else {
        write_text(&report, files.last().map(PathBuf::as_path), stdout)?;
    }
    Ok(0)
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
    writeln!(out, "Tapas output savings")?;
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
    let ranked = report.ranked_by(Command::net_savings);
    if !ranked.is_empty() {
        writeln!(out, "\nTop commands by bytes saved")?;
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
    write!(
        out,
        concat!(
            "{{\"runs\":{},\"hook_runs\":{},\"changed_runs\":{},\"failed_runs\":{},",
            "\"lossy_capable_changed_runs\":{},\"raw_bytes\":{},\"displayed_bytes\":{},",
            "\"saved_bytes\":{},\"estimated_saved_tokens\":{},\"skipped_lines\":{},",
            "\"commands\":["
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
        report.skipped_lines
    )?;
    for (index, (name, command)) in report
        .ranked_by(|command| command.saved_bytes)
        .into_iter()
        .enumerate()
    {
        if index > 0 {
            out.write_all(b",")?;
        }
        let mut quoted = Vec::new();
        json::write_string(name.as_bytes(), &mut quoted);
        out.write_all(b"{\"command\":")?;
        out.write_all(&quoted)?;
        write!(
            out,
            ",\"runs\":{},\"changed_runs\":{},\"raw_bytes\":{},\"saved_bytes\":{}}}",
            command.runs, command.changed_runs, command.raw_bytes, command.saved_bytes
        )?;
    }
    out.write_all(b"]}\n")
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
        let ranked = report.ranked_by(Command::net_savings);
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
