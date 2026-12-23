//! Northwood's line-oriented YamlConfig dialect. Prefixes, spaces and key order matter.

use std::{
    cell::RefCell,
    collections::{hash_map::Entry, HashMap},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    str::FromStr,
    time::{SystemTime, UNIX_EPOCH},
};
use tracing::warn;

/// Filtered reads are a snapshot. CommentInvalid edits only the unfiltered file
/// until Reload, so duplicate keys continue to resolve to the original first hit.
#[derive(Clone, Default)]
pub struct YamlConfig {
    path: Option<PathBuf>,
    templates: PathBuf,
    data: Vec<String>,
    unfiltered: RefCell<Vec<String>>,
    pub disable_validation: bool,
    after_adding: bool,
}

fn read_lines(path: &Path) -> io::Result<Vec<String>> {
    let text = fs::read_to_string(path)?;
    Ok(text
        .strip_prefix('\u{feff}')
        .unwrap_or(&text)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .split_terminator('\n')
        .map(str::to_owned)
        .collect())
}

fn write_lines(path: &Path, lines: &[String]) -> io::Result<()> {
    let end = if cfg!(windows) { "\r\n" } else { "\n" };
    let mut text = String::new();
    for line in lines {
        text.push_str(line);
        text.push_str(end);
    }
    fs::write(path, text)
}

pub fn filter(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter(|s| {
            !s.is_empty() && !s.starts_with('#') && (s.starts_with(" - ") || s.contains(':'))
        })
        .cloned()
        .collect()
}

pub fn parse_comma_separated_string(data: &str) -> Option<Vec<String>> {
    let inner = data.trim().strip_prefix('[')?.strip_suffix(']')?;
    Some(
        inner
            .replace(", ", ",")
            .split(',')
            .map(str::to_owned)
            .collect(),
    )
}

fn parse_char(value: &str) -> Option<char> {
    value.parse::<char>().ok().filter(|c| c.len_utf16() == 1)
}

fn parse_bool(value: &str) -> Option<bool> {
    let value = value.trim_matches(|ch: char| ch.is_whitespace() || ch == '\0');
    if value.eq_ignore_ascii_case("true") {
        Some(true)
    } else if value.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

// Approximate NumberStyles.Any + InvariantCulture with Rust's range-checked
// parsers. Allow whitespace and leading signs, but not currency, parentheses,
// trailing signs, grouping or integral values written with decimals/exponents.
fn number<T: FromStr>(value: &str) -> Option<T> {
    value.trim().parse().ok()
}

fn float<T: FromStr>(value: &str) -> Option<T> {
    number(&value.replace(',', "."))
}

macro_rules! getters {
    ($($scalar:ident, $list:ident, $ty:ty, $label:literal, $parse:expr, $parse_item:expr;)*) => {$(
        pub fn $scalar(&self, key: &str, default: $ty) -> $ty {
            let raw = self.get_raw_string(key);
            if raw.eq_ignore_ascii_case("default") {
                return default;
            }
            $parse(raw).unwrap_or_else(|| {
                self.comment_invalid(key, $label);
                default
            })
        }

        /// Like List.Select(Parse), a malformed item fails the whole conversion.
        pub fn $list(&self, key: &str) -> io::Result<Vec<$ty>> {
            self.get_string_list(key).into_iter().enumerate().map(|(i, item)| {
                $parse_item(&item).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData,
                    format!("invalid {} in {key} at index {i}", $label)))
            }).collect()
        }
    )*};
}

impl YamlConfig {
    pub fn load(path: impl AsRef<Path>, disable_validation: bool) -> io::Result<Self> {
        Self::load_with_templates(path, disable_validation, "ConfigTemplates")
    }

    pub fn load_with_templates(
        path: impl AsRef<Path>,
        disable_validation: bool,
        templates: impl AsRef<Path>,
    ) -> io::Result<Self> {
        let mut config = Self {
            path: Some(path.as_ref().to_owned()),
            templates: templates.as_ref().to_owned(),
            disable_validation,
            ..Self::default()
        };
        config.reload()?;
        Ok(config)
    }

