use super::super::{append_line, find_subslice, starts_with_any};
use super::{java::parse_maven_warning, warnings::group_warnings};

/// Drops from a script's output what Maven logs about work that went well: the
/// plan, downloads, goals that printed nothing of note and passed test classes.
/// Compiler warnings with the same text become one. The goal and the test class
/// that something else was printed after stay. So do the path of each package
/// and, once, that tests were skipped.
pub(in crate::filters) fn compact_in_script(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, b"[INFO] --- ")?;
    let input = &group_warnings(input, parse_maven_warning);
    let mut output = Vec::with_capacity(input.len());
    let mut goal: Option<&[u8]> = None;
    let mut test: Option<&[u8]> = None;
    let mut list = List::None;
    let (mut passed, mut skipped) = (0, 0);
    let mut tests_skipped = false;
    for line in input.split_inclusive(|byte| *byte == b'\n') {
        let row = line.strip_prefix(b"[INFO]").map(<[u8]>::trim_ascii);
        if let Some(row) = row {
            if row.starts_with(b"--- ") && find_subslice(row, b" @ ").is_some() {
                (goal, test, list) = (Some(line), None, List::None);
                continue;
            }
            if row.starts_with(b"Reactor Build Order:") {
                list = List::Order;
                continue;
            }
            if row.starts_with(b"Reactor Summary") {
                (goal, test, list) = (None, None, List::Summary);
            } else if row.starts_with(b"----") {
                if passed + skipped > 0 {
                    let modules = format!("[INFO] {passed} modules SUCCESS, {skipped} SKIPPED");
                    append_line(&mut output, modules.as_bytes());
                    (passed, skipped) = (0, 0);
                }
                list = List::None;
                continue;
            } else if let List::Summary = list {
                if find_subslice(row, b" SUCCESS [").is_some() {
                    passed += 1;
                    continue;
                }
                if row.ends_with(b" SKIPPED") {
                    skipped += 1;
                    continue;
                }
            } else if let List::Order = list {
                continue;
            }
            if let Some(class) = row.strip_prefix(b"Running ")
                && class.contains(&b'.')
                && !class.contains(&b' ')
            {
                test = Some(line);
                continue;
            }
            if is_passed_class(row) {
                test = None;
                continue;
            }
            if row.is_empty() || is_routine(row) {
                continue;
            }
            // The goal that these belong to adds nothing.
            let no_tests = row == b"Tests are skipped.";
            if no_tests || is_package(row) {
                if !no_tests || !std::mem::replace(&mut tests_skipped, true) {
                    output.extend_from_slice(line);
                }
                continue;
            }
        }
        for heading in [goal.take(), test.take()].into_iter().flatten() {
            output.extend_from_slice(heading);
        }
        output.extend_from_slice(line);
    }
    // The build stopped here.
    for heading in [goal, test].into_iter().flatten() {
        output.extend_from_slice(heading);
    }
    Some(output)
}

/// The list of modules that the rows belong to.
enum List {
    None,
    Order,
    Summary,
}

/// `Tests run: 5, Failures: 0, Errors: 0, Skipped: 0, Time elapsed: 0.1 s -- in a.CartTest`
fn is_passed_class(row: &[u8]) -> bool {
    row.starts_with(b"Tests run: ")
        && find_subslice(row, b", Failures: 0, Errors: 0,").is_some()
        && find_subslice(row, b", Time elapsed: ").is_some()
}

/// `Building jar: /app/target/shop-1.0.jar`, `Building war: ...`
fn is_package(row: &[u8]) -> bool {
    row.strip_prefix(b"Building ")
        .and_then(|rest| rest.get(3..))
        .is_some_and(|rest| rest.starts_with(b": "))
}

fn is_routine(row: &[u8]) -> bool {
    starts_with_any(
        row,
        &[
            b"Downloading from ",
            b"Downloaded from ",
            b"skip non existing resourceDirectory ",
            b"Copying ",
            b"Using 'UTF-8' encoding ",
            b"Nothing to compile - ",
            b"No sources to compile",
            b"Recompiling the module because of ",
            b"Compiling ",
            b"T E S T S",
            b"Results:",
            b"Installing ",
            b"from ",
        ],
    ) || row.starts_with(b"Building ") && row.ends_with(b"]")
        || [
            b" deprecated API.".as_slice(),
            b" unchecked or unsafe operations.",
        ]
        .iter()
        .any(|end| row.ends_with(end))
        || find_subslice(row, b" Recompile with -Xlint:").is_some()
}
