//! Tables, rows, secondary indexes, and atomic database transactions.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::btree::{Cmp, cmp_ok};
use crate::error::{Error, Result};
use crate::file::FileBackend;
use crate::kv::{Kv, Snapshot as KvSnapshot, UpdateMode};
use crate::record::{
    ColumnType, Record, Value, decode_key_values, decode_values, encode_key, encode_max,
    encode_values,
};

pub const META_PREFIX: u32 = 1;
pub const SCHEMA_PREFIX: u32 = 2;
pub const TABLE_PREFIX_MIN: u32 = 16;

pub const META_TABLE: &str = "@meta";
pub const SCHEMA_TABLE: &str = "@table";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableDef {
    pub name: String,
    pub types: Vec<ColumnType>,
    pub cols: Vec<String>,
    pub pkeys: usize,
    pub indexes: Vec<Vec<String>>,
    pub prefix: u32,
    pub index_prefixes: Vec<u32>,
}

impl TableDef {
    pub fn new(name: impl Into<String>, cols: Vec<(String, ColumnType)>, pkeys: usize) -> Self {
        let (cols, types): (Vec<_>, Vec<_>) = cols.into_iter().unzip();
        Self {
            name: name.into(),
            types,
            cols,
            pkeys,
            indexes: Vec::new(),
            prefix: 0,
            index_prefixes: Vec::new(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.name.is_empty() {
            return Err(Error::InvalidTableDef("table name is empty".into()));
        }
        if self.cols.is_empty() {
            return Err(Error::InvalidTableDef("table has no columns".into()));
        }
        if self.cols.len() != self.types.len() {
            return Err(Error::InvalidTableDef(
                "column names and types have different lengths".into(),
            ));
        }
        if self.pkeys == 0 || self.pkeys > self.cols.len() {
            return Err(Error::InvalidTableDef("invalid primary-key count".into()));
        }
        let mut seen = std::collections::HashSet::new();
        for col in &self.cols {
            if col.is_empty() {
                return Err(Error::InvalidTableDef("column name is empty".into()));
            }
            if !seen.insert(col) {
                return Err(Error::InvalidTableDef(format!("duplicate column: {col}")));
            }
        }
        for index in &self.indexes {
            if index.is_empty() {
                return Err(Error::InvalidTableDef("index has no columns".into()));
            }
            let mut index_seen = std::collections::HashSet::new();
            for col in index {
                if !seen.contains(col) {
                    return Err(Error::InvalidTableDef(format!(
                        "index uses unknown column: {col}"
                    )));
                }
                if !index_seen.insert(col) {
                    return Err(Error::InvalidTableDef(format!(
                        "index repeats column: {col}"
                    )));
                }
            }
            if index.len() > self.cols.len() {
                return Err(Error::InvalidTableDef("index has too many columns".into()));
            }
        }
        Ok(())
    }

    pub fn column_index(&self, col: &str) -> Option<usize> {
        self.cols.iter().position(|name| name == col)
    }

    pub fn column_type(&self, col: &str) -> Option<ColumnType> {
        self.column_index(col).map(|idx| self.types[idx])
    }
}

pub fn meta_table_def() -> TableDef {
    TableDef {
        name: META_TABLE.into(),
        types: vec![ColumnType::Bytes, ColumnType::Bytes],
        cols: vec!["key".into(), "val".into()],
        pkeys: 1,
        indexes: Vec::new(),
        prefix: META_PREFIX,
        index_prefixes: Vec::new(),
    }
}

pub fn schema_table_def() -> TableDef {
    TableDef {
        name: SCHEMA_TABLE.into(),
        types: vec![ColumnType::Bytes, ColumnType::Bytes],
        cols: vec!["name".into(), "def".into()],
        pkeys: 1,
        indexes: Vec::new(),
        prefix: SCHEMA_PREFIX,
        index_prefixes: Vec::new(),
    }
}

pub struct Database {
    pub kv: Kv,
    tables: HashMap<String, TableDef>,
}

impl Database {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            kv: Kv::open(path)?,
            tables: HashMap::new(),
        })
    }

    pub fn open_backend(file: Arc<dyn FileBackend>) -> Result<Self> {
        Ok(Self {
            kv: Kv::open_backend(file)?,
            tables: HashMap::new(),
        })
    }

    pub fn begin(&mut self) -> DbTx<'_> {
        self.tables.clear();
        let snapshot = self.kv.begin();
        DbTx {
            db: self,
            snapshot: Some(snapshot),
            done: false,
        }
    }

    pub fn create_table(&mut self, def: TableDef) -> Result<()> {
        self.tables.clear();
        let snapshot = self.kv.begin();
        match db_create_table(&mut self.kv, &mut self.tables, def) {
            Ok(()) => finish_auto(&mut self.kv, snapshot),
            Err(err) => {
                self.kv.abort(snapshot);
                Err(err)
            }
        }
    }

    pub fn get_table(&mut self, name: &str) -> Result<TableDef> {
        load_table(&mut self.tables, &mut self.kv, name)
    }

    pub fn get(&mut self, table: &str, rec: &mut Record) -> Result<bool> {
        let tdef = self.get_table(table)?;
        db_get(&self.kv, &tdef, rec)
    }

    pub fn scan(
        &mut self,
        table: &str,
        start: Option<&Record>,
        cmp1: Cmp,
        end: Option<&Record>,
        cmp2: Cmp,
    ) -> Result<Vec<Record>> {
        let tdef = self.get_table(table)?;
        db_scan(&self.kv, &tdef, start, cmp1, end, cmp2)
    }

    pub fn insert(&mut self, table: &str, rec: &Record) -> Result<bool> {
        self.set(table, rec, UpdateMode::InsertOnly)
    }

    pub fn update(&mut self, table: &str, rec: &Record) -> Result<bool> {
        self.set(table, rec, UpdateMode::UpdateOnly)
    }

    pub fn upsert(&mut self, table: &str, rec: &Record) -> Result<bool> {
        self.set(table, rec, UpdateMode::Upsert)
    }

    pub fn set(&mut self, table: &str, rec: &Record, mode: UpdateMode) -> Result<bool> {
        let tdef = self.get_table(table)?;
        let snapshot = self.kv.begin();
        match db_set(&mut self.kv, &tdef, rec, mode) {
            Ok(updated) => {
                finish_auto(&mut self.kv, snapshot)?;
                Ok(updated)
            }
            Err(err) => {
                self.kv.abort(snapshot);
                Err(err)
            }
        }
    }

    pub fn delete(&mut self, table: &str, rec: &Record) -> Result<bool> {
        let tdef = self.get_table(table)?;
        let snapshot = self.kv.begin();
        match db_delete(&mut self.kv, &tdef, rec) {
            Ok(deleted) => {
                finish_auto(&mut self.kv, snapshot)?;
                Ok(deleted)
            }
            Err(err) => {
                self.kv.abort(snapshot);
                Err(err)
            }
        }
    }

    pub fn get_table_def(&mut self, name: &str) -> Result<Option<TableDef>> {
        read_table_def(&self.kv, name)
    }
}