    /// Virtual configs expose RawData directly, including comments.
    pub fn from_lines(lines: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            data: lines.into_iter().map(Into::into).collect(),
            ..Self::default()
        }
    }

    pub fn from_text(text: &str) -> Self {
        Self::from_lines(text.lines())
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn is_virtual(&self) -> bool {
        self.path.is_none()
    }

    pub fn raw_data(&self) -> &[String] {
        &self.data
    }

    pub fn reload(&mut self) -> io::Result<bool> {
        let Some(path) = &self.path else {
            return Ok(false);
        };
        let mut raw = read_lines(path)?;
        if !self.disable_validation {
            remove_invalid(path, &mut raw)?;
            if !self.after_adding && path.ends_with("config_gameplay.txt") {
                let template = self.templates.join("config_gameplay.template.txt");
                if template.is_file() {
                    add_missing_template_keys(path, &read_lines(&template)?)?;
                    self.after_adding = true;
                    raw = read_lines(path)?;
                }
            }
        }
        self.data = filter(&raw);
        *self.unfiltered.get_mut() = raw;
        Ok(true)
    }

    fn comment_invalid(&self, key: &str, kind: &str) {
        warn!(key, kind, "Invalid config value, using default");
        let Some(path) = &self.path else { return };
        if self.disable_validation {
            return;
        }
        let prefix = format!("{key}: ");
        let mut lines = self.unfiltered.borrow_mut();
        for line in lines.iter_mut().filter(|line| line.starts_with(&prefix)) {
            *line = format!("#INVALID {kind} - {line}");
        }
        if let Err(error) = write_lines(path, &lines) {
            warn!(%error, key, "Failed to comment invalid config value");
        }
    }

    pub fn try_get_string(&self, key: &str) -> Option<&str> {
        self.data
            .iter()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
    }

    pub fn get_raw_string(&self, key: &str) -> &str {
        self.try_get_string(key).unwrap_or("default")
    }

    pub fn get_string(&self, key: &str, default: &str) -> String {
        match self.get_raw_string(key) {
            "default" => default,
            value => value,
        }
        .to_owned()
    }

    // Decimal is represented by f64. List.Parse uses the invariant decimal
    // point, without the comma substitution performed by scalar getters.
    getters! {
        get_bool, get_bool_list, bool, "BOOL", parse_bool, parse_bool;
        get_byte, get_byte_list, u8, "BYTE", number, number;
        get_sbyte, get_sbyte_list, i8, "SBYTE", number, number;
        get_short, get_short_list, i16, "SHORT", number, number;
        get_ushort, get_ushort_list, u16, "USHORT", number, number;
        get_int, get_int_list, i32, "INT", number, number;
        get_uint, get_uint_list, u32, "UINT", number, number;
        get_long, get_long_list, i64, "LONG", number, number;
        get_ulong, get_ulong_list, u64, "ULONG", number, number;
        get_float, get_float_list, f32, "FLOAT", float, number;
        get_double, get_double_list, f64, "DOUBLE", float, number;
        get_decimal, get_decimal_list, f64, "DECIMAL", float, number;
        get_char, get_char_list, char, "CHAR", parse_char, parse_char;
    }

    pub fn get_string_collection(&self, key: &str, collection: &mut Vec<String>) {
        collection.clear();
        let mut active = false;
        let prefix = format!("{key}:");
        for line in &self.data {
            if line.starts_with(key) && line.trim_end().ends_with("[]") {
                break;
            }
            if let Some(rest) = line.strip_prefix(&prefix) {
                if let Some(value) = rest.strip_prefix(' ') {
                    if let Some(items) = parse_comma_separated_string(value) {
                        collection.extend(items);
                        break;
                    }
                }
                active = true;
            } else if active {
                if let Some(value) = line.strip_prefix(" - ") {
                    collection.push(value.trim_end().to_owned());
                } else if !line.starts_with('#') {
                    break;
                }
            }
        }
    }

    pub fn get_string_list(&self, key: &str) -> Vec<String> {
        let mut items = vec![];
        self.get_string_collection(key, &mut items);
        items
    }

    pub fn get_string_dictionary(&self, key: &str) -> HashMap<String, String> {
        let mut dict = HashMap::new();
        for item in self.get_string_list(key) {
            let Some((subkey, value)) = item.split_once(": ") else {
                warn!(key, "Skipping dictionary entry without ': '");
                continue;
            };
            match dict.entry(subkey.to_owned()) {
                Entry::Vacant(entry) => {
                    entry.insert(value.to_owned());
                }
                Entry::Occupied(_) => warn!(key, subkey, "Skipping duplicate dictionary key"),
            }
        }
        dict
    }

    pub fn get_keys(&self) -> impl Iterator<Item = &str> {
        self.data
            .iter()
            .filter_map(|line| line.split_once(':').map(|(key, _)| key))
    }

    pub fn is_list(&self, key: &str) -> bool {
        let prefix = format!("{key}:");
        self.data
            .iter()
            .skip_while(|line| !line.starts_with(&prefix))
            .find(|line| !line.starts_with('#') && !line.starts_with(&prefix))
            .is_some_and(|line| line.starts_with(" - "))
    }

    fn edit(&mut self, change: impl FnOnce(&mut Vec<String>, bool) -> bool) -> io::Result<()> {
        self.reload()?;
        let Some(path) = &self.path else {
            change(&mut self.data, true);
            return Ok(());
        };
        let lines = self.unfiltered.get_mut();
        if change(lines, false) {
            write_lines(path, lines)?;
        }
        self.reload()?;
        Ok(())
    }

    /// None removes the first matching line. C# virtual setters only persist
    /// replacements, as insertions and removals happen on a temporary list.
    pub fn set_string(&mut self, key: &str, value: Option<&str>) -> io::Result<()> {
        let prefix = format!("{key}: ");
        self.edit(|lines, memory| {
            match (
                lines.iter().position(|line| line.starts_with(&prefix)),
                value,
            ) {
                (Some(i), Some(value)) => lines[i] = format!("{prefix}{value}"),
                (Some(i), None) if !memory => {
                    lines.remove(i);
                }
                (None, _) if !memory => {
                    lines.push(format!("{prefix}{}", value.unwrap_or_default()))
                }
                _ => return false,
            }
            true
        })
    }

    pub fn set_string_list_item(
        &mut self,
        key: &str,
        value: Option<&str>,
        new_value: Option<&str>,
    ) -> io::Result<()> {
        let prefix = format!("{key}:");
        self.edit(|lines, memory| {
            let mut active = false;
            for i in 0..lines.len() {
                let line = &lines[i];
                if line.starts_with(&prefix) {
                    active = true;
                } else if active {
                    if value.is_some() && line.strip_prefix(" - ") == value {
                        if let Some(new_value) = new_value {
                            lines[i] = format!(" - {new_value}");
                        } else if !memory {
                            lines.remove(i);
                        }
                        return true;
                    }
                    if !line.starts_with(" - ") && !line.starts_with('#') {
                        if value.is_some() && !memory {
                            lines.insert(i, format!(" - {}", new_value.unwrap_or_default()));
                            return true;
                        }
                        break;
                    }
                }
            }
            false
        })
    }

    /// None removes the entry. A missing key gets its entry at the end of the file.
    pub fn set_string_dictionary_item(&mut self, key: &str, subkey: &str, value: Option<&str>) -> io::Result<()> {
        let (prefix, item) = (format!("{key}:"), format!(" - {subkey}: "));
        self.edit(|lines, memory| {
            let mut active = false;
            for i in 0..lines.len() {
                let line = &lines[i];
                if line.starts_with(&prefix) {
                    active = true;
                } else if active && line.starts_with(&item) {
                    match value {
                        Some(value) => lines[i] = format!("{item}{value}"),
                        None if memory => return false,
                        None => {
                            lines.remove(i);
                        }
                    }
                    return true;
                } else if active && !line.starts_with(" - ") && !line.starts_with('#') {
                    if let (Some(value), false) = (value, memory) {
                        lines.insert(i, format!("{item}{value}"));
                    }
                    return !memory;
                }
            }
            if !memory {
                lines.push(format!("{item}{}", value.unwrap_or_default()));
            }
            !memory
        })
    }

    pub fn make_virtual(&mut self) {
        if self.path.take().is_some() {
            self.data = std::mem::take(self.unfiltered.get_mut());
        }
    }

    /// Preserve the 15.0.0 Merge quirk: LINQ Append's result is discarded,
    /// and SetString cannot insert a missing key after switching to virtual.
    /// Only keys exposed by switching to unfiltered RawData can be replaced.
    pub fn merge(&mut self, other: &Self) -> io::Result<()> {
        let existing: std::collections::HashSet<_> = self.get_keys().map(str::to_owned).collect();
        self.make_virtual();
        for key in other.get_keys() {
            if !existing.contains(key) && !other.is_list(key) {
                self.set_string(key, Some(other.get_raw_string(key)))?;
            }
        }
        Ok(())
    }
}

