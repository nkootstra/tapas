use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::evaluator::READ_LAUNCHER;
use super::hooks::{
    contains_conflicting_integration, hook_command, hook_entry, hook_exists, parse_config,
    validate_hook,
};
use super::json::Value;
use super::ownership::{
    HookOwnership, Ownership, content_digest, hook_ownership, hook_ownership_record,
    prepare_record_parent, read_ownership, record_bytes, write_hook_ownership,
};
use super::storage::{
    SetupLock, ensure_unchanged, existing_mode, read_optional, reject_symlink, restore_optional,
    write_atomic, write_unique_backup,
};
use super::transaction::Transaction;
use super::{Action, MAX_CONFIG_BYTES, SetupLocation, Target, lossless};

pub(super) fn configure(
    location: &SetupLocation,
    executable: &Path,
    action: Action,
    dry_run: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> io::Result<i32> {
    let _lock = if dry_run {
        None
    } else {
        Some(SetupLock::acquire(&location.ownership_path)?)
    };
    if !location.target.rewrites_local_reads_only() {
        return match action {
            Action::Setup => {
                let hook_command = hook_command(executable.as_os_str(), location.target);
                setup(location, executable, &hook_command, dry_run, stdout, stderr)
            }
            Action::Unsetup => unsetup(location, dry_run, stdout, stderr),
        };
    }
    let link = read_launcher_path(location);
    let result = match action {
        Action::Setup => {
            let previous = fs::read_link(&link);
            if !dry_run {
                link_read_launcher(&link, executable)?;
            }
            let hook_command = hook_command(link.as_os_str(), location.target);
            let result = setup(location, executable, &hook_command, dry_run, stdout, stderr);
            // Hooks that are already installed keep the program they had.
            if let (false, false, Ok(previous)) = (dry_run, matches!(result, Ok(0)), previous) {
                link_read_launcher(&link, &previous)?;
            }
            result
        }
        Action::Unsetup => unsetup(location, dry_run, stdout, stderr),
    };
    if !dry_run {
        remove_unused_read_launcher(&link, location);
    }
    result
}

/// `~/.tapas/bin/tapas-read`, from an ownership file in `~/.tapas/setup`.
fn read_launcher_path(location: &SetupLocation) -> PathBuf {
    location
        .ownership_path
        .with_file_name("")
        .with_file_name("bin")
        .join(READ_LAUNCHER)
}

fn link_read_launcher(link: &Path, executable: &Path) -> io::Result<()> {
    if let Some(directory) = link.parent() {
        fs::create_dir_all(directory)?;
    }
    if fs::read_link(link).is_ok_and(|current| current == executable) {
        return Ok(());
    }
    if fs::symlink_metadata(link).is_ok_and(|metadata| !metadata.is_symlink()) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} is not a link made by Tapas", link.display()),
        ));
    }
    // Rename over the old link, so a hook that runs meanwhile finds one.
    let replacement = link.with_extension("new");
    let _ = fs::remove_file(&replacement);
    std::os::unix::fs::symlink(executable, &replacement)?;
    fs::rename(replacement, link)
}

/// Removes the link when no agent that needs it is set up.
fn remove_unused_read_launcher(link: &Path, location: &SetupLocation) {
    let used = Target::ALL.iter().any(|target| {
        target.rewrites_local_reads_only()
            && location
                .ownership_path
                .with_file_name(format!("{}.owned", target.name()))
                .exists()
    });
    if !used && fs::symlink_metadata(link).is_ok_and(|metadata| metadata.is_symlink()) {
        let _ = fs::remove_file(link);
    }
}

