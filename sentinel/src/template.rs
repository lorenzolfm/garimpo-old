pub const LINE_MAX_CHARS: usize = 1_024;
pub const TEMPLATE_MAX_CHARS: usize = 240;
pub const DISTINCT_MAX: usize = 1_024;
pub const NUMBER: &str = "<num>";
pub const HEX: &str = "<hex>";
pub const ID: &str = "<id>";
pub const UUID: &str = "<uuid>";

const HEX_MIN_LEN: usize = 6;
const ID_MIN_LEN: usize = 12;
const ID_MIN_DIGITS: usize = 3;
const UNIT_MAX_LEN: usize = 3;
const UUID_LEN: usize = 36;

const _: () = assert!(TEMPLATE_MAX_CHARS <= LINE_MAX_CHARS);
const _: () = assert!(DISTINCT_MAX > 0);

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TemplateCount {
    pub(crate) template: String,
    pub(crate) count: usize,
    pub(crate) example: String,
}

impl TemplateCount {
    #[must_use]
    pub fn template(&self) -> &str {
        &self.template
    }

    #[must_use]
    pub const fn count(&self) -> usize {
        self.count
    }

    #[must_use]
    pub fn example(&self) -> &str {
        &self.example
    }
}

#[must_use]
pub fn clean(line: &str) -> String {
    let mut out = String::with_capacity(line.len().min(LINE_MAX_CHARS));
    let mut chars = line.chars().peekable();
    let mut count = 0_usize;
    let mut pending_space = false;
    while let Some(character) = chars.next() {
        if character == '\u{1b}' {
            skip_escape(&mut chars);
            continue;
        }
        if character.is_whitespace() || character.is_control() {
            pending_space = !out.is_empty();
            continue;
        }
        if crate::finding::is_invisible(character) {
            continue;
        }
        let needed = if pending_space { 2 } else { 1 };
        if count + needed > LINE_MAX_CHARS {
            break;
        }
        if pending_space {
            out.push(' ');
            count += 1;
            pending_space = false;
        }
        out.push(character);
        count += 1;
    }
    let stripped = strip_timestamp(&out);
    if stripped.len() == out.len() {
        return out;
    }
    stripped.to_owned()
}

fn skip_escape(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match chars.peek() {
        Some('[') => {
            chars.next();
            for next in chars.by_ref() {
                if ('\u{40}'..='\u{7e}').contains(&next) {
                    break;
                }
            }
        },
        Some(']') => {
            chars.next();
            while let Some(next) = chars.next() {
                if next == '\u{7}' {
                    break;
                }
                if next == '\u{1b}' {
                    if chars.peek() == Some(&'\\') {
                        chars.next();
                    }
                    break;
                }
            }
        },
        Some(_) => {
            chars.next();
        },
        None => {},
    }
}

fn strip_timestamp(line: &str) -> &str {
    let bytes = line.as_bytes();
    let opened = usize::from(bytes.first() == Some(&b'['));
    let date = bytes.get(opened..opened + 10);
    let is_date = date.is_some_and(|date| {
        date.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        })
    });
    if !is_date {
        return line;
    }
    let mut end = opened + 10;
    while let Some(byte) = bytes.get(end) {
        if byte.is_ascii_digit() || b"-:.,TZ+".contains(byte) {
            end += 1;
            continue;
        }
        if *byte == b' ' && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) && end < opened + 12
        {
            end += 1;
            continue;
        }
        break;
    }
    if opened == 1 && bytes.get(end) == Some(&b']') {
        end += 1;
    }
    line[end..].trim_start()
}

#[must_use]
pub fn template(line: &str) -> String {
    let cleaned = clean(line);
    let unuuided = mask_uuids(&cleaned);
    let mut out = String::with_capacity(unuuided.len());
    let mut word = String::new();
    for character in unuuided.chars() {
        if character.is_ascii_alphanumeric() {
            word.push(character);
            continue;
        }
        if !word.is_empty() {
            out.push_str(&mask_word(&word));
            word.clear();
        }
        out.push(character);
    }
    if !word.is_empty() {
        out.push_str(&mask_word(&word));
    }
    let collapsed = collapse_repeats(&out);
    crate::finding::one_line(&collapsed, TEMPLATE_MAX_CHARS)
}

