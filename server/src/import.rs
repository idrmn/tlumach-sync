use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use serde::Deserialize;
use tlumach_sync::{Answer, Entry, FileHash, ProjectId, Record, Role, UserId};

use crate::api::app;
use crate::changes::{self, Sender};
use crate::data;
use crate::people;

const MANIFEST: &str = "project.json";
const RECORDS: &str = "records.jsonl";
const ORIGINALS: &str = "files";

#[derive(Deserialize)]
struct Manifest {
    name: String,
    source_language: String,
    target_language: String,
    members: Vec<WebMember>,
    other_users: Vec<WebUser>,
}

#[derive(Deserialize)]
struct WebMember {
    web_id: u64,
    name: String,
    role: WebRole,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WebRole {
    Owner,
    Editor,
    Translator,
}

#[derive(Deserialize)]
struct WebUser {
    web_id: u64,
    name: String,
}

struct People {
    by_web_id: HashMap<u64, UserId>,
    created: Vec<String>,
}

struct Imported {
    project: ProjectId,
    people: People,
    records: BTreeMap<String, usize>,
}

pub fn run(data_dir: &Path, export: &Path) -> Result<()> {
    let (mut connection, _) = data::open(data_dir)?;
    let blobs = data::blobs(data_dir);
    let mut failed = 0;
    for folder in project_folders(export)? {
        match import(&mut connection, &blobs, &folder) {
            Ok(imported) => print_summary(&folder, &imported),
            Err(error) => {
                eprintln!("{}: not imported: {error:#}", folder.display());
                failed += 1;
            }
        }
    }
    if failed > 0 {
        bail!("{failed} project folders were not imported");
    }
    Ok(())
}

fn project_folders(export: &Path) -> Result<Vec<PathBuf>> {
    let mut folders = Vec::new();
    for entry in
        fs::read_dir(export).with_context(|| format!("cannot read {}", export.display()))?
    {
        let path = entry?.path();
        if path.join(MANIFEST).is_file() {
            folders.push(path);
        }
    }
    if folders.is_empty() {
        bail!("{} has no folder with a {MANIFEST}", export.display());
    }
    folders.sort();
    Ok(folders)
}

fn import(connection: &mut Connection, blobs: &Path, folder: &Path) -> Result<Imported> {
    let manifest: Manifest = serde_json::from_slice(&fs::read(folder.join(MANIFEST))?)
        .with_context(|| format!("cannot read {MANIFEST}"))?;
    let request = people::project_request(
        &manifest.name,
        &manifest.source_language,
        &manifest.target_language,
    )
    .with_context(|| format!("{MANIFEST} needs a name and both languages"))?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let project = people::insert_project(
        &transaction,
        &request.name,
        &request.source_language,
        &request.target_language,
    )?;
    let people = add_people(&transaction, project, &manifest)?;
    let stored = blobs.join(project.0.to_string());
    let saved = store_originals(&folder.join(ORIGINALS), &stored).and_then(|()| {
        let records = add_records(&transaction, project, &people, blobs, &folder.join(RECORDS))?;
        transaction.commit()?;
        Ok(records)
    });
    match saved {
        Ok(records) => Ok(Imported {
            project,
            people,
            records,
        }),
        Err(error) => {
            let _ = fs::remove_dir_all(&stored);
            Err(error)
        }
    }
}

fn add_people(connection: &Connection, project: ProjectId, manifest: &Manifest) -> Result<People> {
    let mut people = People {
        by_web_id: HashMap::new(),
        created: Vec::new(),
    };
    for member in &manifest.members {
        let id = person(connection, &member.name, &mut people.created)?;
        match member.role {
            WebRole::Owner => people::make_lead(connection, id)?,
            WebRole::Editor => people::set_member(connection, project, id, Role::Editor)?,
            WebRole::Translator => people::set_member(connection, project, id, Role::Translator)?,
        }
        people.by_web_id.insert(member.web_id, id);
    }
    for user in &manifest.other_users {
        let id = person(connection, &user.name, &mut people.created)?;
        people.by_web_id.insert(user.web_id, id);
    }
    Ok(people)
}

fn person(connection: &Connection, name: &str, created: &mut Vec<String>) -> Result<UserId> {
    let name = name.trim();
    if name.is_empty() {
        bail!("{MANIFEST} has a person with no name");
    }
    if let Some(id) = people::person_named(connection, name)? {
        return Ok(id);
    }
    created.push(name.to_owned());
    people::insert_person(connection, name, None)
}

fn add_records(
    transaction: &Transaction<'_>,
    project: ProjectId,
    people: &People,
    blobs: &Path,
    file: &Path,
) -> Result<BTreeMap<String, usize>> {
    let reader =
        BufReader::new(File::open(file).with_context(|| format!("cannot open {RECORDS}"))?);
    let sender = |user: UserId| Sender {
        project,
        user,
        role: Role::Admin,
        now: app::now(),
        blobs,
    };
    let mut counts = BTreeMap::new();
    for (index, line) in reader.lines().enumerate() {
        let place = || format!("{RECORDS} line {}", index + 1);
        let record = server_ids(serde_json::from_str(&line?).with_context(place)?, people)
            .with_context(place)?;
        let kind = record.entry.kind().to_string();
        match changes::take(transaction, &sender(record.author), record)? {
            Answer::Taken { .. } => *counts.entry(kind).or_insert(0) += 1,
            Answer::PullFirst => bail!("{}: this key is there twice", place()),
            Answer::Refused { reason } => bail!("{}: refused: {reason}", place()),
        }
    }
    Ok(counts)
}

fn server_ids(mut record: Record, people: &People) -> Result<Record> {
    record.author = people.id(record.author)?;
    if let Entry::Comment {
        value: Some(comment),
        ..
    } = &mut record.entry
    {
        comment.mentions = people.ids(&comment.mentions)?;
    }
    Ok(record)
}

impl People {
    fn id(&self, web_id: UserId) -> Result<UserId> {
        self.by_web_id
            .get(&web_id.0)
            .copied()
            .with_context(|| format!("web user {} is not in {MANIFEST}", web_id.0))
    }

    fn ids(&self, web_ids: &[UserId]) -> Result<Vec<UserId>> {
        web_ids.iter().map(|web_id| self.id(*web_id)).collect()
    }
}

fn store_originals(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from).with_context(|| format!("cannot read {ORIGINALS}"))? {
        let entry = entry?;
        let name = entry.file_name();
        let content = fs::read(entry.path())?;
        if name.to_str() != Some(FileHash::of(&content).to_string().as_str()) {
            bail!("{ORIGINALS}/{} is not named by its SHA-384", name.display());
        }
        fs::write(to.join(&name), &content)?;
    }
    Ok(())
}

fn print_summary(folder: &Path, imported: &Imported) {
    println!(
        "{}: project {}, {} people",
        folder.display(),
        imported.project.0,
        imported.people.by_web_id.len()
    );
    if !imported.people.created.is_empty() {
        println!(
            "  new people, with no key until New key in the app or `new-key` makes one: {}",
            imported.people.created.join(", ")
        );
    }
    for (kind, count) in &imported.records {
        println!("  {kind}: {count}");
    }
}
