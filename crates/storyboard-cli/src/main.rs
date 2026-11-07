use std::io::Write;

use clap::{Parser, error::ErrorKind};
use serde_json::json;
use storyboard_cli::{
    args::{Cli, Command},
    commands, mcp, ops_api,
};

fn main() {
    let result = match Cli::try_parse() {
        Ok(cli) => match cli.command {
            Command::Mcp { workspace } => {
                if let Err(error) = mcp::run(&workspace) {
                    let response = ops_api::map_api_error(error);
                    print_json(&response.body, response.exit_code);
                }
                return;
            }
            command => commands::run(command, cli.author),
        },
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) =>
        {
            let _ = error.print();
            return;
        }
        Err(error) => Err(ops_api::validation("arguments", error.to_string())),
    };
    match result {
        Ok(value) => print_json(&value, 0),
        Err(error) => {
            let response = ops_api::map_api_error(error);
            print_json(&response.body, response.exit_code);
        }
    }
}

fn print_json(value: &serde_json::Value, exit_code: i32) {
    let encoded = serde_json::to_string(value).unwrap_or_else(|error| {
        json!({ "error": { "kind": "serialization", "message": error.to_string() } }).to_string()
    });
    if exit_code == 0 {
        let _ = writeln!(std::io::stdout().lock(), "{encoded}");
    } else {
        let _ = writeln!(std::io::stderr().lock(), "{encoded}");
        std::process::exit(exit_code);
    }
}
