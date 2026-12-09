//! STEP の構文（ISO 10303-21）: バイト列を、エンティティの表にする
//!
//! 幾何の計算をせず、形状の型も使わない（設計: BREP_AND_STEP_IMPORT_DESIGN.md 4.1・9.1）。ファイルから読んだ数で
//! 先に領域を取らず、上限（`Limits`）を超えたら型つきのエラーを返す。表のメモリの量は、読む前に見積もらず、読み
//! ながら作った表の量を数えて上限と比べる。

#[cfg(test)]
mod tests;
mod text;

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use crate::progress::{ENTITY_INTERVAL, Progress};

/// 構文の段の上限（設計: BREP_AND_STEP_IMPORT_DESIGN.md 4.3）
///
/// 呼び出し元が変えられるのは、ファイルの大きさだけ（ほかの上限は、構文の段の決まりとして固定する。入れ子の
/// 深さを大きくすると、読む処理のスタックがあふれるため）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// ファイルの大きさ（バイト）
    pub max_bytes: usize,
    /// エンティティの表のメモリの量（バイト。読みながら作った表の量を数える。同じ番号の重なりで捨てた
    /// エンティティも数える。領域の管理の分と、読んでいる途中の引数の並びを積む領域は含めない）
    pub(crate) max_table_bytes: usize,
    /// 引数の入れ子の深さ
    pub(crate) max_depth: usize,
    /// 複合のエンティティの部分の数
    pub(crate) max_records: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_bytes: 512 * 1024 * 1024,
            max_table_bytes: 2 * 1024 * 1024 * 1024,
            max_depth: 64,
            max_records: 64,
        }
    }
}

/// 構文を読んだ結果
#[derive(Debug, Clone, PartialEq)]
pub struct StepFile {
    /// ヘッダの `FILE_SCHEMA` のスキーマの名前（AP の種類と版。例: `AUTOMOTIVE_DESIGN { 1 0 10303 214 3 1 1 }`）
    pub schemas: Vec<String>,
    /// エンティティの表（番号の順）
    pub entities: BTreeMap<u64, Entity>,
    /// 2 回以上出た番号（初めのものを表に入れ、後のものは捨てた）
    pub duplicates: Vec<u64>,
}

/// エンティティ（単純なエンティティは部分が 1 つ、複合のエンティティは部分が複数）
///
/// 単純なエンティティは、部分を別の領域に置かず、表の中に持つ。
#[derive(Debug, Clone, PartialEq)]
pub struct Entity(Parts);

#[derive(Debug, Clone, PartialEq)]
enum Parts {
    Simple(Record),
    Complex(Box<[Record]>),
}

impl Entity {
    /// 部分の並び
    pub fn records(&self) -> &[Record] {
        match &self.0 {
            Parts::Simple(record) => std::slice::from_ref(record),
            Parts::Complex(records) => records,
        }
    }

    /// 部分の並び（名前を直すため）
    pub(crate) fn records_mut(&mut self) -> &mut [Record] {
        match &mut self.0 {
            Parts::Simple(record) => std::slice::from_mut(record),
            Parts::Complex(records) => records,
        }
    }
}

/// エンティティの部分（名前と引数の並び。名前はファイルに書かれたとおり）
///
/// 名前は、同じ名前の間で 1 つの領域を共有する。
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub name: Arc<str>,
    pub parameters: Box<[Parameter]>,
}

/// 引数（設計: BREP_AND_STEP_IMPORT_DESIGN.md 4.3。1 つあたり 24 バイトに収め、並びは余りの領域を持たない）
#[derive(Debug, Clone, PartialEq)]
pub enum Parameter {
    Integer(i64),
    /// 実数（有限の値だけ）
    Real(f64),
    /// 文字列（エスケープを直したもの）
    String(Box<str>),
    /// 列挙（`.T.` の `T` など、点を除いた名前。同じ名前の間で 1 つの領域を共有する）
    Enumeration(Arc<str>),
    /// ほかのエンティティの番号（番号の印 `#` に続く数）
    Reference(u64),
    List(Box<[Parameter]>),
    /// 型つきの値（`LENGTH_MEASURE(1.5)` など）
    Typed(Box<TypedParameter>),
    /// バイナリ（`"` の間の 16 進の文字）
    Binary(Box<str>),
    /// なし（`$`）
    Unset,
    /// 派生（`*`）
    Derived,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<Parameter>() == 24);

