use super::*;

pub(super) fn parse_harness_args<'a>(
    args: &[&'a str],
    dialect: HarnessDialect,
    selection: &mut CommandSelection<'a>,
) -> Result<(), String> {
    let mut index = 0;
    while index < args.len() {
        let argument = args[index];
        if dialect == HarnessDialect::Custom
            && argument != "--tags"
            && !argument.starts_with("--tags=")
        {
            return Err(format!(
                "custom harness uses unknown or unmodeled option `{argument}`"
            ));
        }
        if let Some((option, value)) = attached_harness_value(argument) {
            ensure_harness_option_allowed(dialect, option)?;
            record_harness_value(selection, option, value)?;
            index += 1;
            continue;
        }
        if is_harness_value_option(argument) {
            ensure_harness_option_allowed(dialect, argument)?;
            let value = required_value(args, index, argument, "libtest")?;
            record_harness_value(selection, argument, value)?;
            index += 2;
            continue;
        }
        match argument {
            "--exact" => set_flag(&mut selection.exact, "--exact", "libtest")?,
            "--ignored" => set_flag(&mut selection.ignored_only, "--ignored", "libtest")?,
            "--include-ignored" => set_flag(
                &mut selection.include_ignored,
                "--include-ignored",
                "libtest",
            )?,
            "--nocapture" => set_flag(&mut selection.nocapture, "--nocapture", "libtest")?,
            "--bench" | "--exclude-should-panic" => {
                return Err(format!(
                    "libtest command uses unmodeled harness selection mode `{argument}`"
                ));
            }
            "--logfile" | "-Z" => {
                return Err(format!(
                    "libtest command uses unmodeled harness output mode `{argument}`"
                ));
            }
            _ if argument.starts_with("--bench=")
                || argument.starts_with("--exclude-should-panic=") =>
            {
                return Err(format!(
                    "libtest command uses unmodeled harness selection mode `{argument}`"
                ));
            }
            _ if argument.starts_with("--logfile=")
                || (argument.starts_with("-Z") && argument.len() > 2) =>
            {
                return Err(format!(
                    "libtest command uses unmodeled harness output mode `{argument}`"
                ));
            }
            _ if argument.starts_with('-') => {
                return Err(format!(
                    "libtest command uses unknown or unmodeled harness option `{argument}`"
                ));
            }
            _ => record_filter(selection, argument, false)?,
        }
        index += 1;
    }
    Ok(())
}