fn setup(
    location: &SetupLocation,
    executable: &Path,
    hook_command: &[u8],
    dry_run: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> io::Result<i32> {
    let SetupLocation {
        config_path,
        ownership_path,
        target,
    } = location;
    if reject_symlink(config_path, stderr)? || reject_symlink(ownership_path, stderr)? {
        return Ok(1);
    }
    if !validate_hook(executable, *target)? {
        stderr.write_all(b"tapas hook evaluator self-check failed\n")?;
        return Ok(1);
    }
    let existing = read_optional(config_path, MAX_CONFIG_BYTES)?;
    let inline_config = if *target == Target::Codex {
        read_optional(&config_path.with_file_name("config.toml"), MAX_CONFIG_BYTES)?
    } else {
        None
    };
    let mut project_conflict = false;
    for path in target.project_configs() {
        project_conflict |= read_optional(&std::env::current_dir()?.join(path), MAX_CONFIG_BYTES)?
            .as_deref()
            .is_some_and(contains_conflicting_integration);
    }
    let conflict_name = if existing
        .as_deref()
        .is_some_and(contains_conflicting_integration)
    {
        Some(target.config_name())
    } else if inline_config
        .as_deref()
        .is_some_and(contains_conflicting_integration)
    {
        Some("config.toml")
    } else if project_conflict {
        Some("active project settings")
    } else {
        None
    };
    if let Some(conflict_name) = conflict_name {
        writeln!(
            stderr,
            "Conflicting command-wrapper integration detected in {}. Remove it first, then run tapas --setup {} again.",
            conflict_name,
            target.name()
        )?;
        return Ok(1);
    }
    if *target == Target::Droid
        && let Some(reason) = droid_hooks_elsewhere(config_path, existing.as_deref())?
    {
        writeln!(
            stderr,
            "{reason} Open /hooks in Droid and save a hook to move them to hooks.json, then run tapas --setup droid again."
        )?;
        return Ok(1);
    }
    let root = match parse_config(existing.as_deref(), target.config_name(), stderr) {
        Ok(root) => root,
        Err(error) if error.kind() == io::ErrorKind::InvalidData => return Ok(1),
        Err(error) => return Err(error),
    };
    let ownership = read_ownership(ownership_path)?;
    let owned_value = match ownership {
        Ownership::Modified => {
            stderr.write_all(
                b"tapas setup ownership record was modified; configuration left untouched\n",
            )?;
            return Ok(1);
        }
        Ownership::Valid(entry) => Some(entry),
        Ownership::Missing => None,
    };
    let owned_record = owned_value
        .as_ref()
        .and_then(|value| hook_ownership(value, *target));
    if owned_record.is_none()
        && owned_value.as_ref().is_some_and(
            |value| matches!(value.get(b"kind"), Some(Value::String(kind)) if kind == b"hook"),
        )
    {
        stderr.write_all(
            b"tapas hook ownership target or metadata was modified; configuration left untouched\n",
        )?;
        return Ok(1);
    }
    let expected_entry = hook_entry(*target, hook_command);
    if owned_record
        .as_ref()
        .is_some_and(|record| record.path != *config_path)
    {
        return relocate_hook_setup(
            location,
            owned_record.as_ref().unwrap(),
            &expected_entry,
            existing.as_deref(),
            dry_run,
            stdout,
            stderr,
        );
    }
    let owned_entry = owned_value.as_ref().map(|value| {
        owned_record
            .as_ref()
            .map_or_else(|| value.clone(), |record| record.entry.clone())
    });
    let legacy_before = if owned_record.is_none() {
        match (owned_entry.as_ref(), existing.as_deref()) {
            (Some(owned), Some(input)) => {
                match lossless::remove_hook(input, *target, owned) {
                    Ok(lossless::RemoveResult::Removed(bytes)) => Some(bytes),
                    Ok(lossless::RemoveResult::Missing | lossless::RemoveResult::Duplicate)
                    | Err(()) => {
                        stderr.write_all(b"legacy Tapas hook ownership is ambiguous; configuration left untouched\n")?;
                        return Ok(1);
                    }
                }
            }
            (Some(_), None) => {
                stderr.write_all(
                    b"legacy Tapas hook ownership has no configuration; no files were changed\n",
                )?;
                return Ok(1);
            }
            (None, _) => None,
        }
    } else {
        None
    };

    if owned_entry.is_none()
        && existing.as_deref().is_some_and(|input| {
            lossless::tapas_hook_count(input, *target).unwrap_or(usize::MAX) > 0
        })
    {
        stderr.write_all(
            b"a Tapas-looking hook exists without valid ownership; configuration left untouched\n",
        )?;
        return Ok(1);
    }
    warn_on_replacement(
        *target,
        owned_entry.as_ref(),
        &expected_entry,
        executable,
        stderr,
    )?;
    let base = match owned_entry.as_ref() {
        Some(owned) if owned != &expected_entry => match legacy_before.clone() {
            Some(bytes) => Some(bytes),
            None => match existing.as_deref() {
                Some(input) => match lossless::remove_hook(input, *target, owned) {
                    Ok(lossless::RemoveResult::Removed(bytes)) => Some(bytes),
                    Ok(lossless::RemoveResult::Missing | lossless::RemoveResult::Duplicate)
                    | Err(()) => {
                        stderr.write_all(b"tapas-owned hook entry was modified, removed, or duplicated; configuration left untouched\n")?;
                        return Ok(1);
                    }
                },
                None => {
                    stderr.write_all(b"tapas-owned hook entry was modified or removed; configuration left untouched\n")?;
                    return Ok(1);
                }
            },
        },
        Some(owned) => {
            if !matches!(hook_exists(&root, *target, owned), Ok(true)) {
                stderr.write_all(b"tapas-owned hook entry was modified or removed; configuration left untouched\n")?;
                return Ok(1);
            }
            existing.clone()
        }
        None => existing.clone(),
    };
    let (rendered, already_installed) =
        match lossless::add_hook(base.as_deref(), *target, &expected_entry) {
            Ok(result) => result,
            Err(()) => {
                writeln!(
                    stderr,
                    "{}: invalid or ambiguous JSON hook configuration",
                    target.config_name()
                )?;
                return Ok(1);
            }
        };
    let changed = existing.as_deref() != Some(rendered.as_slice());
    let replacing = owned_entry
        .as_ref()
        .is_some_and(|owned| owned != &expected_entry);
    let baseline = if replacing {
        base.as_deref()
    } else {
        legacy_before.as_deref().or(existing.as_deref())
    };
    let before_existed = if replacing {
        baseline.is_some()
    } else {
        owned_record
            .as_ref()
            .map_or(existing.is_some(), |record| record.before_existed)
    };
    let previous_backup = owned_record
        .as_ref()
        .and_then(|record| record.backup_path.clone());
    let mut backup_path = previous_backup.clone();
    let mut created_backup = false;
    if !dry_run && (owned_record.is_none() || replacing) {
        backup_path = write_unique_backup(config_path, baseline)?;
        created_backup = backup_path.is_some();
    }
    if changed {
        if dry_run {
            writeln!(stdout, "[dry-run] would update {}", config_path.display())?;
        } else {
            ensure_unchanged(config_path, existing.as_deref(), MAX_CONFIG_BYTES)?;
            if let Err(error) =
                write_atomic(config_path, &rendered, existing_mode(config_path, 0o600))
            {
                if created_backup && let Some(path) = &backup_path {
                    let _ = fs::remove_file(path);
                }
                return Err(error);
            }
        }
    } else if already_installed {
        stdout.write_all(b"already installed\n")?;
    }

    if dry_run {
        stdout.write_all(b"[dry-run] would record tapas hook ownership\n")?;
        return Ok(0);
    }
    if !changed && owned_record.is_some() {
        stdout.write_all(b"ok\n")?;
        return Ok(0);
    }
    if let Err(error) = write_hook_ownership(
        ownership_path,
        *target,
        config_path,
        &expected_entry,
        &rendered,
        before_existed,
        backup_path.as_deref(),
    ) {
        if changed {
            restore_optional(config_path, existing.as_deref())?;
        }
        if created_backup && let Some(path) = backup_path {
            let _ = fs::remove_file(path);
        }
        return Err(error);
    }
    if let Some(previous) = previous_backup
        && backup_path.as_deref() != Some(previous.as_path())
    {
        let _ = fs::remove_file(previous);
    }
    if changed {
        writeln!(stdout, "updated {}", config_path.display())?;
    }
    stdout.write_all(b"ok\n")?;
    Ok(0)
}

/// Why adding a `PreToolUse` hook to Droid's `hooks.json` would turn off hooks
/// that the user has in another file of the same directory.
fn droid_hooks_elsewhere(
    config_path: &Path,
    existing: Option<&[u8]>,
) -> io::Result<Option<&'static str>> {
    if existing.is_none()
        && read_optional(
            &config_path.with_file_name("hooks").join("hooks.json"),
            MAX_CONFIG_BYTES,
        )?
        .is_some()
    {
        return Ok(Some(
            "Droid stops reading hooks/hooks.json once hooks.json exists.",
        ));
    }
    let event = Target::Droid.hook_event();
    if existing
        .and_then(|input| super::json::parse(input).ok())
        .is_some_and(
            |hooks| matches!(hooks.get(event), Some(Value::Array(entries)) if !entries.is_empty()),
        )
    {
        return Ok(None);
    }
    // Droid accepts comments in this file, so an unreadable one may have hooks.
    let replaced = read_optional(
        &config_path.with_file_name("settings.json"),
        MAX_CONFIG_BYTES,
    )?
    .is_some_and(|input| match super::hooks::parse_with_comments(&input) {
        Some(settings) => settings
            .get(b"hooks")
            .is_some_and(|hooks| hooks.get(event).is_some()),
        None => crate::filters::find_subslice(&input, event).is_some(),
    });
    Ok(replaced
        .then_some("A PreToolUse hook in hooks.json would replace the ones in settings.json."))
}

