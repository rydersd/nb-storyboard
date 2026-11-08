use std::io::Write;

use clap::{Parser, error::ErrorKind};
use serde_json::json;
use storyboard_cli::{args::Cli, commands, ops_api};

fn main() {
    match Cli::try_parse() {
        Ok(cli) => {
            let pretty = cli.pretty;
            match commands::run(cli.command) {
                Ok(value) => print(value, pretty, 0),
                Err(error) => print(ops_api::map_error(error), pretty, 1),
            }
        }
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) =>
        {
            let _ = error.print();
        }
        Err(error) => print(
            ops_api::map_error(ops_api::validation(error.to_string())),
            false,
            2,
        ),
    };
}

fn print(value: serde_json::Value, pretty: bool, code: i32) {
    let encoded = if pretty { serde_json::to_string_pretty(&value) } else { serde_json::to_string(&value) }
        .unwrap_or_else(|error| json!({"error": {"kind": "serialization", "message": error.to_string(), "hint": "report this error"}}).to_string());
    let output = if code == 0 {
        &mut std::io::stdout() as &mut dyn Write
    } else {
        &mut std::io::stderr() as &mut dyn Write
    };
    let _ = writeln!(output, "{encoded}");
    if code != 0 {
        std::process::exit(code);
    }
}
