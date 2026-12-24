//! Minimal, allocation-free JSON scanning with borrowed or decoded strings.

use std::borrow::Cow;

const MAX_DEPTH: u8 = 64;

/// A cursor over a JSON document.
#[derive(Clone)]
pub(super) struct JsonParser<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> JsonParser<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        Self { text, pos: 0 }
    }

    pub(super) fn skip_ws(&mut self) {
        let bytes = self.text.as_bytes();
        while matches!(bytes.get(self.pos), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.pos += 1;
        }
    }

    pub(super) fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    pub(super) fn take(&mut self, expected: u8) -> bool {
        if self.peek() == Some(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    /// Parses a JSON string, borrowing the raw slice when it has no escapes.
    pub(super) fn parse_string(&mut self) -> Option<Cow<'a, str>> {
        self.skip_ws();
        if !self.take(b'"') {
            return None;
        }
        let bytes = self.text.as_bytes();
        let start = self.pos;
        let mut index = start;
        let mut escaped = false;
        loop {
            match *bytes.get(index)? {
                b'"' => {
                    let raw = &self.text[start..index];
                    self.pos = index + 1;
                    if escaped {
                        return decode_string(raw).map(Cow::Owned);
                    }
                    return Some(Cow::Borrowed(raw));
                }
                b'\\' => {
                    escaped = true;
                    index += 1;
                    match *bytes.get(index)? {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {
                            index += 1;
                        }
                        b'u' => {
                            index += 1;
                            for _ in 0..4 {
                                if !bytes.get(index)?.is_ascii_hexdigit() {
                                    return None;
                                }
                                index += 1;
                            }
                        }
                        _ => return None,
                    }
                }
                byte if byte < 0x20 => return None,
                _ => index += 1,
            }
        }
    }

    /// Skips any JSON value.
    pub(super) fn skip_value(&mut self) -> Option<()> {
        self.skip_value_at(0)
    }

    fn skip_value_at(&mut self, depth: u8) -> Option<()> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'"' => self.skip_string(),
            b'{' => self.skip_object(depth),
            b'[' => self.skip_array(depth),
            b't' => self.consume_literal(b"true"),
            b'f' => self.consume_literal(b"false"),
            b'n' => self.consume_literal(b"null"),
            b'-' | b'0'..=b'9' => self.skip_number(),
            _ => None,
        }
    }

    fn skip_string(&mut self) -> Option<()> {
        if !self.take(b'"') {
            return None;
        }
        let bytes = self.text.as_bytes();
        loop {
            match *bytes.get(self.pos)? {
                b'"' => {
                    self.pos += 1;
                    return Some(());
                }
                b'\\' => {
                    self.pos += 1;
                    match *bytes.get(self.pos)? {
                        b'u' => {
                            self.pos += 1;
                            for _ in 0..4 {
                                if !bytes.get(self.pos)?.is_ascii_hexdigit() {
                                    return None;
                                }
                                self.pos += 1;
                            }
                        }
                        _ => self.pos += 1,
                    }
                }
                byte if byte < 0x20 => return None,
                _ => self.pos += 1,
            }
        }
    }

    fn skip_object(&mut self, depth: u8) -> Option<()> {
        self.pos += 1;
        self.skip_ws();
        if self.take(b'}') {
            return Some(());
        }
        loop {
            self.skip_string()?;
            self.skip_ws();
            if !self.take(b':') {
                return None;
            }
            self.skip_value_at(depth + 1)?;
            self.skip_ws();
            if self.take(b',') {
                self.skip_ws();
                continue;
            }
            return self.take(b'}').then_some(());
        }
    }

    fn skip_array(&mut self, depth: u8) -> Option<()> {
        self.pos += 1;
        self.skip_ws();
        if self.take(b']') {
            return Some(());
        }
        loop {
            self.skip_value_at(depth + 1)?;
            self.skip_ws();
            if self.take(b',') {
                self.skip_ws();
                continue;
            }
            return self.take(b']').then_some(());
        }
    }

    fn consume_literal(&mut self, literal: &[u8]) -> Option<()> {
        let end = self.pos.checked_add(literal.len())?;
        if self.text.as_bytes().get(self.pos..end)? == literal {
            self.pos = end;
            Some(())
        } else {
            None
        }
    }

    fn skip_number(&mut self) -> Option<()> {
        let bytes = self.text.as_bytes();
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let digits_start = self.pos;
        while matches!(bytes.get(self.pos), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == digits_start {
            return None;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let fraction_start = self.pos;
            while matches!(bytes.get(self.pos), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == fraction_start {
                return None;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exponent_start = self.pos;
            while matches!(bytes.get(self.pos), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == exponent_start {
                return None;
            }
        }
        Some(())
    }
}

fn decode_string(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut output = String::with_capacity(raw.len());
    let mut index = 0;
    let mut segment_start = 0;
    while index < bytes.len() {
        if bytes[index] != b'\\' {
            index += 1;
            continue;
        }
        output.push_str(&raw[segment_start..index]);
        index += 1;
        let escaped = *bytes.get(index)?;
        index += 1;
        match escaped {
            b'"' => output.push('"'),
            b'\\' => output.push('\\'),
            b'/' => output.push('/'),
            b'b' => output.push('\u{0008}'),
            b'f' => output.push('\u{000c}'),
            b'n' => output.push('\n'),
            b'r' => output.push('\r'),
            b't' => output.push('\t'),
            b'u' => {
                let (character, consumed) = decode_unicode_escape(bytes, index)?;
                output.push(character);
                index += consumed;
            }
            _ => return None,
        }
        segment_start = index;
    }
    output.push_str(&raw[segment_start..]);
    Some(output)
}

fn decode_unicode_escape(bytes: &[u8], start: usize) -> Option<(char, usize)> {
    let first = hex4(bytes, start)?;
    let after_first = start + 4;
    if (0xd800..=0xdbff).contains(&first) {
        if bytes.get(after_first) == Some(&b'\\') && bytes.get(after_first + 1) == Some(&b'u') {
            let second = hex4(bytes, after_first + 2);
            if let Some(second) = second
                && (0xdc00..=0xdfff).contains(&second)
            {
                let code = 0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00);
                if let Some(character) = char::from_u32(code) {
                    return Some((character, 10));
                }
            }
        }
        return Some(('\u{fffd}', 4));
    }
    if (0xdc00..=0xdfff).contains(&first) {
        return Some(('\u{fffd}', 4));
    }
    char::from_u32(first).map(|character| (character, 4))
}

fn hex4(bytes: &[u8], start: usize) -> Option<u32> {
    let mut value = 0;
    for &byte in bytes.get(start..start + 4)? {
        value = (value << 4) | (byte as char).to_digit(16)?;
    }
    Some(value)
}
