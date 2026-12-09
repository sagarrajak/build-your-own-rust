//! Statement execution and expression evaluation.

use crate::btree::Cmp;
use crate::error::{Error, Result};
use crate::query::{
    BinaryOp, Delete, Expr, Insert, InsertMode, ScanOptions, Select, Statement, UnaryOp, Update,
    parse,
};
use crate::record::{Record, Value};
use crate::table::{Database, DbTx, TableDef};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryResult {
    Ok,
    Inserted(usize),
    Updated(usize),
    Deleted(usize),
    Rows {
        columns: Vec<String>,
        rows: Vec<Vec<Value>>,
    },
}

impl QueryResult {
    pub fn render(&self) -> String {
        match self {
            QueryResult::Ok => "ok".into(),
            QueryResult::Inserted(n) => format!("{n} row(s) inserted"),
            QueryResult::Updated(n) => format!("{n} row(s) updated"),
            QueryResult::Deleted(n) => format!("{n} row(s) deleted"),
            QueryResult::Rows { columns, rows } => render_rows(columns, rows),
        }
    }
}

pub fn execute(db: &mut Database, sql: &str) -> Result<QueryResult> {
    let stmt = parse(sql)?;
    match stmt {
        Statement::Select(select) => execute_select(db, &select),
        Statement::CreateTable(def) => {
            let mut tx = db.begin();
            tx.create_table(def)?;
            tx.commit()?;
            Ok(QueryResult::Ok)
        }
        Statement::Insert(insert) => run_dml(db, |tx| execute_insert(tx, &insert)),
        Statement::Update(update) => run_dml(db, |tx| execute_update(tx, &update)),
        Statement::Delete(delete) => run_dml(db, |tx| execute_delete(tx, &delete)),
    }
}

impl Database {
    pub fn execute(&mut self, sql: &str) -> Result<QueryResult> {
        execute(self, sql)
    }
}

fn run_dml(
    db: &mut Database,
    f: impl FnOnce(&mut DbTx) -> Result<QueryResult>,
) -> Result<QueryResult> {
    let mut tx = db.begin();
    let result = f(&mut tx)?;
    tx.commit()?;
    Ok(result)
}

fn execute_select(db: &Database, select: &Select) -> Result<QueryResult> {
    let tdef = db.get_table(&select.table)?;
    for expr in &select.output {
        validate_expr(&tdef, expr)?;
    }
    validate_scan(&tdef, &select.scan)?;
    let records = collect_rows(db, &select.table, &select.scan)?;
    let mut columns = Vec::new();
    let mut rows = Vec::new();

    for record in &records {
        let mut values = Vec::new();
        for (idx, expr) in select.output.iter().enumerate() {
            match expr {
                Expr::Star => {
                    if select.output.len() != 1 {
                        return Err(Error::Query("`*` must be the only select item".into()));
                    }
                    columns = tdef.cols.clone();
                    values = record.vals.clone();
                }
                other => {
                    if columns.len() <= idx {
                        let name = select.names[idx]
                            .clone()
                            .or_else(|| match other {
                                Expr::Column(col) => Some(col.clone()),
                                _ => Some(format!("col{}", idx + 1)),
                            })
                            .unwrap_or_else(|| format!("col{}", idx + 1));
                        columns.push(name);
                    }
                    values.push(eval(other, Some(record))?);
                }
            }
        }
        rows.push(values);
    }
    if rows.is_empty() && columns.is_empty() {
        if select.output.len() == 1 && matches!(select.output[0], Expr::Star) {
            columns = tdef.cols.clone();
        } else {
            columns = select
                .output
                .iter()
                .enumerate()
                .map(|(idx, expr)| match expr {
                    Expr::Star => "*".into(),
                    Expr::Column(col) => col.clone(),
                    _ => select.names[idx]
                        .clone()
                        .unwrap_or_else(|| format!("col{}", idx + 1)),
                })
                .collect();
        }
    }
    Ok(QueryResult::Rows { columns, rows })
}

fn execute_insert(tx: &mut DbTx, insert: &Insert) -> Result<QueryResult> {
    let tdef = tx.get_table(&insert.table)?;
    let mut count = 0usize;
    for row in &insert.rows {
        let columns = insert.columns.clone().unwrap_or_else(|| tdef.cols.clone());
        if columns.len() != row.len() {
            return Err(Error::Query(
                "column count does not match value count".into(),
            ));
        }
        let mut rec = Record::new();
        for (col, expr) in columns.iter().zip(row) {
            let value = eval(expr, None)?;
            rec.push(col.clone(), value);
        }
        let changed = match insert.mode {
            InsertMode::InsertOnly => tx.insert(&insert.table, &rec)?,
            InsertMode::UpdateOnly => tx.update(&insert.table, &rec)?,
            InsertMode::Upsert => tx.upsert(&insert.table, &rec)?,
        };
        if changed {
            count += 1;
        }
    }
    Ok(QueryResult::Inserted(count))
}

