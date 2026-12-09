//! A recursive-descent parser for the book's SQL-like language.
//!
//! The grammar is intentionally small:
//!
//! ```text
//! create table t (a int64, b bytes, primary key (a), index (b));
//! select expr [as name], ... from t [index by cmp [and cmp]]
//!     [filter expr] [limit [offset,] count];
//! insert into t (a, b) values (1, 'x'), (2, 'y');
//! replace into t ...; upsert into t ...;
//! update t set a = expr, ... [index by ...] [filter ...] [limit ...];
//! delete from t [index by ...] [filter ...] [limit ...];
//! ```

use crate::error::{Error, Result};
use crate::record::ColumnType;
use crate::table::TableDef;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

impl BinaryOp {
    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
        )
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Expr {
    Int(i64),
    Str(Vec<u8>),
    Column(String),
    Star,
    Unary(UnaryOp, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    Tuple(Vec<Expr>),
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct ScanOptions {
    /// Conditions from `INDEX BY`, joined by `AND`.
    pub index: Vec<Expr>,
    pub filter: Option<Expr>,
    pub offset: usize,
    pub limit: Option<usize>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Select {
    pub table: String,
    pub output: Vec<Expr>,
    pub names: Vec<Option<String>>,
    pub scan: ScanOptions,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InsertMode {
    InsertOnly,
    UpdateOnly,
    Upsert,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Insert {
    pub table: String,
    pub columns: Option<Vec<String>>,
    pub rows: Vec<Vec<Expr>>,
    pub mode: InsertMode,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Update {
    pub table: String,
    pub assignments: Vec<(String, Expr)>,
    pub scan: ScanOptions,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Delete {
    pub table: String,
    pub scan: ScanOptions,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Statement {
    CreateTable(TableDef),
    Select(Select),
    Insert(Insert),
    Update(Update),
    Delete(Delete),
}

pub fn parse(sql: &str) -> Result<Statement> {
    parse_bytes(sql.as_bytes())
}

pub fn parse_bytes(input: &[u8]) -> Result<Statement> {
    let mut parser = Parser { input, pos: 0 };
    let stmt = parser.statement()?;
    parser.eat(";");
    parser.skip_space();
    if parser.pos != input.len() {
        return Err(parser.error("trailing input"));
    }
    Ok(stmt)
}

struct Parser<'a> {
    input: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn statement(&mut self) -> Result<Statement> {
        if self.keywords(&["create", "table"]) {
            return Ok(Statement::CreateTable(self.create_table()?));
        }
        if self.keyword("select") {
            return Ok(Statement::Select(self.select()?));
        }
        if self.keywords(&["insert", "into"]) {
            return Ok(Statement::Insert(self.insert(InsertMode::InsertOnly)?));
        }
        if self.keywords(&["replace", "into"]) {
            return Ok(Statement::Insert(self.insert(InsertMode::UpdateOnly)?));
        }
        if self.keywords(&["upsert", "into"]) {
            return Ok(Statement::Insert(self.insert(InsertMode::Upsert)?));
        }
        if self.keyword("update") {
            return Ok(Statement::Update(self.update()?));
        }
        if self.keywords(&["delete", "from"]) {
            return Ok(Statement::Delete(self.delete()?));
        }
        Err(self.error("unknown statement"))
    }

    fn create_table(&mut self) -> Result<TableDef> {
        let name = self.symbol()?;
        self.expect("(")?;
        let mut cols: Vec<(String, ColumnType)> = Vec::new();
        let mut indexes = Vec::new();
        let mut pkeys: Option<Vec<String>> = None;

        loop {
            if self.keyword("primary") {
                self.expect_keyword("key")?;
                pkeys = Some(self.column_list()?);
            } else if self.keyword("index") {
                indexes.push(self.column_list()?);
            } else {
                let col = self.symbol()?;
                let ty = self.column_type()?;
                cols.push((col, ty));
            }
            if self.eat(",") {
                continue;
            }
            break;
        }
        self.expect(")")?;
        if cols.is_empty() {
            return Err(self.error("table has no columns"));
        }

        let pk = pkeys.unwrap_or_else(|| vec![cols[0].0.clone()]);
        if pk.is_empty() {
            return Err(self.error("primary key has no columns"));
        }
        let mut ordered = Vec::with_capacity(cols.len());
        let mut used = vec![false; cols.len()];
        for key in &pk {
            let Some(idx) = cols.iter().position(|(col, _)| col == key) else {
                return Err(self.error("primary key uses an unknown column"));
            };
            if used[idx] {
                return Err(self.error("primary key repeats a column"));
            }
            used[idx] = true;
            ordered.push(cols[idx].clone());
        }
        for (idx, col) in cols.iter().enumerate() {
            if !used[idx] {
                ordered.push(col.clone());
            }
        }

        let def = TableDef {
            name,
            cols: ordered.iter().map(|(col, _)| col.clone()).collect(),
            types: ordered.iter().map(|(_, ty)| *ty).collect(),
            pkeys: pk.len(),
            indexes,
            prefix: 0,
            index_prefixes: Vec::new(),
        };
        def.validate()?;
        Ok(def)
    }

    fn select(&mut self) -> Result<Select> {
        let mut output = Vec::new();
        let mut names = Vec::new();
        loop {
            let expr = if self.eat("*") {
                Expr::Star
            } else {
                self.expr()?
            };
            let name = if self.keyword("as") {
                Some(self.symbol()?)
            } else {
                None
            };
            output.push(expr);
            names.push(name);
            if !self.eat(",") {
                break;
            }
        }
        self.expect_keyword("from")?;
        let table = self.symbol()?;
        let scan = self.scan_options()?;
        Ok(Select {
            table,
            output,
            names,
            scan,
        })
    }

    fn insert(&mut self, mode: InsertMode) -> Result<Insert> {
        let table = self.symbol()?;
        let columns = if self.eat("(") {
            let cols = self.comma_symbols()?;
            self.expect(")")?;
            Some(cols)
        } else {
            None
        };
        self.expect_keyword("values")?;
        let mut rows = Vec::new();
        loop {
            self.expect("(")?;
            let row = self.comma_exprs()?;
            self.expect(")")?;
            rows.push(row);
            if !self.eat(",") {
                break;
            }
        }
        Ok(Insert {
            table,
            columns,
            rows,
            mode,
        })
    }

    fn update(&mut self) -> Result<Update> {
        let table = self.symbol()?;
        self.expect_keyword("set")?;
        let mut assignments = Vec::new();
        loop {
            let col = self.symbol()?;
            self.expect("=")?;
            let value = self.expr()?;
            assignments.push((col, value));
            if !self.eat(",") {
                break;
            }
        }
        let scan = self.scan_options()?;
        Ok(Update {
            table,
            assignments,
            scan,
        })
    }

    fn delete(&mut self) -> Result<Delete> {
        let table = self.symbol()?;
        let scan = self.scan_options()?;
        Ok(Delete { table, scan })
    }

    fn scan_options(&mut self) -> Result<ScanOptions> {
        let mut options = ScanOptions::default();
        if self.keywords(&["index", "by"]) {
            loop {
                let cond = self.comparison()?;
                let Expr::Binary(op, _, _) = &cond else {
                    return Err(self.error("INDEX BY expects a comparison"));
                };
                if !op.is_comparison() {
                    return Err(self.error("INDEX BY expects a comparison"));
                }
                options.index.push(cond);
                if !self.keyword("and") {
                    break;
                }
            }
        }
        if self.keyword("filter") {
            options.filter = Some(self.expr()?);
        }
        if self.keyword("limit") {
            let first = self.number()?;
            if self.eat(",") {
                let second = self.number()?;
                options.offset =
                    usize::try_from(first).map_err(|_| self.error("LIMIT offset is too large"))?;
                options.limit = Some(
                    usize::try_from(second).map_err(|_| self.error("LIMIT count is too large"))?,
                );
            } else {
                options.offset = 0;
                options.limit = Some(
                    usize::try_from(first).map_err(|_| self.error("LIMIT count is too large"))?,
                );
            }
        }
        Ok(options)
    }

    fn comparison(&mut self) -> Result<Expr> {
        let left = self.add_expr()?;
        let Some(op) = self.comparison_op() else {
            return Ok(left);
        };
        let right = self.add_expr()?;
        Ok(Expr::Binary(op, Box::new(left), Box::new(right)))
    }

    fn expr(&mut self) -> Result<Expr> {
        self.or_expr()
    }

    fn or_expr(&mut self) -> Result<Expr> {
        let mut left = self.and_expr()?;
        while self.keyword("or") {
            let right = self.and_expr()?;
            left = Expr::Binary(BinaryOp::Or, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn and_expr(&mut self) -> Result<Expr> {
        let mut left = self.not_expr()?;
        while self.keyword("and") {
            let right = self.not_expr()?;
            left = Expr::Binary(BinaryOp::And, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn not_expr(&mut self) -> Result<Expr> {
        if self.keyword("not") {
            let value = self.not_expr()?;
            return Ok(Expr::Unary(UnaryOp::Not, Box::new(value)));
        }
        self.comparison()
    }

    fn add_expr(&mut self) -> Result<Expr> {
        let mut left = self.mul_expr()?;
        loop {
            let op = if self.eat("+") {
                BinaryOp::Add
            } else if self.eat("-") {
                BinaryOp::Sub
            } else {
                break;
            };
            let right = self.mul_expr()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn mul_expr(&mut self) -> Result<Expr> {
        let mut left = self.unary_expr()?;
        loop {
            let op = if self.eat("*") {
                BinaryOp::Mul
            } else if self.eat("/") {
                BinaryOp::Div
            } else if self.eat("%") {
                BinaryOp::Mod
            } else {
                break;
            };
            let right = self.unary_expr()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary_expr(&mut self) -> Result<Expr> {
        if self.eat("-") {
            let value = self.unary_expr()?;
            return Ok(Expr::Unary(UnaryOp::Neg, Box::new(value)));
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<Expr> {
        self.skip_space();
        if self.eat("(") {
            let first = self.expr()?;
            if !self.eat(",") {
                self.expect(")")?;
                return Ok(first);
            }
            let mut items = vec![first];
            loop {
                items.push(self.expr()?);
                if !self.eat(",") {
                    break;
                }
            }
            self.expect(")")?;
            return Ok(Expr::Tuple(items));
        }
        if self.peek().is_some_and(|ch| ch.is_ascii_digit()) {
            return Ok(Expr::Int(self.number()?));
        }
        if matches!(self.peek(), Some(b'\'' | b'"')) {
            return Ok(Expr::Str(self.string()?));
        }
        Ok(Expr::Column(self.symbol()?))
    }

    fn comparison_op(&mut self) -> Option<BinaryOp> {
        if self.eat("!=") || self.eat("<>") {
            Some(BinaryOp::Ne)
        } else if self.eat("<=") {
            Some(BinaryOp::Le)
        } else if self.eat(">=") {
            Some(BinaryOp::Ge)
        } else if self.eat("==") || self.eat("=") {
            Some(BinaryOp::Eq)
        } else if self.eat("<") {
            Some(BinaryOp::Lt)
        } else if self.eat(">") {
            Some(BinaryOp::Gt)
        } else {
            None
        }
    }

    fn column_type(&mut self) -> Result<ColumnType> {
        if self.keyword("int64") || self.keyword("int") || self.keyword("integer") {
            return Ok(ColumnType::Int64);
        }
        if self.keyword("bytes")
            || self.keyword("blob")
            || self.keyword("text")
            || self.keyword("string")
        {
            return Ok(ColumnType::Bytes);
        }
        Err(self.error("expected a column type"))
    }

    fn column_list(&mut self) -> Result<Vec<String>> {
        self.expect("(")?;
        let cols = self.comma_symbols()?;
        self.expect(")")?;
        Ok(cols)
    }

    fn comma_symbols(&mut self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        loop {
            out.push(self.symbol()?);
            if !self.eat(",") {
                break;
            }
        }
        Ok(out)
    }

    fn comma_exprs(&mut self) -> Result<Vec<Expr>> {
        let mut out = Vec::new();
        loop {
            out.push(self.expr()?);
            if !self.eat(",") {
                break;
            }
        }
        Ok(out)
    }

    fn number(&mut self) -> Result<i64> {
        self.skip_space();
        let start = self.pos;
        while self.peek().is_some_and(|ch| ch.is_ascii_digit()) {
            self.pos += 1;
        }
        if start == self.pos {
            return Err(self.error("expected a number"));
        }
        let text = std::str::from_utf8(&self.input[start..self.pos]).expect("ascii digits");
        text.parse()
            .map_err(|_| self.error("number does not fit in int64"))
    }

    fn string(&mut self) -> Result<Vec<u8>> {
        self.skip_space();
        let quote = self.peek().ok_or_else(|| self.error("expected a string"))?;
        self.pos += 1;
        let mut out = Vec::new();
        loop {
            let ch = *self
                .peek()
                .as_ref()
                .ok_or_else(|| self.error("unterminated string"))?;
            self.pos += 1;
            if ch == quote {
                if self.peek() == Some(quote) {
                    out.push(quote);
                    self.pos += 1;
                    continue;
                }
                return Ok(out);
            }
            out.push(ch);
        }
    }

    fn symbol(&mut self) -> Result<String> {
        self.skip_space();
        let start = self.pos;
        if !self.peek().is_some_and(is_sym_start) {
            return Err(self.error("expected a name"));
        }
        self.pos += 1;
        while self.peek().is_some_and(is_sym) {
            self.pos += 1;
        }
        let text = std::str::from_utf8(&self.input[start..self.pos])
            .map_err(|_| self.error("name is not UTF-8"))?;
        if is_keyword(text) {
            return Err(self.error("reserved word cannot be a name"));
        }
        Ok(text.to_owned())
    }

    fn keyword(&mut self, word: &str) -> bool {
        self.skip_space();
        let start = self.pos;
        let end = start + word.len();
        if end > self.input.len() {
            return false;
        }
        let candidate = &self.input[start..end];
        if !candidate.eq_ignore_ascii_case(word.as_bytes()) {
            return false;
        }
        if end < self.input.len() && is_sym(self.input[end]) {
            return false;
        }
        self.pos = end;
        true
    }

    fn keywords(&mut self, words: &[&str]) -> bool {
        let save = self.pos;
        for word in words {
            if !self.keyword(word) {
                self.pos = save;
                return false;
            }
        }
        true
    }

    fn expect_keyword(&mut self, word: &str) -> Result<()> {
        if self.keyword(word) {
            Ok(())
        } else {
            Err(self.error(&format!("expected `{word}`")))
        }
    }

    fn eat(&mut self, token: &str) -> bool {
        self.skip_space();
        if self.input[self.pos..].starts_with(token.as_bytes()) {
            self.pos += token.len();
            return true;
        }
        false
    }

    fn expect(&mut self, token: &str) -> Result<()> {
        if self.eat(token) {
            Ok(())
        } else {
            Err(self.error(&format!("expected `{token}`")))
        }
    }

    fn peek(&self) -> Option<u8> {
        self.input.get(self.pos).copied()
    }

    fn skip_space(&mut self) {
        loop {
            while self.peek().is_some_and(|ch| ch.is_ascii_whitespace()) {
                self.pos += 1;
            }
            if self.input[self.pos..].starts_with(b"--") {
                while self.peek().is_some_and(|ch| ch != b'\n') {
                    self.pos += 1;
                }
                continue;
            }
            break;
        }
    }

    fn error(&self, message: &str) -> Error {
        Error::Parse(format!("at byte {}: {message}", self.pos))
    }
}

fn is_sym_start(ch: u8) -> bool {
    ch.is_ascii_alphabetic() || ch == b'_' || ch == b'@'
}

fn is_sym(ch: u8) -> bool {
    ch.is_ascii_alphanumeric() || ch == b'_' || ch == b'@'
}

fn is_keyword(text: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "select", "from", "insert", "into", "values", "update", "set", "delete", "create", "table",
        "primary", "key", "index", "by", "filter", "limit", "as", "and", "or", "not", "replace",
        "upsert", "int64", "int", "integer", "bytes", "blob", "text", "string",
    ];
    KEYWORDS.iter().any(|kw| kw.eq_ignore_ascii_case(text))
}