pub struct DbTx<'a> {
    db: &'a mut Database,
    snapshot: Option<KvSnapshot>,
    done: bool,
}

impl DbTx<'_> {
    pub fn create_table(&mut self, def: TableDef) -> Result<()> {
        db_create_table(&mut self.db.kv, &mut self.db.tables, def)
    }

    pub fn get_table(&mut self, name: &str) -> Result<TableDef> {
        load_table(&mut self.db.tables, &mut self.db.kv, name)
    }

    pub fn get(&mut self, table: &str, rec: &mut Record) -> Result<bool> {
        let tdef = self.get_table(table)?;
        db_get(&self.db.kv, &tdef, rec)
    }

    pub fn scan(
        &mut self,
        table: &str,
        start: Option<&Record>,
        cmp1: Cmp,
        end: Option<&Record>,
        cmp2: Cmp,
    ) -> Result<Vec<Record>> {
        let tdef = self.get_table(table)?;
        db_scan(&self.db.kv, &tdef, start, cmp1, end, cmp2)
    }

    pub fn insert(&mut self, table: &str, rec: &Record) -> Result<bool> {
        self.set(table, rec, UpdateMode::InsertOnly)
    }

    pub fn update(&mut self, table: &str, rec: &Record) -> Result<bool> {
        self.set(table, rec, UpdateMode::UpdateOnly)
    }

    pub fn upsert(&mut self, table: &str, rec: &Record) -> Result<bool> {
        self.set(table, rec, UpdateMode::Upsert)
    }

    pub fn set(&mut self, table: &str, rec: &Record, mode: UpdateMode) -> Result<bool> {
        let tdef = self.get_table(table)?;
        db_set(&mut self.db.kv, &tdef, rec, mode)
    }

    pub fn delete(&mut self, table: &str, rec: &Record) -> Result<bool> {
        let tdef = self.get_table(table)?;
        db_delete(&mut self.db.kv, &tdef, rec)
    }

    pub fn commit(mut self) -> Result<()> {
        self.done = true;
        let snapshot = self.snapshot.take().expect("transaction snapshot");
        let result = self.db.kv.commit();
        if result.is_err() && !self.db.kv.phase2_failed() {
            self.db.kv.abort(snapshot);
        }
        self.db.tables.clear();
        result
    }

    pub fn abort(mut self) {
        self.done = true;
        if let Some(snapshot) = self.snapshot.take() {
            self.db.kv.abort(snapshot);
        }
        self.db.tables.clear();
    }
}