/// 型つきの値（型の名前は、同じ名前の間で 1 つの領域を共有する）
#[derive(Debug, Clone, PartialEq)]
pub struct TypedParameter {
    pub name: Arc<str>,
    pub value: Parameter,
}

/// 構文を読めない理由
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyntaxErrorKind {
    /// ファイルが大きさの上限を超える
    TooLarge,
    /// エンティティの表のメモリの量が上限を超える
    TableTooLarge,
    /// 引数の入れ子が上限より深い
    TooDeep,
    /// 複合のエンティティの部分の数が上限を超える
    TooManyRecords,
    /// 途中で終わっている
    UnexpectedEnd,
    /// ここに置けない記号・語（期待していたもの）
    Unexpected(&'static str),
    /// 数を読めない（桁あふれ・有限でない実数を含む）
    InvalidNumber,
    /// 閉じていない文字列・注釈・バイナリ
    Unterminated,
    /// 進み具合の閉包に止めると言われて、途中で止めた
    Cancelled,
}

/// 構文を読めないエラー（行は 1 から数える）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    pub kind: SyntaxErrorKind,
    pub line: usize,
}

impl std::fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match &self.kind {
            SyntaxErrorKind::TooLarge => "the file is larger than the limit".to_string(),
            SyntaxErrorKind::TableTooLarge => {
                "the entity table needs more memory than the limit".to_string()
            }
            SyntaxErrorKind::TooDeep => "parameters are nested too deeply".to_string(),
            SyntaxErrorKind::TooManyRecords => "too many parts in a complex entity".to_string(),
            SyntaxErrorKind::UnexpectedEnd => "unexpected end of file".to_string(),
            SyntaxErrorKind::Unexpected(expected) => format!("expected {expected}"),
            SyntaxErrorKind::InvalidNumber => "invalid number".to_string(),
            SyntaxErrorKind::Unterminated => "unterminated string, comment or binary".to_string(),
            SyntaxErrorKind::Cancelled => "cancelled".to_string(),
        };
        write!(f, "line {}: {text}", self.line)
    }
}

impl std::error::Error for SyntaxError {}

