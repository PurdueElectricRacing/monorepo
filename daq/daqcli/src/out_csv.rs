use std::{path, process};

pub fn run(
    logs_dir: &path::Path,
    output_dir: &path::Path,
    prefix: &str,
    superdbc_path: &path::Path,
) -> process::ExitCode {
    let database = match daqstore::superdbc::load(superdbc_path) {
        Ok(database) => database,
        Err(error) => {
            log::error!(
                "SuperDBC load failed ({}): {error}",
                superdbc_path.display()
            );
            return process::ExitCode::FAILURE;
        }
    };

    match daqstore::log_parse::parse_logs_dir_to_tables(logs_dir, output_dir, prefix, &database) {
        Ok(()) => process::ExitCode::SUCCESS,
        Err(e) => {
            log::error!("log parsing failed: {e}");
            process::ExitCode::FAILURE
        }
    }
}