impl Drop for DbTx<'_> {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        if let Some(snapshot) = self.snapshot.take() {
            self.db.kv.abort(snapshot);
        }
        self.db.tables.clear();
    }
}

fn finish_auto(kv: &mut Kv, snapshot: KvSnapshot) -> Result<()> {
    match kv.commit() {
        Ok(()) => Ok(()),
        Err(err) => {
            if !kv.phase2_failed() {
                kv.abort(snapshot);
            }
            Err(err)
        }
    }
}

fn load_table(tables: &mut HashMap<String, TableDef>, kv: &mut Kv, name: &str) -> Result<TableDef> {
    if name == META_TABLE {
        return Ok(meta_table_def());
    }
    if name == SCHEMA_TABLE {
        return Ok(schema_table_def());
    }
    if let Some(def) = tables.get(name) {
        return Ok(def.clone());
    }
    let def = read_table_def(kv, name)?.ok_or_else(|| Error::TableNotFound(name.into()))?;
    tables.insert(name.into(), def.clone());
    Ok(def)
}

fn db_get(kv: &Kv, tdef: &TableDef, rec: &mut Record) -> Result<bool> {
    let values = check_record(tdef, rec, tdef.pkeys)?;
    let key = encode_key(tdef.prefix, &values);
    let Some(data) = kv.get(&key)? else {
        return Ok(false);
    };
    let mut vals = values;
    vals.extend(decode_values(&data, &tdef.types[tdef.pkeys..])?);
    rec.cols = tdef.cols.clone();
    rec.vals = vals;
    Ok(true)
}

fn db_set(kv: &mut Kv, tdef: &TableDef, rec: &Record, mode: UpdateMode) -> Result<bool> {
    let values = check_record(tdef, rec, tdef.cols.len())?;
    let key = encode_key(tdef.prefix, &values[..tdef.pkeys]);
    let mut val = Vec::new();
    encode_values(&mut val, &values[tdef.pkeys..]);
    let result = kv.stage_update(&key, &val, mode)?;
    if result.updated {
        if let Some(old_val) = &result.old {
            let mut old_values = values[..tdef.pkeys].to_vec();
            old_values.extend(decode_values(old_val, &tdef.types[tdef.pkeys..])?);
            index_op(kv, tdef, &old_values, IndexOp::Delete)?;
        }
        index_op(kv, tdef, &values, IndexOp::Add)?;
    }
    Ok(result.updated)
}