/// バイト列 `bytes` の構文を読み、エンティティの表にする
///
/// 先頭の BOM は飛ばす。`DATA` の節が複数あれば、まとめて 1 つの表にする。`ANCHOR`・`REFERENCE`・`SIGNATURE`
/// の節は飛ばす。
///
/// エンティティ 4,096 個ごとに、`progress` に進み具合（読んだバイトの数と、全体のバイトの数）を知らせる。
///
/// # Errors
///
/// 構文の誤り、上限 `limits` を超えるとき、または `progress` が止めると返したとき（[`SyntaxErrorKind::Cancelled`]）。
pub fn parse(
    bytes: &[u8],
    limits: &Limits,
    progress: &mut Progress<'_>,
) -> Result<StepFile, SyntaxError> {
    if bytes.len() > limits.max_bytes {
        return Err(SyntaxError {
            kind: SyntaxErrorKind::TooLarge,
            line: 1,
        });
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    Parser {
        lexer: Lexer::new(bytes),
        limits,
        progress,
        table_bytes: 0,
        entities: 0,
        names: HashSet::new(),
        stack: Vec::new(),
    }
    .file()
}

/// 字句（語と列挙の名前は、バイト列の中を指す）
#[derive(Debug, Clone, PartialEq)]
enum Token<'a> {
    Keyword(&'a str),
    Reference(u64),
    Integer(i64),
    Real(f64),
    String(String),
    Enumeration(&'a str),
    Binary(String),
    Dollar,
    Star,
    Open,
    Close,
    Comma,
    Equals,
    Semicolon,
    End,
}

/// 字句を切り出す
struct Lexer<'a> {
    bytes: &'a [u8],
    position: usize,
    line: usize,
}

impl<'a> Lexer<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            position: 0,
            line: 1,
        }
    }

    fn error(&self, kind: SyntaxErrorKind) -> SyntaxError {
        SyntaxError {
            kind,
            line: self.line,
        }
    }

    fn peek_byte(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek_byte()?;
        self.position += 1;
        // LF・CR LF・CR だけの改行を、それぞれ 1 行に数える
        if byte == b'\n' || (byte == b'\r' && self.peek_byte() != Some(b'\n')) {
            self.line += 1;
        }
        Some(byte)
    }

    /// 改行（CR・LF）か（規格では、改行は字句の中身に含めない）
    fn is_line_break(byte: u8) -> bool {
        byte == b'\r' || byte == b'\n'
    }

    /// `start` から今の位置までの字句（ASCII だけの字句に使う）
    fn text_from(&self, start: usize) -> &'a str {
        self.bytes
            .get(start..self.position)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .unwrap_or_default()
    }

    /// 空白と注釈を飛ばす
    fn skip_blank(&mut self) -> Result<(), SyntaxError> {
        loop {
            match self.peek_byte() {
                Some(byte) if byte.is_ascii_whitespace() => {
                    self.bump();
                }
                Some(b'/') if self.bytes.get(self.position + 1) == Some(&b'*') => {
                    self.position += 2;
                    loop {
                        match self.bump() {
                            Some(b'*') if self.peek_byte() == Some(b'/') => {
                                self.position += 1;
                                break;
                            }
                            Some(_) => {}
                            None => return Err(self.error(SyntaxErrorKind::Unterminated)),
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    /// 次の字句
    fn next(&mut self) -> Result<Token<'a>, SyntaxError> {
        self.skip_blank()?;
        let Some(byte) = self.peek_byte() else {
            return Ok(Token::End);
        };
        let token = match byte {
            b'(' => self.single(Token::Open),
            b')' => self.single(Token::Close),
            b',' => self.single(Token::Comma),
            b'=' => self.single(Token::Equals),
            b';' => self.single(Token::Semicolon),
            b'$' => self.single(Token::Dollar),
            b'*' => self.single(Token::Star),
            b'#' => {
                self.bump();
                let start = self.position;
                while self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) {
                    self.bump();
                }
                let digits = self.text_from(start);
                if digits.is_empty() {
                    return Err(self.error(SyntaxErrorKind::Unexpected("an entity number")));
                }
                Token::Reference(
                    digits
                        .parse()
                        .map_err(|_| self.error(SyntaxErrorKind::InvalidNumber))?,
                )
            }
            b'\'' => Token::String(self.string()?),
            b'"' => Token::Binary(self.binary()?),
            b'.' => {
                self.bump();
                let name = self.take_while(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
                if name.is_empty() || self.bump() != Some(b'.') {
                    return Err(self.error(SyntaxErrorKind::Unexpected("an enumeration")));
                }
                Token::Enumeration(name)
            }
            b'+' | b'-' | b'0'..=b'9' => self.number()?,
            byte if byte.is_ascii_alphabetic() || byte == b'_' || byte == b'!' => {
                Token::Keyword(self.take_while(|byte| {
                    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-' || byte == b'!'
                }))
            }
            _ => return Err(self.error(SyntaxErrorKind::Unexpected("a token"))),
        };
        Ok(token)
    }

    fn single(&mut self, token: Token<'a>) -> Token<'a> {
        self.bump();
        token
    }

    /// 条件に合うバイトを切り出す（ASCII だけの字句に使う）
    fn take_while(&mut self, accept: impl Fn(u8) -> bool) -> &'a str {
        let start = self.position;
        while self.peek_byte().is_some_and(&accept) {
            self.bump();
        }
        self.text_from(start)
    }

    /// 整数か実数（実数は小数点を含む）
    fn number(&mut self) -> Result<Token<'a>, SyntaxError> {
        let start = self.position;
        if matches!(self.peek_byte(), Some(b'+' | b'-')) {
            self.bump();
        }
        let digits_start = self.position;
        while self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) {
            self.bump();
        }
        if self.position == digits_start {
            return Err(self.error(SyntaxErrorKind::InvalidNumber));
        }
        let mut real = false;
        if self.peek_byte() == Some(b'.') {
            real = true;
            self.bump();
            while self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) {
                self.bump();
            }
            if matches!(self.peek_byte(), Some(b'E' | b'e')) {
                self.bump();
                if matches!(self.peek_byte(), Some(b'+' | b'-')) {
                    self.bump();
                }
                let exponent_start = self.position;
                while self.peek_byte().is_some_and(|byte| byte.is_ascii_digit()) {
                    self.bump();
                }
                if self.position == exponent_start {
                    return Err(self.error(SyntaxErrorKind::InvalidNumber));
                }
            }
        }
        let text = self.text_from(start);
        if real {
            match text.parse::<f64>() {
                Ok(value) if value.is_finite() => Ok(Token::Real(value)),
                _ => Err(self.error(SyntaxErrorKind::InvalidNumber)),
            }
        } else {
            text.parse::<i64>()
                .map(Token::Integer)
                .map_err(|_| self.error(SyntaxErrorKind::InvalidNumber))
        }
    }

    /// 文字列（`''` は `'` 1 つ。エスケープは `text::decode` で直す）
    fn string(&mut self) -> Result<String, SyntaxError> {
        self.bump();
        let mut raw = Vec::new();
        loop {
            match self.bump() {
                Some(b'\'') if self.peek_byte() == Some(b'\'') => {
                    self.bump();
                    raw.push(b'\'');
                }
                Some(b'\'') => return Ok(text::decode(&raw)),
                Some(byte) if Self::is_line_break(byte) => {}
                Some(byte) => raw.push(byte),
                None => return Err(self.error(SyntaxErrorKind::Unterminated)),
            }
        }
    }

    /// バイナリ（`"` の間の 16 進の文字。改行は含めない）
    fn binary(&mut self) -> Result<String, SyntaxError> {
        self.bump();
        let mut digits = String::new();
        loop {
            match self.bump() {
                Some(b'"') => return Ok(digits),
                Some(byte) if byte.is_ascii_hexdigit() => digits.push(char::from(byte)),
                Some(byte) if Self::is_line_break(byte) => {}
                Some(_) => return Err(self.error(SyntaxErrorKind::Unexpected("a binary digit"))),
                None => return Err(self.error(SyntaxErrorKind::Unterminated)),
            }
        }
    }

    /// 中身を構文として読まない節を、`ENDSEC` と `;` の後ろまで飛ばす
    ///
    /// 文字列・注釈・`<` と `>` の間（参照先の名前）の中の `ENDSEC` は、節の終わりとみなさない。`ENDSEC` と
    /// `;` の間の空白と注釈は飛ばす。
    fn skip_section(&mut self) -> Result<(), SyntaxError> {
        let marker = b"ENDSEC";
        loop {
            self.skip_blank()?;
            let Some(byte) = self.peek_byte() else {
                return Err(self.error(SyntaxErrorKind::UnexpectedEnd));
            };
            match byte {
                b'\'' => {
                    self.string()?;
                }
                b'<' => loop {
                    match self.bump() {
                        Some(b'>') => break,
                        Some(_) => {}
                        None => return Err(self.error(SyntaxErrorKind::Unterminated)),
                    }
                },
                byte if byte.is_ascii_alphabetic() || byte == b'_' || byte == b'!' => {
                    let start = self.position;
                    while self.peek_byte().is_some_and(|byte| {
                        byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-' || byte == b'!'
                    }) {
                        self.bump();
                    }
                    if self.bytes.get(start..self.position) == Some(marker.as_slice()) {
                        self.skip_blank()?;
                        match self.bump() {
                            Some(b';') => return Ok(()),
                            Some(_) => return Err(self.error(SyntaxErrorKind::Unexpected("';'"))),
                            None => return Err(self.error(SyntaxErrorKind::UnexpectedEnd)),
                        }
                    }
                }
                _ => {
                    self.bump();
                }
            }
        }
    }
}

/// 読んでいる途中の引数の並びのうち、エンティティを読み終えた後も持ち続ける数
const STACK_KEPT: usize = 4096;

/// 構文を読む
struct Parser<'a, 'l, 'p, 'f> {
    lexer: Lexer<'a>,
    limits: &'l Limits,
    progress: &'p mut Progress<'f>,
    /// 作った表のメモリの量（バイト）
    table_bytes: usize,
    /// 読んだエンティティの数（進み具合を知らせる区切りに使う）
    entities: usize,
    /// 読んだ名前（エンティティ・型・列挙の名前を、同じ名前の間で共有する）
    names: HashSet<Arc<str>>,
    /// 読んでいる途中の引数の並び（入れ子の並びも積む。並びを読み終えたら、その分を余りのない領域に移す）
    stack: Vec<Parameter>,
}

impl<'a> Parser<'a, '_, '_, '_> {
    fn error(&self, kind: SyntaxErrorKind) -> SyntaxError {
        self.lexer.error(kind)
    }

    fn expect(&mut self, expected: Token<'_>, name: &'static str) -> Result<(), SyntaxError> {
        let token = self.lexer.next()?;
        if token == expected {
            Ok(())
        } else if token == Token::End {
            Err(self.error(SyntaxErrorKind::UnexpectedEnd))
        } else {
            Err(self.error(SyntaxErrorKind::Unexpected(name)))
        }
    }

    fn expect_keyword(&mut self, keyword: &str, name: &'static str) -> Result<(), SyntaxError> {
        self.expect(Token::Keyword(keyword), name)
    }

    /// 表のメモリの量に `bytes` を足す
    fn grow_table(&mut self, bytes: usize) -> Result<(), SyntaxError> {
        self.table_bytes = self.table_bytes.saturating_add(bytes);
        if self.table_bytes > self.limits.max_table_bytes {
            return Err(self.error(SyntaxErrorKind::TableTooLarge));
        }
        Ok(())
    }

    /// 名前 `text`（読んだ名前と同じなら、その領域を共有する）
    fn name(&mut self, text: &str) -> Result<Arc<str>, SyntaxError> {
        if let Some(name) = self.names.get(text) {
            return Ok(Arc::clone(name));
        }
        // 名前の文字・共有の数の領域・名前の表の位置
        self.grow_table(text.len() + 2 * size_of::<usize>() + size_of::<Arc<str>>())?;
        let name: Arc<str> = Arc::from(text);
        self.names.insert(Arc::clone(&name));
        Ok(name)
    }

    fn file(mut self) -> Result<StepFile, SyntaxError> {
        self.expect_keyword("ISO-10303-21", "ISO-10303-21")?;
        self.expect(Token::Semicolon, "';'")?;
        self.expect_keyword("HEADER", "HEADER")?;
        self.expect(Token::Semicolon, "';'")?;
        let schemas = self.header()?;
        let mut entities = BTreeMap::new();
        let mut duplicates = Vec::new();
        loop {
            match self.lexer.next()? {
                Token::Keyword("DATA") => {
                    // 第 3 版の DATA は、名前とスキーマの引数を持てる
                    match self.lexer.next()? {
                        Token::Semicolon => {}
                        Token::Open => {
                            self.list_rest(1)?;
                            self.expect(Token::Semicolon, "';'")?;
                        }
                        Token::End => return Err(self.error(SyntaxErrorKind::UnexpectedEnd)),
                        _ => return Err(self.error(SyntaxErrorKind::Unexpected("';'"))),
                    }
                    self.data(&mut entities, &mut duplicates)?;
                }
                Token::Keyword("ANCHOR" | "REFERENCE" | "SIGNATURE") => {
                    self.lexer.skip_section()?;
                }
                Token::Keyword("END-ISO-10303-21") => {
                    self.expect(Token::Semicolon, "';'")?;
                    return Ok(StepFile {
                        schemas,
                        entities,
                        duplicates,
                    });
                }
                Token::End => return Err(self.error(SyntaxErrorKind::UnexpectedEnd)),
                _ => {
                    return Err(self.error(SyntaxErrorKind::Unexpected("DATA or END-ISO-10303-21")));
                }
            }
        }
    }

    /// ヘッダの節（`FILE_SCHEMA` のスキーマの名前を返す）
    fn header(&mut self) -> Result<Vec<String>, SyntaxError> {
        let mut schemas = Vec::new();
        loop {
            match self.lexer.next()? {
                Token::Keyword("ENDSEC") => {
                    self.expect(Token::Semicolon, "';'")?;
                    return Ok(schemas);
                }
                Token::Keyword(name) => {
                    let Record { name, parameters } = self.record(name)?;
                    self.expect(Token::Semicolon, "';'")?;
                    if &*name == "FILE_SCHEMA"
                        && let Some(Parameter::List(names)) = parameters.first()
                    {
                        schemas.extend(names.iter().filter_map(|name| match name {
                            Parameter::String(name) => Some(name.to_string()),
                            _ => None,
                        }));
                    }
                }
                Token::End => return Err(self.error(SyntaxErrorKind::UnexpectedEnd)),
                _ => return Err(self.error(SyntaxErrorKind::Unexpected("a header entity"))),
            }
        }
    }

    /// データの節（`ENDSEC;` まで）
    fn data(
        &mut self,
        entities: &mut BTreeMap<u64, Entity>,
        duplicates: &mut Vec<u64>,
    ) -> Result<(), SyntaxError> {
        loop {
            let id = match self.lexer.next()? {
                Token::Keyword("ENDSEC") => {
                    return self.expect(Token::Semicolon, "';'");
                }
                Token::Reference(id) => id,
                Token::End => return Err(self.error(SyntaxErrorKind::UnexpectedEnd)),
                _ => return Err(self.error(SyntaxErrorKind::Unexpected("an entity instance"))),
            };
            self.entities += 1;
            self.grow_table(size_of::<(u64, Entity)>())?;
            if self.entities.is_multiple_of(ENTITY_INTERVAL)
                && (self.progress)(self.lexer.position, self.lexer.bytes.len()).is_break()
            {
                return Err(self.error(SyntaxErrorKind::Cancelled));
            }
            self.expect(Token::Equals, "'='")?;
            let parts = match self.lexer.next()? {
                Token::Keyword(name) => Parts::Simple(self.record(name)?),
                // 複合のエンティティ: (NAME(...) NAME(...) ...)
                Token::Open => {
                    let mut records = Vec::new();
                    loop {
                        match self.lexer.next()? {
                            Token::Close if !records.is_empty() => break,
                            Token::Keyword(name) => {
                                if records.len() >= self.limits.max_records {
                                    return Err(self.error(SyntaxErrorKind::TooManyRecords));
                                }
                                self.grow_table(size_of::<Record>())?;
                                records.push(self.record(name)?);
                            }
                            Token::End => return Err(self.error(SyntaxErrorKind::UnexpectedEnd)),
                            _ => {
                                return Err(
                                    self.error(SyntaxErrorKind::Unexpected("an entity name"))
                                );
                            }
                        }
                    }
                    Parts::Complex(records.into_boxed_slice())
                }
                Token::End => return Err(self.error(SyntaxErrorKind::UnexpectedEnd)),
                _ => return Err(self.error(SyntaxErrorKind::Unexpected("an entity name"))),
            };
            self.expect(Token::Semicolon, "';'")?;
            match entities.entry(id) {
                std::collections::btree_map::Entry::Vacant(vacant) => {
                    vacant.insert(Entity(parts));
                }
                std::collections::btree_map::Entry::Occupied(_) => {
                    self.grow_table(size_of::<u64>())?;
                    duplicates.push(id);
                }
            }
        }
    }

    /// 名前 `name` の後ろの、`(` から `)` までの引数の並びを読んだエンティティの部分
    fn record(&mut self, name: &str) -> Result<Record, SyntaxError> {
        let name = self.name(name)?;
        self.expect(Token::Open, "'('")?;
        let parameters = self.list_rest(1)?;
        Ok(Record { name, parameters })
    }

    /// `(` の後ろから `)` までの引数の並び（`depth` は入れ子の深さ）
    fn list_rest(&mut self, depth: usize) -> Result<Box<[Parameter]>, SyntaxError> {
        if depth > self.limits.max_depth {
            return Err(self.error(SyntaxErrorKind::TooDeep));
        }
        let start = self.stack.len();
        let mut token = self.lexer.next()?;
        if token == Token::Close {
            return Ok(Box::default());
        }
        loop {
            let parameter = self.parameter(token, depth)?;
            self.stack.push(parameter);
            match self.lexer.next()? {
                Token::Comma => token = self.lexer.next()?,
                Token::Close => {
                    let parameters = self.stack.drain(start..).collect();
                    // 大きな並びを読んだ後に、表に数えない領域を持ち続けない
                    if start == 0 {
                        self.stack.shrink_to(STACK_KEPT);
                    }
                    return Ok(parameters);
                }
                Token::End => return Err(self.error(SyntaxErrorKind::UnexpectedEnd)),
                _ => return Err(self.error(SyntaxErrorKind::Unexpected("',' or ')'"))),
            }
        }
    }

    /// 字句 `token` から始まる引数 1 つ
    fn parameter(&mut self, token: Token<'a>, depth: usize) -> Result<Parameter, SyntaxError> {
        self.grow_table(size_of::<Parameter>())?;
        Ok(match token {
            Token::Integer(value) => Parameter::Integer(value),
            Token::Real(value) => Parameter::Real(value),
            Token::String(value) => {
                self.grow_table(value.len())?;
                Parameter::String(value.into_boxed_str())
            }
            Token::Enumeration(value) => Parameter::Enumeration(self.name(value)?),
            Token::Reference(value) => Parameter::Reference(value),
            Token::Binary(value) => {
                self.grow_table(value.len())?;
                Parameter::Binary(value.into_boxed_str())
            }
            Token::Dollar => Parameter::Unset,
            Token::Star => Parameter::Derived,
            Token::Open => Parameter::List(self.list_rest(depth + 1)?),
            Token::Keyword(name) => {
                if depth + 1 > self.limits.max_depth {
                    return Err(self.error(SyntaxErrorKind::TooDeep));
                }
                // 中の値は、引数として数える
                self.grow_table(size_of::<TypedParameter>() - size_of::<Parameter>())?;
                let name = self.name(name)?;
                self.expect(Token::Open, "'('")?;
                let token = self.lexer.next()?;
                let value = self.parameter(token, depth + 1)?;
                self.expect(Token::Close, "')'")?;
                Parameter::Typed(Box::new(TypedParameter { name, value }))
            }
            Token::End => return Err(self.error(SyntaxErrorKind::UnexpectedEnd)),
            _ => return Err(self.error(SyntaxErrorKind::Unexpected("a parameter"))),
        })
    }
}
