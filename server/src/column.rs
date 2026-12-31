use std::error::Error;
use std::str::FromStr;

use rusqlite::Row;
use rusqlite::types::Type;
use serde::de::DeserializeOwned;
use tlumach_sync::{Columns, Entry, Record, Timestamp, UserId};

pub fn parsed<T>(row: &Row<'_>, index: usize) -> rusqlite::Result<T>
where
    T: FromStr,
    T::Err: Error + Send + Sync + 'static,
{
    let text: String = row.get(index)?;
    text.parse()
        .map_err(|error| conversion_failure(index, Box::new(error)))
}

pub fn json<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    serde_json::from_str(&text).map_err(|error| conversion_failure(index, Box::new(error)))
}

pub fn record(row: &Row<'_>) -> rusqlite::Result<Record> {
    let columns = Columns {
        kind: parsed(row, 0)?,
        key: row.get(1)?,
        value: row.get(2)?,
    };
    Ok(Record {
        entry: Entry::from_columns(&columns)
            .map_err(|error| conversion_failure(2, Box::new(error)))?,
        author: UserId(row.get(3)?),
        at: Timestamp(row.get(4)?),
        rev: row.get(5)?,
    })
}

pub fn columns(entry: &Entry) -> rusqlite::Result<Columns> {
    entry
        .to_columns()
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
}

fn conversion_failure(index: usize, error: Box<dyn Error + Send + Sync>) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error)
}