fn db_delete(kv: &mut Kv, tdef: &TableDef, rec: &Record) -> Result<bool> {
    let values = check_record(tdef, rec, tdef.pkeys)?;
    let key = encode_key(tdef.prefix, &values);
    let Some(old_val) = kv.stage_delete(&key)? else {
        return Ok(false);
    };
    if !tdef.indexes.is_empty() {
        let mut old_values = values;
        old_values.extend(decode_values(&old_val, &tdef.types[tdef.pkeys..])?);
        index_op(kv, tdef, &old_values, IndexOp::Delete)?;
    }
    Ok(true)
}

fn db_scan(
    kv: &Kv,
    tdef: &TableDef,
    start: Option<&Record>,
    cmp1: Cmp,
    end: Option<&Record>,
    cmp2: Cmp,
) -> Result<Vec<Record>> {
    if let (Some(a), Some(b)) = (start, end)
        && a.cols != b.cols
    {
        return Err(Error::InvalidTableDef(
            "range start and end use different columns".into(),
        ));
    }
    let keys = start
        .map(|rec| rec.cols.clone())
        .or_else(|| end.map(|rec| rec.cols.clone()))
        .unwrap_or_default();
    let index_no = find_index(tdef, &keys)?;
    let (index_cols, prefix) = if index_no < 0 {
        (tdef.cols[..tdef.pkeys].to_vec(), tdef.prefix)
    } else {
        let idx = index_no as usize;
        (tdef.indexes[idx].clone(), tdef.index_prefixes[idx])
    };

    let (start_key, cmp1) = match start {
        Some(rec) => {
            let values = values_for_columns(tdef, rec, &keys)?;
            (
                encode_key_partial(prefix, &values, tdef, &index_cols, cmp1)?,
                cmp1,
            )
        }
        None => (prefix.to_be_bytes().to_vec(), Cmp::Ge),
    };
    let (end_key, cmp2) = match end {
        Some(rec) => {
            let values = values_for_columns(tdef, rec, &keys)?;
            (
                encode_key_partial(prefix, &values, tdef, &index_cols, cmp2)?,
                cmp2,
            )
        }
        None => {
            let mut key = prefix.to_be_bytes().to_vec();
            key.extend_from_slice(&[0xff; 32]);
            (key, Cmp::Le)
        }
    };

    let mut cursor = match kv.seek(&start_key, cmp1)? {
        Some(cursor) => cursor,
        None => return Ok(Vec::new()),
    };
    let forward = matches!(cmp1, Cmp::Ge | Cmp::Gt);
    let mut out = Vec::new();
    while cmp_ok(cursor.key(), cmp2, &end_key) {
        if index_no < 0 {
            out.push(decode_primary_row(tdef, cursor.key(), cursor.val())?);
        } else {
            out.push(decode_index_row(kv, tdef, index_no as usize, cursor.key())?);
        }
        if forward {
            kv.cursor_next(&mut cursor)?;
        } else {
            kv.cursor_prev(&mut cursor)?;
        }
        if !cursor.valid() {
            break;
        }
    }
    Ok(out)
}

fn decode_index_row(kv: &Kv, tdef: &TableDef, index_no: usize, key: &[u8]) -> Result<Record> {
    let index = &tdef.indexes[index_no];
    let types: Vec<ColumnType> = index
        .iter()
        .map(|col| {
            tdef.column_type(col)
                .ok_or_else(|| Error::InvalidTableDef(format!("unknown column: {col}")))
        })
        .collect::<Result<_>>()?;
    let values = decode_key_values(key, &types)?;
    let mut pk = Record::new();
    for col in &tdef.cols[..tdef.pkeys] {
        let pos = index
            .iter()
            .position(|name| name == col)
            .ok_or_else(|| Error::InvalidTableDef("index is missing a primary key".into()))?;
        pk.cols.push(col.clone());
        pk.vals.push(values[pos].clone());
    }
    if !db_get(kv, tdef, &mut pk)? {
        return Err(Error::Corrupted("index points to a missing row"));
    }
    Ok(pk)
}

