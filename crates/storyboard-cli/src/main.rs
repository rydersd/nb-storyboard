use std::io::Write;

use clap::{Parser, error::ErrorKind};
use serde_json::json;
use storyboard_cli::{args::Cli, commands, ops_api};

fn main() {
    match Cli::try_parse() {
        Ok(cli) => {
            let pretty = cli.pretty;
            let is_show = matches!(cli.command, storyboard_cli::args::Command::Show(_));
            match commands::run(cli.command) {
                Ok(value) => print(value, pretty, is_show, 0),
                Err(error) => print(ops_api::map_error(error), pretty, false, 1),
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
        Err(error) => {
            let message = error.to_string();
            let mapped = if message.contains("--base-version") {
                ops_api::ApiError::MissingBaseVersion
            } else {
                ops_api::validation(message)
            };
            print(ops_api::map_error(mapped), false, false, 2)
        }
    };
}

fn print(value: serde_json::Value, pretty: bool, is_show: bool, code: i32) {
    let encoded = if pretty && is_show {
        ops_api::pretty_show(&value)
    } else {
        let result = if pretty {
            serde_json::to_string_pretty(&value)
        } else {
            serde_json::to_string(&value)
        };
        result.unwrap_or_else(|error| json!({"error": {"kind": "serialization", "message": error.to_string(), "hint": "report this error"}}).to_string())
    };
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