fn relocate_hook_setup(
    location: &SetupLocation,
    owned: &HookOwnership,
    expected_entry: &Value,
    destination_before: Option<&[u8]>,
    dry_run: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> io::Result<i32> {
    if reject_symlink(&owned.path, stderr)? {
        return Ok(1);
    }
    let Some(old_before) = read_optional(&owned.path, MAX_CONFIG_BYTES)? else {
        stderr.write_all(
            b"the recorded Tapas hook location is missing; relocation was not attempted\n",
        )?;
        return Ok(1);
    };
    if destination_before.is_some_and(|input| {
        lossless::tapas_hook_count(input, location.target).unwrap_or(usize::MAX) > 0
    }) {
        stderr.write_all(b"the relocation destination already has a Tapas-looking hook without ownership; no files were changed\n")?;
        return Ok(1);
    }
    let (old_after, remove_old) = if content_digest(&old_before) == owned.after_digest {
        if owned.before_existed {
            let Some(backup) = owned.backup_path.as_deref() else {
                stderr.write_all(b"the recorded Tapas hook is missing its restoration backup; relocation was not attempted\n")?;
                return Ok(1);
            };
            let Some(original) = read_optional(backup, MAX_CONFIG_BYTES)? else {
                stderr.write_all(b"the recorded Tapas restoration backup is missing; relocation was not attempted\n")?;
                return Ok(1);
            };
            (original, false)
        } else {
            (Vec::new(), true)
        }
    } else {
        match lossless::remove_hook(&old_before, location.target, &owned.entry) {
            Ok(lossless::RemoveResult::Removed(bytes)) => (bytes, false),
            Ok(lossless::RemoveResult::Missing | lossless::RemoveResult::Duplicate) | Err(()) => {
                stderr.write_all(b"the recorded Tapas hook was modified or duplicated; relocation was not attempted\n")?;
                return Ok(1);
            }
        }
    };
    let (destination_after, _) =
        match lossless::add_hook(destination_before, location.target, expected_entry) {
            Ok(result) => result,
            Err(()) => {
                stderr.write_all(
                    b"the relocation destination has an invalid or ambiguous hook configuration\n",
                )?;
                return Ok(1);
            }
        };
    if dry_run {
        writeln!(
            stdout,
            "[dry-run] would remove the Tapas hook from {}",
            owned.path.display()
        )?;
        writeln!(
            stdout,
            "[dry-run] would install the Tapas hook in {}",
            location.config_path.display()
        )?;
        stdout.write_all(b"[dry-run] would update tapas hook ownership\n")?;
        return Ok(0);
    }
    let old_mode = existing_mode(&owned.path, 0o600);
    let destination_mode = existing_mode(&location.config_path, 0o600);
    let destination_backup = write_unique_backup(&location.config_path, destination_before)?;
    let transaction = (|| {
        prepare_record_parent(&location.ownership_path)?;
        let ownership = hook_ownership_record(
            location.target,
            &location.config_path,
            expected_entry,
            &destination_after,
            destination_before.is_some(),
            destination_backup.as_deref(),
        );
        let mut transaction = Transaction::new();
        if remove_old {
            transaction.remove_file(&owned.path)?;
        } else {
            transaction.write(&owned.path, old_after, old_mode)?;
        }
        transaction.write(&location.config_path, destination_after, destination_mode)?;
        transaction.write(&location.ownership_path, record_bytes(&ownership), 0o600)?;
        Ok(transaction)
    })();
    let transaction = match transaction {
        Ok(transaction) => transaction,
        Err(error) => {
            if let Some(path) = destination_backup {
                let _ = fs::remove_file(path);
            }
            return Err(error);
        }
    };
    if let Err(failure) = transaction.commit() {
        if failure.rollback_failures.is_empty() {
            if let Some(path) = destination_backup {
                let _ = fs::remove_file(path);
            }
            return Err(failure.error);
        }
        return Err(io::Error::new(
            failure.error.kind(),
            format!(
                "hook relocation failed ({}); rollback also failed: {}. Recovery backup was retained.",
                failure.error,
                failure
                    .rollback_failures
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        ));
    }
    writeln!(
        stdout,
        "relocated Tapas hook from {} to {}",
        owned.path.display(),
        location.config_path.display()
    )?;
    stdout.write_all(b"ok\n")?;
    Ok(0)
}

fn warn_on_replacement(
    target: Target,
    owned_entry: Option<&Value>,
    expected_entry: &Value,
    executable: &Path,
    stderr: &mut dyn Write,
) -> io::Result<()> {
    if target == Target::Codex && owned_entry.is_some_and(|owned| owned != expected_entry) {
        let build_kind = if env!("TAPAS_BUILD_LABEL").contains("-dev.") {
            "development"
        } else {
            "stable"
        };
        writeln!(
            stderr,
            "warning: replacing the existing Tapas-owned Codex hook with the {build_kind} build {} ({})",
            env!("TAPAS_BUILD_LABEL"),
            executable.display()
        )?;
    }
    Ok(())
}

fn unsetup(
    location: &SetupLocation,
    dry_run: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> io::Result<i32> {
    unsetup_with_remove(location, dry_run, stdout, stderr, |path| {
        fs::remove_file(path)
    })
}

fn unsetup_with_remove(
    location: &SetupLocation,
    dry_run: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    remove_ownership: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<i32> {
    let SetupLocation {
        config_path,
        ownership_path,
        target,
    } = location;
    if reject_symlink(config_path, stderr)? || reject_symlink(ownership_path, stderr)? {
        return Ok(1);
    }
    let owned_value = match read_ownership(ownership_path)? {
        Ownership::Missing => {
            let existing = read_optional(config_path, MAX_CONFIG_BYTES)?;
            let existing = existing.unwrap_or_default();
            let hooks = lossless::tapas_hook_count(&existing, *target);
            // An unreadable file, such as JSON with comments, counts only when
            // it mentions the hook command.
            if hooks.is_err() && crate::filters::find_subslice(&existing, b"--hook-eval ").is_some()
            {
                writeln!(
                    stderr,
                    "{} is not valid JSON; no hook was removed",
                    config_path.display()
                )?;
                return Ok(1);
            }
            if hooks.is_ok_and(|count| count > 0) {
                stderr.write_all(
                    b"a Tapas-looking hook exists without valid ownership; no hook was removed\n",
                )?;
                return Ok(1);
            }
            stdout.write_all(b"not installed\n")?;
            return Ok(0);
        }
        Ownership::Modified => {
            stderr.write_all(b"tapas hook ownership record was modified; no hook was removed\n")?;
            return Ok(1);
        }
        Ownership::Valid(value) => value,
    };
    let owned_record = hook_ownership(&owned_value, *target);
    if owned_record.is_none()
        && matches!(owned_value.get(b"kind"), Some(Value::String(kind)) if kind == b"hook")
    {
        stderr.write_all(
            b"tapas hook ownership target or metadata was modified; no hook was removed\n",
        )?;
        return Ok(1);
    }
    let owned_entry = owned_record
        .as_ref()
        .map_or_else(|| owned_value.clone(), |record| record.entry.clone());
    let Some(existing) = read_optional(config_path, MAX_CONFIG_BYTES)? else {
        stderr.write_all(b"tapas-owned hook configuration is missing; no hook was removed\n")?;
        return Ok(1);
    };
    let (rendered, remove_config) = if let Some(record) = &owned_record {
        if content_digest(&existing) == record.after_digest {
            if record.before_existed {
                let Some(backup) = record.backup_path.as_deref() else {
                    stderr.write_all(b"tapas ownership is missing its restoration backup; configuration left untouched\n")?;
                    return Ok(1);
                };
                let Some(original) = read_optional(backup, MAX_CONFIG_BYTES)? else {
                    stderr.write_all(
                        b"tapas restoration backup is missing; configuration left untouched\n",
                    )?;
                    return Ok(1);
                };
                (original, false)
            } else {
                (Vec::new(), true)
            }
        } else {
            match lossless::remove_hook(&existing, *target, &owned_entry) {
                Ok(lossless::RemoveResult::Removed(bytes)) => (bytes, false),
                Ok(lossless::RemoveResult::Missing | lossless::RemoveResult::Duplicate)
                | Err(()) => {
                    stderr.write_all(b"tapas-owned hook entry was modified or removed; configuration left untouched; restore the exact owned entry or remove the modified hook and ownership record manually\n")?;
                    return Ok(1);
                }
            }
        }
    } else {
        match lossless::remove_hook(&existing, *target, &owned_entry) {
            Ok(lossless::RemoveResult::Removed(bytes)) => (bytes, false),
            Ok(lossless::RemoveResult::Missing | lossless::RemoveResult::Duplicate) | Err(()) => {
                stderr.write_all(b"tapas-owned hook entry was modified or removed; configuration left untouched; restore the exact owned entry or remove the modified hook and ownership record manually\n")?;
                return Ok(1);
            }
        }
    };
    if dry_run {
        writeln!(stdout, "[dry-run] would update {}", config_path.display())?;
        return Ok(0);
    }

    let original_mode = existing_mode(config_path, 0o600);
    ensure_unchanged(config_path, Some(existing.as_slice()), MAX_CONFIG_BYTES)?;
    let unsetup_backup = write_unique_backup(config_path, Some(&existing))?;
    let config_result = if remove_config {
        fs::remove_file(config_path)
    } else {
        write_atomic(config_path, &rendered, original_mode)
    };
    if let Err(error) = config_result {
        if let Some(path) = &unsetup_backup {
            let _ = fs::remove_file(path);
        }
        return Err(error);
    }
    if let Err(remove_error) = remove_ownership(ownership_path) {
        if let Err(rollback_error) = write_atomic(config_path, &existing, original_mode) {
            return Err(io::Error::new(
                rollback_error.kind(),
                format!(
                    "failed to remove ownership record ({remove_error}); settings rollback failed: {rollback_error}"
                ),
            ));
        }
        if let Some(path) = &unsetup_backup {
            let _ = fs::remove_file(path);
        }
        return Err(remove_error);
    }
    writeln!(stdout, "updated {}", config_path.display())?;
    stdout.write_all(b"ok\n")?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use std::fs::{self, Permissions};
    use std::io;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::sync::atomic::Ordering;

    use super::{SetupLock, configure, unsetup_with_remove, warn_on_replacement};
    use crate::setup::hooks::hook_entry;
    use crate::setup::ownership::write_ownership;
    use crate::setup::{Action, SetupLocation, TEMP_SEQUENCE, Target};

    #[test]
    fn codex_setup_warns_when_replacing_an_owned_hook() {
        let old = hook_entry(Target::Codex, b"/old/tapas --hook-eval codex");
        let expected = hook_entry(Target::Codex, b"/new/tapas --hook-eval codex");
        let mut stderr = Vec::new();
        warn_on_replacement(
            Target::Codex,
            Some(&old),
            &expected,
            Path::new("/new/tapas"),
            &mut stderr,
        )
        .unwrap();

        assert!(
            String::from_utf8_lossy(&stderr)
                .contains("replacing the existing Tapas-owned Codex hook")
        );
    }

    #[test]
    fn unsetup_rolls_back_settings_when_ownership_removal_fails() {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!(
            "tapas-unsetup-rollback-test-{}-{sequence}",
            std::process::id()
        ));
        let config_path = home.join(".claude/settings.json");
        let ownership_path = home.join(".tapas/setup/claude.owned");
        fs::create_dir_all(config_path.parent().unwrap()).unwrap();
        let original = concat!(
            "{\n",
            "  \"hooks\": {\"PreToolUse\": [{\"matcher\":\"Bash\",\"hooks\":[{\"type\":\"command\",\"command\":\"tapas-hook\",\"timeout\":10}]}]},\n",
            "  \"ratio\": 0.5\n",
            "}\n"
        )
        .as_bytes();
        fs::write(&config_path, original).unwrap();
        fs::set_permissions(&config_path, Permissions::from_mode(0o640)).unwrap();
        write_ownership(&ownership_path, &hook_entry(Target::Codex, b"tapas-hook")).unwrap();
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();

        let error = unsetup_with_remove(
            &SetupLocation {
                config_path: config_path.clone(),
                ownership_path: ownership_path.clone(),
                target: Target::Claude,
            },
            false,
            &mut stdout,
            &mut stderr,
            |_| {
                Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "injected ownership deletion failure",
                ))
            },
        )
        .unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read(&config_path).unwrap(), original);
        assert_eq!(
            fs::metadata(&config_path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert!(ownership_path.exists());
        assert!(stdout.is_empty());
        assert!(stderr.is_empty());
        fs::remove_dir_all(home).unwrap();
    }

    fn write_fake_executable(home: &Path, name: &str) -> std::path::PathBuf {
        let directory = home.join("bin");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join(name);
        fs::write(&path, b"#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn add_unrelated_note(config: &Path) {
        let input = fs::read(config).unwrap();
        let end = input.iter().rposition(|byte| *byte == b'}').unwrap();
        let mut edited = Vec::with_capacity(input.len() + 32);
        edited.extend_from_slice(&input[..end]);
        edited.extend_from_slice(b",\n  \"user_note\": \"keep me\"\n");
        edited.extend_from_slice(&input[end..]);
        fs::write(config, edited).unwrap();
    }

    #[test]
    fn executable_replacement_preserves_unrelated_settings_on_unsetup() {
        for (target, config_suffix, ownership_name) in [
            (Target::Claude, ".claude/settings.json", "claude.owned"),
            (Target::Codex, ".codex/hooks.json", "codex.owned"),
        ] {
            for preexisting in [false, true] {
                let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
                let home = std::env::temp_dir().join(format!(
                    "tapas-replacement-baseline-test-{}-{sequence}",
                    std::process::id()
                ));
                let config_path = home.join(config_suffix);
                let ownership_path = home.join(".tapas/setup").join(ownership_name);
                fs::create_dir_all(config_path.parent().unwrap()).unwrap();
                if preexisting {
                    fs::write(&config_path, b"{\n  \"ratio\": 0.5\n}\n").unwrap();
                }
                let executable_a = write_fake_executable(&home, "tapas-a");
                let executable_b = write_fake_executable(&home, "tapas-b");
                let location = SetupLocation {
                    config_path: config_path.clone(),
                    ownership_path: ownership_path.clone(),
                    target,
                };
                let mut stdout = Vec::new();
                let mut stderr = Vec::new();
                let context = format!("{ownership_name} preexisting={preexisting}");

                assert_eq!(
                    configure(
                        &location,
                        &executable_a,
                        Action::Setup,
                        false,
                        &mut stdout,
                        &mut stderr,
                    )
                    .unwrap(),
                    0,
                    "{context}: {}",
                    String::from_utf8_lossy(&stderr)
                );

                add_unrelated_note(&config_path);
                stdout.clear();
                stderr.clear();
                assert_eq!(
                    configure(
                        &location,
                        &executable_b,
                        Action::Setup,
                        false,
                        &mut stdout,
                        &mut stderr,
                    )
                    .unwrap(),
                    0,
                    "{context}: {}",
                    String::from_utf8_lossy(&stderr)
                );

                stdout.clear();
                stderr.clear();
                assert_eq!(
                    configure(
                        &location,
                        &executable_b,
                        Action::Unsetup,
                        false,
                        &mut stdout,
                        &mut stderr,
                    )
                    .unwrap(),
                    0,
                    "{context}: {}",
                    String::from_utf8_lossy(&stderr)
                );

                let restored = match fs::read(&config_path) {
                    Ok(bytes) => bytes,
                    Err(error) => panic!("{context} left no configuration: {error}"),
                };
                assert!(
                    restored
                        .windows(b"keep me".len())
                        .any(|part| part == b"keep me"),
                    "{context} lost unrelated settings: {}",
                    String::from_utf8_lossy(&restored)
                );
                assert!(
                    !restored
                        .windows(b"--hook-eval".len())
                        .any(|part| part == b"--hook-eval"),
                    "{context} left the hook behind: {}",
                    String::from_utf8_lossy(&restored)
                );
                if preexisting {
                    assert!(
                        restored.windows(b"0.5".len()).any(|part| part == b"0.5"),
                        "{context} lost preexisting content: {}",
                        String::from_utf8_lossy(&restored)
                    );
                }
                fs::remove_dir_all(home).unwrap();
            }
        }
    }

    #[test]
    fn failed_progress_output_still_records_ownership() {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!(
            "tapas-ownership-first-test-{}-{sequence}",
            std::process::id()
        ));
        let config_path = home.join(".claude/settings.json");
        let ownership_path = home.join(".tapas/setup/claude.owned");
        fs::create_dir_all(config_path.parent().unwrap()).unwrap();
        let executable = write_fake_executable(&home, "tapas");
        let location = SetupLocation {
            config_path: config_path.clone(),
            ownership_path: ownership_path.clone(),
            target: Target::Claude,
        };

        struct FailingWriter;
        impl std::io::Write for FailingWriter {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "broken pipe",
                ))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let result = configure(
            &location,
            &executable,
            Action::Setup,
            false,
            &mut FailingWriter,
            &mut Vec::new(),
        );
        assert!(result.is_err(), "the output failure should surface");

        // Configuration and ownership were committed before the failed progress
        // write, so a later unsetup can still remove the hook.
        assert!(ownership_path.exists(), "ownership was not recorded");
        assert!(
            fs::read(&config_path)
                .unwrap()
                .windows(b"--hook-eval".len())
                .any(|part| part == b"--hook-eval")
        );

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        assert_eq!(
            configure(
                &location,
                &executable,
                Action::Unsetup,
                false,
                &mut stdout,
                &mut stderr,
            )
            .unwrap(),
            0
        );
        assert!(
            !config_path.exists()
                || !fs::read(&config_path)
                    .unwrap()
                    .windows(b"--hook-eval".len())
                    .any(|part| part == b"--hook-eval")
        );
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn setup_lock_excludes_a_second_writer() {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!(
            "tapas-setup-lock-test-{}-{sequence}",
            std::process::id()
        ));
        let ownership_path = home.join(".tapas/setup/claude.owned");
        fs::create_dir_all(ownership_path.parent().unwrap()).unwrap();

        let first = SetupLock::acquire(&ownership_path).unwrap();
        assert!(
            SetupLock::try_acquire(&ownership_path).unwrap().is_none(),
            "a second writer acquired the lock"
        );
        drop(first);
        assert!(SetupLock::try_acquire(&ownership_path).unwrap().is_some());
        fs::remove_dir_all(home).unwrap();
    }
}