fn db_create_table(
    kv: &mut Kv,
    tables: &mut HashMap<String, TableDef>,
    mut def: TableDef,
) -> Result<()> {
    def.validate()?;
    if read_table_def(kv, &def.name)?.is_some() {
        return Err(Error::DuplicateTable(def.name));
    }
    let mut normalized = Vec::with_capacity(def.indexes.len());
    for index in &def.indexes {
        normalized.push(check_index_keys(&def, index)?);
    }
    def.indexes = normalized;

    let next = read_next_prefix(kv)?.unwrap_or(TABLE_PREFIX_MIN);
    let next = next.max(TABLE_PREFIX_MIN);
    def.prefix = next;
    def.index_prefixes = (0..def.indexes.len())
        .map(|i| next + 1 + i as u32)
        .collect();
    let used = 1 + def.indexes.len() as u32;
    write_next_prefix(kv, next + used)?;
    write_table_def(kv, &def)?;
    tables.insert(def.name.clone(), def);
    Ok(())
}

fn index_op(kv: &mut Kv, tdef: &TableDef, values: &[Value], op: IndexOp) -> Result<()> {
    for (i, index) in tdef.indexes.iter().enumerate() {
        let mut vals = Vec::with_capacity(index.len());
        for col in index {
            let pos = tdef
                .column_index(col)
                .ok_or_else(|| Error::InvalidTableDef(format!("unknown column: {col}")))?;
            vals.push(values[pos].clone());
        }
        let key = encode_key(tdef.index_prefixes[i], &vals);
        match op {
            IndexOp::Add => {
                kv.stage_update(&key, &[], UpdateMode::Upsert)?;
            }
            IndexOp::Delete => {
                kv.stage_delete(&key)?;
            }
        }
    }
    Ok(())
}

enum IndexOp {
    Add,
    Delete,
}

fn check_index_keys(tdef: &TableDef, index: &[String]) -> Result<Vec<String>> {
    let mut out = index.to_vec();
    for col in &tdef.cols[..tdef.pkeys] {
        if !out.iter().any(|name| name == col) {
            out.push(col.clone());
        }
    }
    if out.len() > tdef.cols.len() {
        return Err(Error::InvalidTableDef("index has too many columns".into()));
    }
    Ok(out)
}

fn is_prefix(long: &[String], short: &[String]) -> bool {
    long.len() >= short.len() && long.iter().zip(short).all(|(a, b)| a == b)
}

fn find_index(tdef: &TableDef, keys: &[String]) -> Result<i32> {
    if keys.is_empty() {
        return Ok(-1);
    }
    let pk = &tdef.cols[..tdef.pkeys];
    if is_prefix(pk, keys) {
        return Ok(-1);
    }
    let mut winner: Option<usize> = None;
    for (i, index) in tdef.indexes.iter().enumerate() {
        if !is_prefix(index, keys) {
            continue;
        }
        if winner.is_none() || index.len() < tdef.indexes[winner.unwrap()].len() {
            winner = Some(i);
        }
    }
    winner
        .map(|i| i as i32)
        .ok_or_else(|| Error::InvalidTableDef("no index covers the range columns".into()))
}

fn values_for_columns(tdef: &TableDef, rec: &Record, cols: &[String]) -> Result<Vec<Value>> {
    if rec.cols.len() != cols.len() || rec.vals.len() != rec.cols.len() {
        return Err(Error::InvalidTableDef(
            "range key does not match the chosen index prefix".into(),
        ));
    }
    let mut out = Vec::with_capacity(cols.len());
    for (col, value) in rec.cols.iter().zip(&rec.vals) {
        let pos = cols
            .iter()
            .position(|name| name == col)
            .ok_or_else(|| Error::InvalidTableDef(format!("unknown range column: {col}")))?;
        let ty = tdef
            .column_type(col)
            .ok_or_else(|| Error::InvalidTableDef(format!("unknown column: {col}")))?;
        if !value.matches(ty) {
            return Err(Error::TypeMismatch {
                column: col.clone(),
                expected: ty.name(),
            });
        }
        if pos != out.len() {
            return Err(Error::InvalidTableDef(
                "range columns must follow the index order".into(),
            ));
        }
        out.push(value.clone());
    }
    Ok(out)
}