fn remove_invalid(path: &Path, lines: &mut [String]) -> io::Result<()> {
    let mut changed = false;
    for line in lines.iter_mut() {
        if !line.starts_with('#')
            && !line.starts_with(" -")
            && !line.contains(':')
            && !line.trim_matches(' ').is_empty()
        {
            *line = format!("#INVALID - {line}");
            changed = true;
        }
    }
    if changed {
        write_lines(path, lines)?;
    }
    Ok(())
}

// SystemTime exposes UTC only. Use Gregorian days since the Unix epoch for
// the validator's yyyy/MM/dd HH:mm:ss stamp without a time-zone dependency.
fn timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut days = seconds / 86400;
    let mut year = 1970;
    let february = loop {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let length = if leap { 366 } else { 365 };
        if days < length {
            break if leap { 29 } else { 28 };
        }
        days -= length;
        year += 1;
    };
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < length {
            break;
        }
        month += 1;
        days -= length;
    }
    format!(
        "{year}/{month:02}/{:02} {:02}:{:02}:{:02}",
        days + 1,
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn add_missing_template_keys(path: &Path, template: &[String]) -> io::Result<()> {
    let text = fs::read_to_string(path)?;
    let mut scalars = Vec::new();
    let mut lists = Vec::new();
    for (i, line) in template.iter().enumerate() {
        if line.starts_with('#') || line.starts_with(" -") {
            continue;
        }
        let Some((key, _)) = line.split_once(':') else {
            continue;
        };
        if line.ends_with("[]")
            || template
                .get(i + 1)
                .is_some_and(|next| next.starts_with(" -"))
        {
            if !text.contains(line) {
                lists.push(line);
            }
        } else if !text.contains(&format!("{key}:")) {
            scalars.push(format!("{key}: default"));
        }
    }
    if scalars.is_empty() && lists.is_empty() {
        return Ok(());
    }
    let mut file = fs::OpenOptions::new().append(true).open(path)?;
    let header = format!(
        "\r\n\r\n#ADDED BY CONFIG VALIDATOR - {} Game version: 15.0.0-public-beta-2-78f82a89\r\n",
        timestamp()
    );
    if !scalars.is_empty() {
        write!(file, "{header}{}", scalars.join("\r\n"))?;
    }
    for key in lists {
        let mut lines = vec!["#LIST", key.as_str()];
        let mut active = false;
        for line in template {
            if line.starts_with(key) {
                if line.ends_with("[]") {
                    lines = vec!["#LIST - [] equals to empty", line];
                    break;
                }
                active = true;
            } else if active {
                if line.starts_with(" - ") {
                    lines.push(line);
                } else if !line.starts_with('#') {
                    break;
                }
            }
        }
        write!(file, "{header}{}", lines.join("\r\n"))?;
    }
    Ok(())
}
