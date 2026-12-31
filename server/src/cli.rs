use std::collections::BTreeMap;
use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;

pub const USAGE: &str = "\
usage: tlumach-server <command> [--data DIR]

  init --public-host HOST[:PORT] --admin NAME
                                   create the data folder and its Admin; prints the Admin's
                                   connect key once
  serve --listen ADDR              run the sync server, as 127.0.0.1:8080
  new-key NAME                     print a new connect key for the person who lost theirs; the
                                   old one stops working
  import DIR                       add the projects the web app exported to DIR, the server stopped

The data folder is --data, else $TLUMACH_DATA, else the current folder.";

const OPTIONS: [&str; 4] = ["--data", "--public-host", "--admin", "--listen"];

#[derive(Debug)]
pub struct Invocation {
    pub data: PathBuf,
    pub command: Command,
}

#[derive(Debug)]
pub enum Command {
    Help,
    Init { public_host: String, admin: String },
    Serve { listen: SocketAddr },
    NewKey { name: String },
    Import { export: PathBuf },
}

pub fn parse(args: &[String]) -> Result<Invocation, String> {
    let mut options: BTreeMap<&str, &str> = BTreeMap::new();
    let mut words: Vec<&str> = Vec::new();
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        if OPTIONS.contains(&arg) {
            let value = args.next().ok_or(format!("{arg} needs a value"))?;
            options.insert(arg, value);
        } else if arg == "--help" || arg == "-h" {
            words = vec!["help"];
            break;
        } else if arg.starts_with('-') {
            return Err(format!("unknown option {arg}"));
        } else {
            words.push(arg);
        }
    }
    let required = |name: &str| {
        options
            .get(name)
            .map(|value| (*value).to_owned())
            .ok_or(format!("{name} is required"))
    };
    let command = match words.as_slice() {
        ["help"] => Command::Help,
        ["init"] => Command::Init {
            public_host: required("--public-host")?,
            admin: required("--admin")?,
        },
        ["serve"] => Command::Serve {
            listen: required("--listen")?
                .parse()
                .map_err(|_| "--listen takes an address as 127.0.0.1:8080".to_owned())?,
        },
        ["new-key", name] => Command::NewKey {
            name: (*name).to_owned(),
        },
        ["import", export] => Command::Import {
            export: PathBuf::from(export),
        },
        _ => return Err("unknown command".to_owned()),
    };
    let data = match options.get("--data") {
        Some(dir) => PathBuf::from(dir),
        None => env::var_os("TLUMACH_DATA").map_or_else(|| PathBuf::from("."), PathBuf::from),
    };
    Ok(Invocation { data, command })
}