fn encode_key_partial(
    prefix: u32,
    values: &[Value],
    tdef: &TableDef,
    index_cols: &[String],
    cmp: Cmp,
) -> Result<Vec<u8>> {
    if values.len() > index_cols.len() {
        return Err(Error::InvalidTableDef("range key is too long".into()));
    }
    let mut out = prefix.to_be_bytes().to_vec();
    encode_values(&mut out, values);
    if matches!(cmp, Cmp::Gt | Cmp::Le) {
        for col in &index_cols[values.len()..] {
            let ty = tdef
                .column_type(col)
                .ok_or_else(|| Error::InvalidTableDef(format!("unknown column: {col}")))?;
            encode_max(&mut out, ty);
            if ty == ColumnType::Bytes {
                break;
            }
        }
    }
    Ok(out)
}

fn decode_primary_row(tdef: &TableDef, key: &[u8], val: &[u8]) -> Result<Record> {
    let mut vals = decode_key_values(key, &tdef.types[..tdef.pkeys])?;
    vals.extend(decode_values(val, &tdef.types[tdef.pkeys..])?);
    Ok(Record {
        cols: tdef.cols.clone(),
        vals,
    })
}

fn check_record(tdef: &TableDef, rec: &Record, n: usize) -> Result<Vec<Value>> {
    if rec.cols.len() != rec.vals.len() {
        return Err(Error::InvalidTableDef(
            "record has a different number of names and values".into(),
        ));
    }
    let mut provided: HashMap<&str, &Value> = HashMap::new();
    for (col, val) in rec.cols.iter().zip(&rec.vals) {
        if provided.insert(col.as_str(), val).is_some() {
            return Err(Error::UnexpectedColumn(col.clone()));
        }
    }
    let wanted = &tdef.cols[..n];
    for col in wanted {
        if !provided.contains_key(col.as_str()) {
            return Err(Error::MissingColumn(col.clone()));
        }
    }
    for col in provided.keys() {
        if !wanted.iter().any(|name| name.as_str() == *col) {
            return Err(Error::UnexpectedColumn((*col).to_owned()));
        }
    }

    let mut out = Vec::with_capacity(n);
    for (idx, col) in wanted.iter().enumerate() {
        let val = provided[col.as_str()];
        if !val.matches(tdef.types[idx]) {
            return Err(Error::TypeMismatch {
                column: col.clone(),
                expected: tdef.types[idx].name(),
            });
        }
        out.push(val.clone());
    }
    Ok(out)
}

fn read_next_prefix(kv: &Kv) -> Result<Option<u32>> {
    let key = encode_key(META_PREFIX, &[Value::Bytes(b"next_prefix".to_vec())]);
    let Some(val) = kv.get(&key)? else {
        return Ok(None);
    };
    if val.len() != 4 {
        return Err(Error::Corrupted("next_prefix is not 4 bytes"));
    }
    Ok(Some(u32::from_le_bytes(val.try_into().expect("4 bytes"))))
}

fn write_next_prefix(kv: &mut Kv, value: u32) -> Result<()> {
    let key = encode_key(META_PREFIX, &[Value::Bytes(b"next_prefix".to_vec())]);
    kv.stage_update(&key, &value.to_le_bytes(), UpdateMode::Upsert)?;
    Ok(())
}

fn read_table_def(kv: &Kv, name: &str) -> Result<Option<TableDef>> {
    let key = encode_key(SCHEMA_PREFIX, &[Value::Bytes(name.as_bytes().to_vec())]);
    let Some(val) = kv.get(&key)? else {
        return Ok(None);
    };
    Ok(Some(decode_table_def(&val)?))
}

fn write_table_def(kv: &mut Kv, def: &TableDef) -> Result<()> {
    let key = encode_key(SCHEMA_PREFIX, &[Value::Bytes(def.name.as_bytes().to_vec())]);
    let val = encode_table_def(def);
    kv.stage_update(&key, &val, UpdateMode::Upsert)?;
    Ok(())
}

