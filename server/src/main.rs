mod api;
mod changes;
mod cli;
mod column;
mod data;
mod import;
mod people;

use std::env;
use std::process::ExitCode;

use crate::cli::Command;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let invocation = match cli::parse(&args) {
        Ok(invocation) => invocation,
        Err(problem) => {
            eprintln!("{problem}\n\n{}", cli::USAGE);
            return ExitCode::from(2);
        }
    };
    let result = match invocation.command {
        Command::Help => {
            println!("{}", cli::USAGE);
            Ok(())
        }
        Command::Init { public_host, admin } => {
            people::init(&invocation.data, &public_host, &admin)
        }
        Command::Serve { listen } => api::serve(&invocation.data, listen),
        Command::NewKey { name } => people::print_new_key(&invocation.data, &name),
        Command::Import { export } => import::run(&invocation.data, &export),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}