fn execute_update(tx: &mut DbTx, update: &Update) -> Result<QueryResult> {
    let tdef = tx.get_table(&update.table)?;
    validate_scan(&tdef, &update.scan)?;
    for (col, expr) in &update.assignments {
        if tdef.column_index(col).is_none() {
            return Err(Error::Query(format!("unknown column: {col}")));
        }
        validate_expr(&tdef, expr)?;
    }
    let records = collect_rows(tx, &update.table, &update.scan)?;
    let mut count = 0usize;
    for record in records {
        let mut new = record.clone();
        for (col, expr) in &update.assignments {
            let idx = tdef
                .column_index(col)
                .ok_or_else(|| Error::Query(format!("unknown column: {col}")))?;
            new.vals[idx] = eval(expr, Some(&record))?;
        }
        if tx.update(&update.table, &new)? {
            count += 1;
        }
    }
    Ok(QueryResult::Updated(count))
}

fn execute_delete(tx: &mut DbTx, delete: &Delete) -> Result<QueryResult> {
    let tdef = tx.get_table(&delete.table)?;
    validate_scan(&tdef, &delete.scan)?;
    let records = collect_rows(tx, &delete.table, &delete.scan)?;
    let mut count = 0usize;
    for record in records {
        let mut key = Record::new();
        for col in &tdef.cols[..tdef.pkeys] {
            let idx = tdef
                .column_index(col)
                .ok_or_else(|| Error::Query(format!("unknown column: {col}")))?;
            key.push(col.clone(), record.vals[idx].clone());
        }
        if tx.delete(&delete.table, &key)? {
            count += 1;
        }
    }
    Ok(QueryResult::Deleted(count))
}

trait ReadSource {
    fn scan_range(
        &self,
        table: &str,
        start: Option<&Record>,
        cmp1: Cmp,
        end: Option<&Record>,
        cmp2: Cmp,
    ) -> Result<Vec<Record>>;
}

impl ReadSource for Database {
    fn scan_range(
        &self,
        table: &str,
        start: Option<&Record>,
        cmp1: Cmp,
        end: Option<&Record>,
        cmp2: Cmp,
    ) -> Result<Vec<Record>> {
        self.scan(table, start, cmp1, end, cmp2)
    }
}

impl ReadSource for DbTx<'_> {
    fn scan_range(
        &self,
        table: &str,
        start: Option<&Record>,
        cmp1: Cmp,
        end: Option<&Record>,
        cmp2: Cmp,
    ) -> Result<Vec<Record>> {
        self.scan(table, start, cmp1, end, cmp2)
    }
}

fn collect_rows(
    source: &impl ReadSource,
    table: &str,
    options: &ScanOptions,
) -> Result<Vec<Record>> {
    let (start, cmp1, end, cmp2) = range_from_index(&options.index)?;
    let mut rows = source.scan_range(table, start.as_ref(), cmp1, end.as_ref(), cmp2)?;
    if let Some(filter) = &options.filter {
        let mut filtered = Vec::with_capacity(rows.len());
        for row in rows {
            if truthy(&eval(filter, Some(&row))?)? {
                filtered.push(row);
            }
        }
        rows = filtered;
    }
    let offset = options.offset.min(rows.len());
    let end = options
        .limit
        .map(|limit| offset.saturating_add(limit).min(rows.len()))
        .unwrap_or(rows.len());
    Ok(rows[offset..end].to_vec())
}