pub fn encode_table_def(def: &TableDef) -> Vec<u8> {
    let mut out = Vec::new();
    put_str(&mut out, &def.name);
    put_u16(&mut out, def.types.len() as u16);
    for ty in &def.types {
        out.push(ty.as_u8());
    }
    put_u16(&mut out, def.cols.len() as u16);
    for col in &def.cols {
        put_str(&mut out, col);
    }
    put_u16(&mut out, def.pkeys as u16);
    put_u16(&mut out, def.indexes.len() as u16);
    for index in &def.indexes {
        put_u16(&mut out, index.len() as u16);
        for col in index {
            put_str(&mut out, col);
        }
    }
    put_u32(&mut out, def.prefix);
    put_u16(&mut out, def.index_prefixes.len() as u16);
    for prefix in &def.index_prefixes {
        put_u32(&mut out, *prefix);
    }
    out
}

pub fn decode_table_def(data: &[u8]) -> Result<TableDef> {
    let mut pos = 0usize;
    let name = get_str(data, &mut pos)?;
    let ntypes = get_u16(data, &mut pos)? as usize;
    let mut types = Vec::with_capacity(ntypes);
    for _ in 0..ntypes {
        if pos >= data.len() {
            return Err(Error::Corrupted("table definition is truncated"));
        }
        types.push(ColumnType::from_u8(data[pos])?);
        pos += 1;
    }
    let ncols = get_u16(data, &mut pos)? as usize;
    let mut cols = Vec::with_capacity(ncols);
    for _ in 0..ncols {
        cols.push(get_str(data, &mut pos)?);
    }
    let pkeys = get_u16(data, &mut pos)? as usize;
    let nindexes = get_u16(data, &mut pos)? as usize;
    let mut indexes = Vec::with_capacity(nindexes);
    for _ in 0..nindexes {
        let count = get_u16(data, &mut pos)? as usize;
        let mut index = Vec::with_capacity(count);
        for _ in 0..count {
            index.push(get_str(data, &mut pos)?);
        }
        indexes.push(index);
    }
    let prefix = get_u32(data, &mut pos)?;
    let nprefixes = get_u16(data, &mut pos)? as usize;
    let mut index_prefixes = Vec::with_capacity(nprefixes);
    for _ in 0..nprefixes {
        index_prefixes.push(get_u32(data, &mut pos)?);
    }
    let def = TableDef {
        name,
        types,
        cols,
        pkeys,
        indexes,
        prefix,
        index_prefixes,
    };
    def.validate()?;
    Ok(def)
}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_str(out: &mut Vec<u8>, value: &str) {
    put_u16(out, value.len() as u16);
    out.extend_from_slice(value.as_bytes());
}

fn get_u16(data: &[u8], pos: &mut usize) -> Result<u16> {
    if *pos + 2 > data.len() {
        return Err(Error::Corrupted("table definition is truncated"));
    }
    let value = u16::from_le_bytes(data[*pos..*pos + 2].try_into().expect("2 bytes"));
    *pos += 2;
    Ok(value)
}

fn get_u32(data: &[u8], pos: &mut usize) -> Result<u32> {
    if *pos + 4 > data.len() {
        return Err(Error::Corrupted("table definition is truncated"));
    }
    let value = u32::from_le_bytes(data[*pos..*pos + 4].try_into().expect("4 bytes"));
    *pos += 4;
    Ok(value)
}

fn get_str(data: &[u8], pos: &mut usize) -> Result<String> {
    let len = get_u16(data, pos)? as usize;
    if *pos + len > data.len() {
        return Err(Error::Corrupted("table definition is truncated"));
    }
    let value = String::from_utf8(data[*pos..*pos + len].to_vec())
        .map_err(|_| Error::Corrupted("table name or column is not UTF-8"))?;
    *pos += len;
    Ok(value)
}

/// Convenience helper used by tests and the SQL layer.
pub fn def_cols(cols: &[(&str, ColumnType)]) -> Vec<(String, ColumnType)> {
    cols.iter()
        .map(|(name, ty)| ((*name).to_owned(), *ty))
        .collect()
}