fn mask_uuids(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut index = 0_usize;
    let mut copied = 0_usize;
    while index + UUID_LEN <= bytes.len() {
        let boundary_before = index == 0 || !bytes[index - 1].is_ascii_alphanumeric();
        let boundary_after =
            bytes.get(index + UUID_LEN).is_none_or(|byte| !byte.is_ascii_alphanumeric());
        if boundary_before && boundary_after && is_uuid(&bytes[index..index + UUID_LEN]) {
            out.push_str(&text[copied..index]);
            out.push_str(UUID);
            index += UUID_LEN;
            copied = index;
            continue;
        }
        index += 1;
    }
    out.push_str(&text[copied..]);
    out
}

fn is_uuid(bytes: &[u8]) -> bool {
    bytes.len() == UUID_LEN
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

fn mask_word(word: &str) -> std::borrow::Cow<'_, str> {
    let bytes = word.as_bytes();
    let digits = bytes.iter().filter(|byte| byte.is_ascii_digit()).count();
    if digits == 0 {
        return std::borrow::Cow::Borrowed(word);
    }
    if digits == bytes.len() {
        return std::borrow::Cow::Borrowed(NUMBER);
    }
    if (word.starts_with("0x") || word.starts_with("0X"))
        && bytes.len() > 2
        && bytes[2..].iter().all(u8::is_ascii_hexdigit)
    {
        return std::borrow::Cow::Borrowed(HEX);
    }
    let leading = bytes.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let unit = &word[leading..];
    if leading > 0
        && unit.len() <= UNIT_MAX_LEN
        && unit.bytes().all(|byte| byte.is_ascii_alphabetic())
    {
        return std::borrow::Cow::Owned(format!("{NUMBER}{unit}"));
    }
    if bytes.len() >= HEX_MIN_LEN && bytes.iter().all(u8::is_ascii_hexdigit) {
        return std::borrow::Cow::Borrowed(HEX);
    }
    if bytes.len() >= ID_MIN_LEN && digits >= ID_MIN_DIGITS {
        return std::borrow::Cow::Borrowed(ID);
    }
    let mut out = String::with_capacity(word.len());
    let mut in_digits = false;
    for character in word.chars() {
        if character.is_ascii_digit() {
            if !in_digits {
                out.push_str(NUMBER);
            }
            in_digits = true;
        } else {
            out.push(character);
            in_digits = false;
        }
    }
    std::borrow::Cow::Owned(out)
}

fn collapse_repeats(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(NUMBER) {
        out.push_str(&rest[..at]);
        out.push_str(NUMBER);
        rest = &rest[at + NUMBER.len()..];
        while let Some(separator) = rest.chars().next() {
            if !matches!(separator, '.' | ':' | ',' | '/' | '-') {
                break;
            }
            let after = &rest[separator.len_utf8()..];
            if !after.starts_with(NUMBER) {
                break;
            }
            rest = &after[NUMBER.len()..];
        }
    }
    out.push_str(rest);
    out
}

#[must_use]
pub fn cluster<'l>(lines: impl IntoIterator<Item = &'l str>, top: usize) -> Vec<TemplateCount> {
    let mut counts: std::collections::BTreeMap<String, (usize, String)> =
        std::collections::BTreeMap::new();
    let mut overflow = 0_usize;
    for line in lines {
        let key = template(line);
        if key.is_empty() {
            continue;
        }
        if let Some(entry) = counts.get_mut(&key) {
            entry.0 += 1;
            continue;
        }
        if counts.len() >= DISTINCT_MAX {
            overflow += 1;
            continue;
        }
        let example = crate::finding::one_line(&clean(line), LINE_MAX_CHARS);
        counts.insert(key, (1, example));
    }
    let mut ranked: Vec<TemplateCount> = counts
        .into_iter()
        .map(|(template, (count, example))| TemplateCount { template, count, example })
        .collect();
    ranked.sort_by(|left, right| {
        right.count.cmp(&left.count).then_with(|| left.template.cmp(&right.template))
    });
    ranked.truncate(top);
    if overflow > 0 && ranked.len() < top {
        ranked.push(TemplateCount {
            template: "<other templates>".to_owned(),
            count: overflow,
            example: String::new(),
        });
    }
    ranked
}
