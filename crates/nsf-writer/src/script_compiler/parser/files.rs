//! Statements for files, folders and the clock. Each of them writes its values
//! and the number of a function.

use super::super::builtins::Pass;
use super::*;

/// The numbers of the functions for files come behind the first one, others
/// behind the second one.
const FILE: u8 = 5;
const SYSTEM: u8 = 6;
const NUMBER: Pass = Pass::As(Type::Integer);
const PLACE: Pass = Pass::As(Type::Long);
const TEXT: Pass = Pass::As(Type::String);

/// Where `Open` keeps the access and the lock, in addition to the mode.
const ACCESS: u16 = 0x10;
const LOCK: u16 = 0x100;

impl Parser<'_> {
    /// Reads the statement if it is one of these.
    pub fn read_file_statement(&mut self, word: &str) -> Result<Option<StatementKind>> {
        let start = self.position;
        self.position += 1;
        let one = |values, function: [u8; 2]| Ok(Some(StatementKind::run(values, function)));
        match word {
            "OPEN" => self.read_open().map(Some),
            "CLOSE" => {
                if self.is_at_end() {
                    return one(vec![Part::Default], [FILE, 1]);
                }
                let mut calls = Vec::new();
                loop {
                    calls.push((vec![self.file_number(false)?], vec![FILE, 1]));
                    if !self.accept(",") {
                        break Ok(Some(StatementKind::Functions(calls)));
                    }
                }
            }
            "RESET" => one(Vec::new(), [FILE, 2]),
            "WRITE" => {
                let mut values = vec![self.file_number(true)?];
                if self.accept(",") {
                    loop {
                        values.push(self.part(Pass::Plain)?);
                        if !self.accept(",") {
                            break;
                        }
                    }
                }
                self.values_of_file(values, 5).map(Some)
            }
            "INPUT" => {
                let mut values = vec![self.file_number(true)?];
                self.expect(",")?;
                loop {
                    values.push(Part::Address(self.changed_text()?, Stores::Value));
                    if !self.accept(",") {
                        break;
                    }
                }
                self.values_of_file(values, 0x13).map(Some)
            }
            "LINE" => {
                self.expect_word("INPUT")?;
                let number = self.file_number(true)?;
                self.expect(",")?;
                let target = Part::Address(self.changed_text()?, Stores::Text);
                one(vec![number, target], [FILE, 0x14])
            }
            "GET" | "PUT" => {
                let number = self.file_number(false)?;
                self.expect(",")?;
                let place = match self.peek() {
                    Some(Token::Symbol(",")) => Part::Missing,
                    _ => self.part(PLACE)?,
                };
                self.expect(",")?;
                let target = self.changed_text()?;
                match word {
                    "GET" => one(
                        vec![number, place, Part::Address(target, Stores::Record)],
                        [FILE, 0x12],
                    ),
                    _ => one(vec![number, place, Part::Stored(target)], [FILE, 6]),
                }
            }
            "SEEK" => {
                let number = self.file_number(false)?;
                self.expect(",")?;
                one(vec![number, self.part(PLACE)?], [FILE, 9])
            }
            "LOCK" | "UNLOCK" => {
                let number = self.file_number(false)?;
                let constant = |value| Part::Value(Expression::Constant(Value::Long(value)), PLACE);
                let (from, to) = if !self.accept(",") {
                    (constant(0), constant(0))
                } else if self.accept_word("TO") {
                    (constant(1), self.part(PLACE)?)
                } else {
                    let from = self.expression()?;
                    let to = match self.accept_word("TO") {
                        true => self.expression()?,
                        false => from.clone(),
                    };
                    (Part::Value(from, PLACE), Part::Value(to, PLACE))
                };
                let function = if word == "LOCK" { 0x0F } else { 0x10 };
                one(vec![number, from, to], [FILE, function])
            }
            "WIDTH" => {
                let number = self.file_number(false)?;
                self.expect(",")?;
                one(vec![number, self.part(NUMBER)?], [FILE, 7])
            }
            "NAME" => {
                let from = self.part(TEXT)?;
                self.expect_word("AS")?;
                one(vec![from, self.part(TEXT)?], [FILE, 0x11])
            }
            "FILECOPY" => {
                let from = self.part(TEXT)?;
                self.expect(",")?;
                one(vec![from, self.part(TEXT)?], [FILE, 8])
            }
            "SETFILEATTR" | "SETATTR" => {
                let name = self.part(TEXT)?;
                self.expect(",")?;
                one(vec![name, self.part(NUMBER)?], [FILE, 0x15])
            }
            "KILL" => one(vec![self.part(TEXT)?], [FILE, 0x0E]),
            "MKDIR" => one(vec![self.part(TEXT)?], [FILE, 0x0C]),
            "RMDIR" => one(vec![self.part(TEXT)?], [FILE, 0x0D]),
            "CHDIR" => one(vec![self.part(TEXT)?], [FILE, 0x0A]),
            "CHDRIVE" => one(vec![self.part(TEXT)?], [FILE, 0x0B]),
            "ACTIVATEAPP" | "APPACTIVATE" => one(vec![self.part(TEXT)?], [SYSTEM, 0]),
            "SENDKEYS" => {
                let keys = self.part(TEXT)?;
                let wait = match self.accept(",") {
                    true => self.part(NUMBER)?,
                    false => Part::Value(Expression::Constant(Value::Integer(0)), NUMBER),
                };
                one(vec![keys, wait], [SYSTEM, 0x0A])
            }
            "DATE" | "TIME" if self.peek() == Some(&Token::Symbol("=")) => {
                self.position += 1;
                let function = if word == "DATE" { 2 } else { 0x0B };
                one(vec![self.part(Pass::Date)?], [SYSTEM, function])
            }
            _ => {
                self.position = start;
                Ok(None)
            }
        }
    }

    fn part(&mut self, pass: Pass) -> Result<Part> {
        Ok(Part::Value(self.expression()?, pass))
    }

    /// Reads the number of a file. Some statements need the `#` in front of it.
    pub fn file_number(&mut self, needs_sign: bool) -> Result<Part> {
        if !self.accept("#") && needs_sign {
            return Err("'#' is missing in front of the number of the file".into());
        }
        self.part(NUMBER)
    }

    /// A function that is followed by the number of its values, without that of
    /// the file.
    fn values_of_file(&mut self, values: Vec<Part>, function: u8) -> Result<StatementKind> {
        let count = u8::try_from(values.len() - 1).map_err(|_| "too many values")?;
        Ok(StatementKind::Functions(vec![(
            values,
            vec![FILE, function, count],
        )]))
    }

    fn read_open(&mut self) -> Result<StatementKind> {
        let name = self.part(TEXT)?;
        let mut mode = 0;
        if self.accept_word("FOR") {
            mode = match self.word()?.as_str() {
                "RANDOM" => 1,
                "BINARY" => 2,
                "INPUT" => 3,
                "OUTPUT" => 4,
                "APPEND" => 5,
                word => return Err(format!("a file cannot be opened for {word}")),
            };
        }
        if self.accept_word("ACCESS") {
            mode += ACCESS * self.read_or_write()?;
        }
        if self.accept_word("SHARED") {
            mode += LOCK;
        } else if self.accept_word("LOCK") {
            mode += LOCK * (1 + self.read_or_write()?);
        }
        self.expect_word("AS")?;
        let number = self.file_number(false)?;
        let length = match self.accept_word("LEN") {
            true => {
                self.expect("=")?;
                self.part(NUMBER)?
            }
            false => Part::Default,
        };
        let mut values = vec![name, Part::Integer(mode), number, length];
        let mut function = 0;
        if self.accept_word("CHARSET") {
            self.expect("=")?;
            values.push(self.part(TEXT)?);
            function = 0x25;
        }
        Ok(StatementKind::run(values, [FILE, function]))
    }

    /// `Read` is 1, `Write` is 2, and both are 3.
    fn read_or_write(&mut self) -> Result<u16> {
        let read = self.accept_word("READ");
        let write = self.accept_word("WRITE");
        match u16::from(read) + 2 * u16::from(write) {
            0 => Err("Read or Write is missing".into()),
            sum => Ok(sum),
        }
    }
}
