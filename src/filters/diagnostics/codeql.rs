use super::super::{drop_steps, find_subslice, starts_with_any};

/// Drops from a script's output the queries that CodeQL loaded, ran and read
/// the results of. The query that something else was printed after stays.
pub(in crate::filters) fn compact_in_script(input: &[u8]) -> Option<Vec<u8>> {
    find_subslice(input, b"Starting evaluation of ")?;
    Some(drop_steps(input, is_query_step, |_| false))
}

fn is_query_step(text: &[u8]) -> bool {
    starts_with_any(text, &[b"Starting evaluation of ", b"Interpreting /"])
        || text.starts_with(b"Interpreted ") && find_subslice(text, b" query \"").is_some()
        || text
            .trim_ascii_start()
            .starts_with(b"... found results file at ")
        // `[12/183 eval 2.1s] Evaluation done; writing results to a.bqrs.`
        || text.first() == Some(&b'[')
            && [b"] Loaded ".as_slice(), b"] Evaluation done; "]
                .iter()
                .any(|step| find_subslice(text, step).is_some())
}
