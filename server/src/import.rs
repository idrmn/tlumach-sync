use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, anyhow, bail};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use serde::Deserialize;
use serde_json::Value;
use tlumach_sync::{FileHash, Id, Op, OpKind, ProjectId, Role, Timestamp, UserId};

use crate::api::app;
use crate::api::ops;
use crate::data;
use crate::people;

const MANIFEST: &str = "project.json";
const OPS: &str = "ops.jsonl";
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

#[derive(Deserialize)]
struct Line {
    id: Id,
    author: u64,
    at: Timestamp,
    kind: Value,
}

struct People {
    by_web_id: HashMap<u64, UserId>,
    created: Vec<String>,
}

struct Imported {
    project: ProjectId,
    people: People,
    ops: BTreeMap<String, usize>,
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
    let originals = original_hashes(&folder.join(ORIGINALS))?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let project = people::insert_project(
        &transaction,
        &request.name,
        &request.source_language,
        &request.target_language,
    )?;
    let people = add_people(&transaction, project, &manifest)?;
    let ops = add_ops(
        &transaction,
        project,
        &people,
        &originals,
        &folder.join(OPS),
    )?;
    let stored = blobs.join(project.0.to_string());
    let saved = store_originals(&folder.join(ORIGINALS), &stored, &originals)
        .and_then(|()| Ok(transaction.commit()?));
    if let Err(error) = saved {
        let _ = fs::remove_dir_all(&stored);
        return Err(error);
    }
    Ok(Imported {
        project,
        people,
        ops,
    })
}

fn original_hashes(dir: &Path) -> Result<HashSet<FileHash>> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(HashSet::new());
    };
    let mut hashes = HashSet::new();
    for entry in entries {
        let name = entry?.file_name();
        let name = name.to_string_lossy();
        let hash = name
            .parse()
            .map_err(|_| anyhow!("{ORIGINALS}/{name} is not named by its SHA-384"))?;
        hashes.insert(hash);
    }
    Ok(hashes)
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

fn add_ops(
    transaction: &Transaction<'_>,
    project: ProjectId,
    people: &People,
    originals: &HashSet<FileHash>,
    file: &Path,
) -> Result<BTreeMap<String, usize>> {
    let reader = BufReader::new(File::open(file).with_context(|| format!("cannot open {OPS}"))?);
    let now = app::now();
    let mut counts = BTreeMap::new();
    for (index, line) in reader.lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let kind = add_op(transaction, project, people, originals, now, &line)
            .with_context(|| format!("{OPS} line {}", index + 1))?;
        *counts.entry(kind).or_insert(0) += 1;
    }
    Ok(counts)
}

fn add_op(
    transaction: &Transaction<'_>,
    project: ProjectId,
    people: &People,
    originals: &HashSet<FileHash>,
    now: Timestamp,
    line: &str,
) -> Result<String> {
    let line: Line = serde_json::from_str(line)?;
    let name = line.kind["type"]
        .as_str()
        .context("the kind has no type")?
        .to_owned();
    let kind = server_ids(serde_json::from_value(line.kind)?, people)?;
    if let OpKind::FileAdded { original, .. } | OpKind::FileReplaced { original, .. } = &kind
        && !originals.contains(original)
    {
        bail!("{ORIGINALS}/{original} is missing");
    }
    let op = Op {
        id: line.id,
        project,
        author: people.id(UserId(line.author))?,
        at: line.at.min(now),
        kind,
    };
    // Checked as the Admin: web roles allowed the op and differ from the app's.
    if let Some(reason) = ops::refusal(transaction, Role::Admin, &op)? {
        bail!("refused: {reason}");
    }
    ops::append(transaction, &op)?;
    Ok(name)
}

fn server_ids(kind: OpKind, people: &People) -> Result<OpKind> {
    Ok(match kind {
        OpKind::CommentAdded {
            segment,
            text,
            mentions,
        } => OpKind::CommentAdded {
            segment,
            text,
            mentions: people.ids(&mentions)?,
        },
        other => other,
    })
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

fn store_originals(from: &Path, to: &Path, hashes: &HashSet<FileHash>) -> Result<()> {
    fs::create_dir_all(to)?;
    for hash in hashes {
        let name = hash.to_string();
        let content = fs::read(from.join(&name))?;
        if FileHash::of(&content) != *hash {
            bail!("{ORIGINALS}/{name} does not have the SHA-384 of its name");
        }
        let partial = to.join(format!("{name}.part"));
        fs::write(&partial, &content)?;
        fs::rename(&partial, to.join(&name))?;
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
    for (kind, count) in &imported.ops {
        println!("  {kind}: {count}");
    }
}