fn range_from_index(conditions: &[Expr]) -> Result<(Option<Record>, Cmp, Option<Record>, Cmp)> {
    if conditions.is_empty() {
        return Ok((None, Cmp::Ge, None, Cmp::Le));
    }
    let mut lower: Option<(Record, Cmp)> = None;
    let mut upper: Option<(Record, Cmp)> = None;
    let mut equal: Option<Record> = None;

    for condition in conditions {
        let Expr::Binary(op, left, right) = condition else {
            return Err(Error::Query("INDEX BY expects a comparison".into()));
        };
        let cols = columns_of(left)?;
        let vals = eval_tuple(right)?;
        if cols.len() != vals.len() {
            return Err(Error::Query(
                "index key has a different number of columns and values".into(),
            ));
        }
        let rec = Record { cols, vals };
        match op {
            BinaryOp::Eq => {
                if equal.replace(rec).is_some() {
                    return Err(Error::Query("multiple equality conditions".into()));
                }
            }
            BinaryOp::Gt => set_lower(&mut lower, rec, Cmp::Gt)?,
            BinaryOp::Ge => set_lower(&mut lower, rec, Cmp::Ge)?,
            BinaryOp::Lt => set_upper(&mut upper, rec, Cmp::Lt)?,
            BinaryOp::Le => set_upper(&mut upper, rec, Cmp::Le)?,
            _ => return Err(Error::Query("INDEX BY expects a comparison".into())),
        }
    }

    if let Some(rec) = equal {
        return Ok((Some(rec.clone()), Cmp::Ge, Some(rec), Cmp::Le));
    }
    let (start, cmp1) = match lower {
        Some((rec, cmp)) => (Some(rec), cmp),
        None => (None, Cmp::Ge),
    };
    let (end, cmp2) = match upper {
        Some((rec, cmp)) => (Some(rec), cmp),
        None => (None, Cmp::Le),
    };
    Ok((start, cmp1, end, cmp2))
}

fn set_lower(slot: &mut Option<(Record, Cmp)>, rec: Record, cmp: Cmp) -> Result<()> {
    if slot.is_some() {
        return Err(Error::Query("multiple lower-bound conditions".into()));
    }
    *slot = Some((rec, cmp));
    Ok(())
}

fn set_upper(slot: &mut Option<(Record, Cmp)>, rec: Record, cmp: Cmp) -> Result<()> {
    if slot.is_some() {
        return Err(Error::Query("multiple upper-bound conditions".into()));
    }
    *slot = Some((rec, cmp));
    Ok(())
}

fn validate_scan(tdef: &TableDef, options: &ScanOptions) -> Result<()> {
    for condition in &options.index {
        validate_expr(tdef, condition)?;
    }
    if let Some(filter) = &options.filter {
        validate_expr(tdef, filter)?;
    }
    Ok(())
}

fn validate_expr(tdef: &TableDef, expr: &Expr) -> Result<()> {
    match expr {
        Expr::Column(name) => {
            if tdef.column_index(name).is_none() {
                return Err(Error::Query(format!("unknown column: {name}")));
            }
        }
        Expr::Unary(_, value) => validate_expr(tdef, value)?,
        Expr::Binary(_, left, right) => {
            validate_expr(tdef, left)?;
            validate_expr(tdef, right)?;
        }
        Expr::Tuple(items) => {
            for item in items {
                validate_expr(tdef, item)?;
            }
        }
        Expr::Int(_) | Expr::Str(_) | Expr::Star => {}
    }
    Ok(())
}

fn columns_of(expr: &Expr) -> Result<Vec<String>> {
    match expr {
        Expr::Column(col) => Ok(vec![col.clone()]),
        Expr::Tuple(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let Expr::Column(col) = item else {
                    return Err(Error::Query("index keys must be columns".into()));
                };
                out.push(col.clone());
            }
            if out.is_empty() {
                return Err(Error::Query("empty index key".into()));
            }
            Ok(out)
        }
        _ => Err(Error::Query("index keys must be columns".into())),
    }
}

fn eval_tuple(expr: &Expr) -> Result<Vec<Value>> {
    match expr {
        Expr::Tuple(items) => items.iter().map(|item| eval(item, None)).collect(),
        other => Ok(vec![eval(other, None)?]),
    }
}

