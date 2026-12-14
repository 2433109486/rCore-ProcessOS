#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
extern crate user_lib;

use alloc::string::String;
use user_lib::console::getchar;

const PROMPT: &str = "calc> ";
const MAX_LINE: usize = 127;

struct Parser<'a> {
    input: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_spaces(&mut self) {
        while self.pos < self.input.len() && self.input[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_spaces();
        self.input.get(self.pos).copied()
    }

    fn take(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn parse(mut self) -> Result<i64, &'static str> {
        let value = self.parse_expr()?;
        self.skip_spaces();
        if self.pos == self.input.len() {
            Ok(value)
        } else {
            Err("unexpected token")
        }
    }

    fn parse_expr(&mut self) -> Result<i64, &'static str> {
        let mut value = self.parse_term()?;
        loop {
            if self.take(b'+') {
                value = value
                    .checked_add(self.parse_term()?)
                    .ok_or("integer overflow")?;
            } else if self.take(b'-') {
                value = value
                    .checked_sub(self.parse_term()?)
                    .ok_or("integer overflow")?;
            } else {
                return Ok(value);
            }
        }
    }

    fn parse_term(&mut self) -> Result<i64, &'static str> {
        let mut value = self.parse_unary()?;
        loop {
            if self.take(b'*') {
                value = value
                    .checked_mul(self.parse_unary()?)
                    .ok_or("integer overflow")?;
            } else if self.take(b'/') {
                let rhs = self.parse_unary()?;
                value = value.checked_div(rhs).ok_or("division error")?;
            } else if self.take(b'%') {
                let rhs = self.parse_unary()?;
                value = value.checked_rem(rhs).ok_or("division error")?;
            } else {
                return Ok(value);
            }
        }
    }

    fn parse_unary(&mut self) -> Result<i64, &'static str> {
        if self.take(b'+') {
            self.parse_unary()
        } else if self.take(b'-') {
            self.parse_unary()?.checked_neg().ok_or("integer overflow")
        } else {
            self.parse_primary()
        }
    }

    fn parse_primary(&mut self) -> Result<i64, &'static str> {
        if self.take(b'(') {
            let value = self.parse_expr()?;
            if !self.take(b')') {
                return Err("missing ')'");
            }
            Ok(value)
        } else {
            self.parse_number()
        }
    }

    fn parse_number(&mut self) -> Result<i64, &'static str> {
        self.skip_spaces();
        let start = self.pos;
        let mut value = 0i64;
        while self.pos < self.input.len() && self.input[self.pos].is_ascii_digit() {
            let digit = (self.input[self.pos] - b'0') as i64;
            value = value
                .checked_mul(10)
                .and_then(|v| v.checked_add(digit))
                .ok_or("integer overflow")?;
            self.pos += 1;
        }
        if self.pos == start {
            Err("number expected")
        } else {
            Ok(value)
        }
    }
}

fn evaluate(expression: &str) -> Result<i64, &'static str> {
    Parser::new(expression).parse()
}

fn read_expression(line: &mut String) {
    line.clear();
    loop {
        let byte = getchar();
        match byte {
            0x0a | 0x0d => {
                println!("");
                return;
            }
            0x08 | 0x7f => {
                if line.pop().is_some() {
                    print!("{}{}{}", 0x08 as char, ' ', 0x08 as char);
                }
            }
            32..=126 => {
                let ch = byte as char;
                if line.len() < MAX_LINE {
                    line.push(ch);
                    print!("{}", ch);
                }
            }
            _ => {}
        }
    }
}

#[unsafe(no_mangle)]
pub fn main() -> i32 {
    println!("rCore Calculator - integer +, -, *, /, %, ()");
    println!("Type an expression, or 'q' to return to the shell.");
    let mut line = String::with_capacity(MAX_LINE + 1);
    print!("{}", PROMPT);
    loop {
        read_expression(&mut line);
        let input = line.trim();
        if input == "q" || input == "quit" || input == "exit" {
            println!("calculator: bye");
            return 0;
        }
        if input.is_empty() {
            print!("{}", PROMPT);
            continue;
        }
        match evaluate(input) {
            Ok(value) => {
                println!("= {}", value);
            }
            Err(error) => {
                println!("error: {}", error);
            }
        }
        print!("{}", PROMPT);
    }
}