pub fn eval(expr: &Expr, env: Option<&Record>) -> Result<Value> {
    match expr {
        Expr::Int(value) => Ok(Value::Int64(*value)),
        Expr::Str(value) => Ok(Value::Bytes(value.clone())),
        Expr::Column(name) => {
            let Some(record) = env else {
                return Err(Error::Query(format!(
                    "column `{name}` is not available here"
                )));
            };
            record
                .get(name)
                .cloned()
                .ok_or_else(|| Error::Query(format!("unknown column: {name}")))
        }
        Expr::Star => Err(Error::Query("`*` is only valid in SELECT".into())),
        Expr::Unary(op, value) => {
            let value = eval(value, env)?;
            match op {
                UnaryOp::Neg => match value {
                    Value::Int64(value) => value
                        .checked_neg()
                        .map(Value::Int64)
                        .ok_or_else(|| Error::Query("integer overflow".into())),
                    _ => Err(Error::Query("unary minus expects an int64".into())),
                },
                UnaryOp::Not => match value {
                    Value::Int64(value) => Ok(Value::Int64((value == 0) as i64)),
                    _ => Err(Error::Query("NOT expects an int64".into())),
                },
            }
        }
        Expr::Binary(BinaryOp::And, left, right) => {
            if !truthy(&eval(left, env)?)? {
                return Ok(Value::Int64(0));
            }
            Ok(Value::Int64(truthy(&eval(right, env)?)? as i64))
        }
        Expr::Binary(BinaryOp::Or, left, right) => {
            if truthy(&eval(left, env)?)? {
                return Ok(Value::Int64(1));
            }
            Ok(Value::Int64(truthy(&eval(right, env)?)? as i64))
        }
        Expr::Binary(op, left, right) => {
            let left = eval(left, env)?;
            let right = eval(right, env)?;
            binary(*op, left, right)
        }
        Expr::Tuple(_) => Err(Error::Query("a tuple is not a scalar value".into())),
    }
}

fn binary(op: BinaryOp, left: Value, right: Value) -> Result<Value> {
    use BinaryOp::*;
    match op {
        Add | Sub | Mul | Div | Mod => {
            let (Value::Int64(a), Value::Int64(b)) = (left, right) else {
                return Err(Error::Query("arithmetic expects int64 values".into()));
            };
            let value = match op {
                Add => a.checked_add(b),
                Sub => a.checked_sub(b),
                Mul => a.checked_mul(b),
                Div => a.checked_div(b),
                Mod => a.checked_rem(b),
                _ => unreachable!(),
            };
            value
                .map(Value::Int64)
                .ok_or_else(|| Error::Query("integer overflow or division by zero".into()))
        }
        Eq | Ne | Lt | Le | Gt | Ge => {
            let ordering = compare_values(&left, &right)?;
            let result = match op {
                Eq => ordering == std::cmp::Ordering::Equal,
                Ne => ordering != std::cmp::Ordering::Equal,
                Lt => ordering == std::cmp::Ordering::Less,
                Le => ordering != std::cmp::Ordering::Greater,
                Gt => ordering == std::cmp::Ordering::Greater,
                Ge => ordering != std::cmp::Ordering::Less,
                _ => unreachable!(),
            };
            Ok(Value::Int64(result as i64))
        }
        And | Or => unreachable!("short-circuited above"),
    }
}

fn compare_values(left: &Value, right: &Value) -> Result<std::cmp::Ordering> {
    match (left, right) {
        (Value::Int64(a), Value::Int64(b)) => Ok(a.cmp(b)),
        (Value::Bytes(a), Value::Bytes(b)) => Ok(a.cmp(b)),
        _ => Err(Error::Query("cannot compare different column types".into())),
    }
}

fn truthy(value: &Value) -> Result<bool> {
    match value {
        Value::Int64(value) => Ok(*value != 0),
        Value::Bytes(_) => Err(Error::Query("a filter must produce an int64".into())),
    }
}

fn render_rows(columns: &[String], rows: &[Vec<Value>]) -> String {
    if rows.is_empty() {
        return format!("{}\n(0 rows)", columns.join(" | "));
    }
    let mut widths: Vec<usize> = columns.iter().map(|col| col.len()).collect();
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|row| row.iter().map(format_value).collect())
        .collect();
    for row in &cells {
        for (idx, cell) in row.iter().enumerate() {
            widths[idx] = widths[idx].max(cell.len());
        }
    }
    let mut out = String::new();
    for (idx, col) in columns.iter().enumerate() {
        if idx > 0 {
            out.push_str(" | ");
        }
        out.push_str(&format!("{col:width$}", width = widths[idx]));
    }
    out.push('\n');
    for (idx, width) in widths.iter().enumerate() {
        if idx > 0 {
            out.push_str("-+-");
        }
        out.push_str(&"-".repeat(*width));
    }
    out.push('\n');
    for row in &cells {
        for (idx, cell) in row.iter().enumerate() {
            if idx > 0 {
                out.push_str(" | ");
            }
            out.push_str(&format!("{cell:width$}", width = widths[idx]));
        }
        out.push('\n');
    }
    out
}

fn format_value(value: &Value) -> String {
    match value {
        Value::Int64(value) => value.to_string(),
        Value::Bytes(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_string(),
            Err(_) => bytes.iter().map(|byte| format!("{byte:02x}")).collect(),
        },
    }
}
