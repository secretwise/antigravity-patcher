use std::env;
use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{Error as IoError, ErrorKind, Read, Write};
#[cfg(windows)]
use std::io::{Seek, SeekFrom};
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::Command;
#[cfg(not(windows))]
use std::time::{SystemTime, UNIX_EPOCH};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ide,
    Manager,
    Agy,
    Vscode,
}

impl Kind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "ide" => Some(Self::Ide),
            "manager" | "antigravity" => Some(Self::Manager),
            "agy" | "cli" => Some(Self::Agy),
            "vscode" | "extension" => Some(Self::Vscode),
            _ => None,
        }
    }

    fn backup_suffix(self) -> &'static str {
        match self {
            Self::Ide => ".bak",
            Self::Manager | Self::Agy => ".agybak",
            Self::Vscode => ".vscodebak",
        }
    }
}

#[derive(Clone)]
enum Atom {
    Byte(u8),
    Any,
    OneOf(&'static [u8]),
}

fn exact(bytes: &[u8]) -> Vec<Atom> {
    bytes.iter().copied().map(Atom::Byte).collect()
}

fn any(count: usize) -> Vec<Atom> {
    vec![Atom::Any; count]
}

fn one_of(bytes: &'static [u8]) -> Atom {
    Atom::OneOf(bytes)
}

fn join(parts: Vec<Vec<Atom>>) -> Vec<Atom> {
    parts.into_iter().flatten().collect()
}

fn pattern_matches(data: &[u8], pattern: &[Atom], start: usize) -> bool {
    pattern.iter().enumerate().all(|(offset, atom)| {
        let value = data[start + offset];
        match atom {
            Atom::Byte(expected) => value == *expected,
            Atom::Any => true,
            Atom::OneOf(values) => values.contains(&value),
        }
    })
}

fn atom_matches(value: u8, atom: &Atom) -> bool {
    match atom {
        Atom::Byte(expected) => value == *expected,
        Atom::Any => true,
        Atom::OneOf(values) => values.contains(&value),
    }
}

fn find_matches(data: &[u8], pattern: &[Atom]) -> Vec<usize> {
    if pattern.is_empty() || pattern.len() > data.len() {
        return Vec::new();
    }
    let (anchor_offset, anchor) = pattern
        .iter()
        .enumerate()
        .min_by_key(|(_, atom)| match atom {
            Atom::Byte(_) => 0,
            Atom::OneOf(values) => values.len(),
            Atom::Any => usize::MAX,
        })
        .unwrap();
    let mut matches = Vec::new();
    for start in 0..=data.len() - pattern.len() {
        if atom_matches(data[start + anchor_offset], anchor)
            && pattern_matches(data, pattern, start)
        {
            matches.push(start);
        }
    }
    matches
}

struct Gate {
    signatures: Vec<Vec<Atom>>,
    patched: Vec<Vec<Atom>>,
    offset: usize,
    fix: Vec<u8>,
    description: &'static str,
    allow_multiple: bool,
}

impl Gate {
    fn new(
        signatures: Vec<Vec<Atom>>,
        offset: usize,
        fix: &[u8],
        description: &'static str,
        allow_multiple: bool,
    ) -> Self {
        let patched = signatures
            .iter()
            .map(|signature| {
                let mut pattern = signature.clone();
                for (index, byte) in fix.iter().enumerate() {
                    pattern[offset + index] = Atom::Byte(*byte);
                }
                pattern
            })
            .collect();
        Self {
            signatures,
            patched,
            offset,
            fix: fix.to_vec(),
            description,
            allow_multiple,
        }
    }

    fn resolve(&self, data: &[u8]) -> std::result::Result<(bool, Vec<usize>), String> {
        let unpatched: Vec<usize> = self
            .signatures
            .iter()
            .flat_map(|pattern| find_matches(data, pattern))
            .map(|start| start + self.offset)
            .collect();
        let unpatched = unique(unpatched);
        if !unpatched.is_empty() {
            if !self.allow_multiple && unpatched.len() != 1 {
                return Err(format!("signature is ambiguous ({} matches)", unpatched.len()));
            }
            return Ok((false, unpatched));
        }
        let patched: Vec<usize> = self
            .patched
            .iter()
            .flat_map(|pattern| find_matches(data, pattern))
            .map(|start| start + self.offset)
            .collect();
        let patched = unique(patched);
        if patched.is_empty() {
            return Err("signature not found".to_owned());
        }
        Ok((true, patched))
    }
}

fn unique(mut offsets: Vec<usize>) -> Vec<usize> {
    offsets.sort_unstable();
    offsets.dedup();
    offsets
}

fn gates(kind: Kind) -> Vec<Gate> {
    match kind {
        Kind::Manager => {
            let x64 = join(vec![
                exact(&[0x80, 0x78, 0x08, 0x00, 0x74]),
                any(1),
                exact(&[0x48, 0x8b]),
                any(1),
                exact(&[0x24]),
                any(1),
                exact(&[0x48, 0x89]),
                any(1),
                exact(&[0x60]),
            ]);
            let mut arm64 = Vec::new();
            for setup_instructions in [1, 2] {
                arm64.push(join(vec![
                    exact(&[0x03, 0x20, 0x40, 0x39]),
                    vec![
                        one_of(&[0x03, 0x23, 0x43, 0x63, 0x83, 0xa3, 0xc3, 0xe3]),
                        Atom::Any,
                        Atom::Any,
                        Atom::Byte(0x36),
                    ],
                    any(setup_instructions * 4),
                    exact(&[0x03, 0x10, 0x06, 0xa9]),
                ]));
            }
            vec![
                Gate::new(
                    vec![x64],
                    0,
                    &[0xc6, 0x40, 0x08, 0x01, 0x90, 0x90],
                    "valid authentication flag (x64)",
                    false,
                ),
                Gate::new(
                    arm64,
                    0,
                    &[0x23, 0x00, 0x80, 0x52, 0x03, 0x20, 0x00, 0x39],
                    "valid authentication flag (arm64)",
                    false,
                ),
            ]
        }
        Kind::Agy => {
            let x64 = join(vec![
                exact(&[0x48, 0x85, 0xc0, 0x0f, 0x84]),
                any(4),
                exact(&[0x80, 0x78, 0x08, 0x00, 0x0f, 0x85]),
                any(4),
            ]);

            let mut arm64 = Vec::new();
            for suffix in [
                &[0xe0, 0x4b, 0x00, 0xf9, 0xe1, 0x33, 0x00, 0xf9, 0xe2, 0x43, 0x00, 0xf9][..],
                &[
                    0xe0, 0x4f, 0x00, 0xf9, 0xe1, 0x33, 0x00, 0xf9, 0xe2, 0x47, 0x00, 0xf9,
                    0xe3, 0x2f, 0x00, 0xf9,
                ][..],
            ] {
                arm64.push(join(vec![
                    any(3),
                    exact(&[0xb5]),
                    any(3),
                    exact(&[0xb4, 0x01, 0x20, 0x40, 0x39]),
                    vec![
                        one_of(&[0x01, 0x21, 0x41, 0x61, 0x81, 0xa1, 0xc1, 0xe1]),
                        Atom::Any,
                        one_of(&[0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07]),
                        Atom::Byte(0x37),
                    ],
                    any(3),
                    vec![one_of(&[0x94, 0x95, 0x96, 0x97])],
                    exact(suffix),
                ]));
            }

            let arm64_w4 = join(vec![
                vec![
                    one_of(&[0x00, 0x20, 0x40, 0x60, 0x80, 0xa0, 0xc0, 0xe0]),
                    Atom::Any,
                    Atom::Any,
                    Atom::Byte(0xb4),
                ],
                exact(&[0x04, 0x20, 0x40, 0x39]),
                vec![
                    one_of(&[0x04, 0x24, 0x44, 0x64, 0x84, 0xa4, 0xc4, 0xe4]),
                    Atom::Any,
                    one_of(&[0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07]),
                    Atom::Byte(0x37),
                ],
                exact(&[0x04, 0x94, 0x44, 0xa9]),
            ]);

            let arm64_w2 = join(vec![
                vec![
                    one_of(&[0x01, 0x21, 0x41, 0x61, 0x81, 0xa1, 0xc1, 0xe1]),
                    Atom::Any,
                    Atom::Any,
                    Atom::Byte(0xb5),
                    one_of(&[0x00, 0x20, 0x40, 0x60, 0x80, 0xa0, 0xc0, 0xe0]),
                    Atom::Any,
                    Atom::Any,
                    Atom::Byte(0xb4),
                ],
                exact(&[0x02, 0x20, 0x40, 0x39]),
                vec![
                    one_of(&[0x02, 0x22, 0x42, 0x62, 0x82, 0xa2, 0xc2, 0xe2]),
                    Atom::Any,
                    one_of(&[0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07]),
                    Atom::Byte(0x37),
                ],
                any(3),
                vec![one_of(&[0x94, 0x95, 0x96, 0x97])],
            ]);

            vec![
                Gate::new(
                    vec![x64],
                    9,
                    &[0x48, 0x85, 0xc0, 0x90],
                    "eligibility screen (x64)",
                    true,
                ),
                Gate::new(
                    arm64,
                    8,
                    &[0x21, 0x00, 0x80, 0x52],
                    "eligibility screen (arm64)",
                    true,
                ),
                Gate::new(
                    vec![arm64_w2],
                    8,
                    &[0x22, 0x00, 0x80, 0x52],
                    "eligibility screen (arm64, w2)",
                    true,
                ),
                Gate::new(
                    vec![arm64_w4],
                    4,
                    &[0x24, 0x00, 0x80, 0x52],
                    "eligibility screen (arm64, w4)",
                    true,
                ),
            ]
        }
        Kind::Ide | Kind::Vscode => Vec::new(),
    }
}

struct Plan {
    patched: bool,
    offsets: Vec<usize>,
    fix: Vec<u8>,
    description: &'static str,
}

fn binary_plan(kind: Kind, data: &[u8]) -> std::result::Result<Vec<Plan>, String> {
    let mut plans = Vec::new();
    for gate in gates(kind) {
        match gate.resolve(data) {
            Ok((patched, offsets)) => plans.push(Plan {
                patched,
                offsets,
                fix: gate.fix,
                description: gate.description,
            }),
            Err(message) if message.starts_with("signature is ambiguous") => return Err(message),
            Err(_) => {}
        }
    }
    if plans.is_empty() {
        return Err("signature not found; this build is not recognized".to_owned());
    }
    Ok(plans)
}

fn ide_ranges(content: &str) -> Vec<(usize, usize)> {
    let anchor = "resetIsTierGCPTos(),this.";
    let mut ranges = Vec::new();
    let mut cursor = 0;
    while let Some(relative) = content[cursor..].find(anchor) {
        let start = cursor + relative + anchor.len();
        let bytes = content.as_bytes();
        let mut end = start;
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_' || bytes[end] == b'$')
        {
            end += 1;
        }
        if end > start && content[end..].starts_with(".isGoogleInternal") {
            ranges.push((start, end + ".isGoogleInternal".len()));
            cursor = end + ".isGoogleInternal".len();
        } else {
            cursor = start;
        }
    }
    ranges
}

fn patch_ide(content: &str) -> std::result::Result<(String, bool), String> {
    let ranges = ide_ranges(content);
    if ranges.is_empty() {
        if content.contains("resetIsTierGCPTos(),true") {
            return Ok((content.to_owned(), false));
        }
        return Err("IDE pattern not found; this build is not recognized".to_owned());
    }
    let mut output = String::with_capacity(content.len());
    let mut cursor = 0;
    for (start, end) in &ranges {
        output.push_str(&content[cursor..*start]);
        output.push_str("true");
        cursor = *end;
    }
    output.push_str(&content[cursor..]);
    Ok((output, true))
}

const VSCODE_INJECT: &str = concat!(
    "{const __primary=options.targetPathOverride||getInstalledTargetPath();",
    "const __candidates=[__primary,(0,path_1.join)((0,path_1.dirname)(__primary),'antigravity'+((0,path_1.extname)(__primary)||''))];",
    "for(const __p of __candidates){if(__p&&await pathExists(__p)){",
    "outputChannel.appendLine('[INSTALL] Existing binary found at '+__p+'. ",
    "Skipping version check and re-download.');return __p;}}}"
);

fn skip_space(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    index
}

fn match_token(content: &str, index: usize, token: &str) -> Option<usize> {
    let bytes = content.as_bytes();
    let start = skip_space(bytes, index);
    if !content[start..].starts_with(token) {
        return None;
    }
    let end = start + token.len();
    if token.as_bytes()[0].is_ascii_alphanumeric() || token.starts_with('_') || token.starts_with('$') {
        if start > 0
            && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_' || bytes[start - 1] == b'$')
        {
            return None;
        }
        if end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_' || bytes[end] == b'$')
        {
            return None;
        }
    }
    Some(end)
}

fn channel_assignment_end(content: &str, start: usize) -> Option<usize> {
    let mut index = start;
    for token in [
        "const",
        "isChannelChanged",
        "=",
        "manifestFetched",
        "&&",
        "lastInstalledUrl",
        "!==",
        "releaseBaseUrl",
        ";",
    ] {
        index = match_token(content, index, token)?;
    }
    Some(index)
}

fn apply_vscode_part1(content: &str) -> (String, bool) {
    if content.contains(VSCODE_INJECT) {
        return (content.to_owned(), false);
    }
    let marker = "outputChannel";
    let mut cursor = 0;
    while let Some(relative) = content[cursor..].find(marker) {
        let start = cursor + relative;
        let mut index = start + marker.len();
        index = skip_space(content.as_bytes(), index);
        if content.as_bytes().get(index) != Some(&b'.') {
            cursor = start + marker.len();
            continue;
        }
        index = skip_space(content.as_bytes(), index + 1);
        let Some(end) = match_token(content, index, "appendLine") else {
            cursor = start + marker.len();
            continue;
        };
        index = skip_space(content.as_bytes(), end);
        if content.as_bytes().get(index) != Some(&b'(') {
            cursor = end;
            continue;
        }
        index = skip_space(content.as_bytes(), index + 1);
        let Some(quote @ (b'\'' | b'"')) = content.as_bytes().get(index).copied() else {
            cursor = index;
            continue;
        };
        let literal_start = index + 1;
        if !content[literal_start..].starts_with("[INSTALL] Checking Antigravity releases") {
            cursor = literal_start;
            continue;
        }
        let Some(relative_end) = content[literal_start..].find(quote as char) else {
            break;
        };
        index = literal_start + relative_end + 1;
        index = skip_space(content.as_bytes(), index);
        if content.as_bytes().get(index) != Some(&b')') {
            cursor = index;
            continue;
        }
        index = skip_space(content.as_bytes(), index + 1);
        if content.as_bytes().get(index) == Some(&b';') {
            index += 1;
        }
        let mut output = String::with_capacity(content.len() + VSCODE_INJECT.len());
        output.push_str(&content[..index]);
        output.push_str(VSCODE_INJECT);
        output.push_str(&content[index..]);
        return (output, true);
    }
    (content.to_owned(), false)
}

fn patch_vscode(content: &str) -> std::result::Result<(String, bool), String> {
    let (mut output, part1) = apply_vscode_part1(content);
    let mut part2 = false;
    let mut cursor = 0;
    let mut changed = String::with_capacity(output.len());
    while cursor < output.len() {
        if let Some(end) = channel_assignment_end(&output, cursor) {
            let start = cursor + skip_space(output.as_bytes(), cursor) - cursor;
            changed.push_str(&output[cursor..start]);
            changed.push_str("const isChannelChanged = false;");
            cursor = end;
            part2 = true;
        } else {
            let next = cursor + output[cursor..].chars().next().unwrap().len_utf8();
            changed.push_str(&output[cursor..next]);
            cursor = next;
        }
    }
    output = changed;
    if !part1 && !part2 && !content.contains("const isChannelChanged = false;") {
        return Err("VS Code extension patterns not found; this version is not recognized".to_owned());
    }
    let modified = output != content;
    Ok((output, modified))
}

fn read_file(path: &Path) -> Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let mut data = Vec::new();
    file.read_to_end(&mut data)?;
    Ok(data)
}

fn backup_path(path: &Path, kind: Kind) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(kind.backup_suffix());
    PathBuf::from(value)
}

fn clear_ide_caches() {
    let home = env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut roots = Vec::new();
    if cfg!(windows) {
        roots.push(home.join("scoop/persist/antigravity-ide/data/user-data"));
        if let Some(app_data) = env::var_os("APPDATA") {
            roots.push(PathBuf::from(app_data).join("Antigravity IDE"));
        }
    } else if cfg!(target_os = "macos") {
        roots.push(home.join("Library/Application Support/Antigravity IDE"));
    } else {
        let config = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        roots.push(config.join("Antigravity IDE"));
    }

    let mut removed = 0;
    for root in roots {
        for cache in [root.join("CachedData"), root.join("Code Cache/js")] {
            if cache.is_dir() && fs::remove_dir_all(cache).is_ok() {
                removed += 1;
            }
        }
    }
    if removed > 0 {
        println!("Очищено кэшей IDE: {removed}");
    }
}

fn ensure_regular_target(path: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(
            IoError::new(
                ErrorKind::InvalidInput,
                "target must be a regular file, not a symlink",
            )
            .into(),
        );
    }
    Ok(())
}

fn make_backup(path: &Path, kind: Kind, current: &[u8]) -> Result<PathBuf> {
    ensure_regular_target(path)?;
    let backup = backup_path(path, kind);
    if let Ok(metadata) = fs::symlink_metadata(&backup) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(
                IoError::new(ErrorKind::InvalidInput, "backup path must be a regular file").into(),
            );
        }
    }
    if fs::read(&backup).ok().as_deref() != Some(current) {
        fs::copy(path, &backup)?;
        if let Ok(metadata) = fs::metadata(path) {
            let _ = fs::set_permissions(&backup, metadata.permissions());
        }
        println!("Резервная копия: {}", backup.display());
    } else {
        println!("Резервная копия уже актуальна: {}", backup.display());
    }
    Ok(backup)
}

fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    ensure_regular_target(path)?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path.file_name().and_then(|value| value.to_str()).unwrap_or("target");

    #[cfg(windows)]
    {
        let mut file = OpenOptions::new().write(true).open(path)?;
        file.seek(SeekFrom::Start(0))?;
        file.write_all(data)?;
        file.set_len(data.len() as u64)?;
        file.sync_all()?;
        return Ok(());
    }

    #[cfg(not(windows))]
    {
        let metadata = fs::metadata(path)?;
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let temporary = parent.join(format!(".{name}.{}.{}.tmp", std::process::id(), nonce));
        let result = (|| -> Result<()> {
            let mut file = OpenOptions::new().write(true).create_new(true).open(&temporary)?;
            file.write_all(data)?;
            file.sync_all()?;
            fs::set_permissions(&temporary, metadata.permissions())?;
            fs::rename(&temporary, path)?;
            if let Ok(directory) = File::open(parent) {
                let _ = directory.sync_all();
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}

fn patch_binary(
    kind: Kind,
    data: &[u8],
) -> std::result::Result<(Vec<u8>, bool, Vec<&'static str>), String> {
    let plans = binary_plan(kind, data)?;
    let pending: Vec<&Plan> = plans.iter().filter(|plan| !plan.patched).collect();
    if pending.is_empty() {
        return Ok((data.to_vec(), false, plans.iter().map(|plan| plan.description).collect()));
    }
    let mut output = data.to_vec();
    let mut labels = Vec::new();
    for plan in pending {
        for offset in &plan.offsets {
            let end = offset
                .checked_add(plan.fix.len())
                .ok_or_else(|| "patch offset overflow".to_owned())?;
            if end > output.len() {
                return Err("patch offset is outside the target file".to_owned());
            }
            output[*offset..end].copy_from_slice(&plan.fix);
        }
        labels.push(plan.description);
    }
    Ok((output, true, labels))
}

pub fn status(path: &Path, kind: Kind) -> &'static str {
    let Ok(data) = fs::read(path) else {
        return "недоступен";
    };
    match kind {
        Kind::Ide => {
            let Ok(content) = std::str::from_utf8(&data) else {
                return "неизвестно";
            };
            if content.contains("resetIsTierGCPTos(),true") && ide_ranges(content).is_empty() {
                "пропатчен"
            } else if ide_ranges(content).is_empty() {
                "неизвестно"
            } else {
                "не пропатчен"
            }
        }
        Kind::Vscode => {
            let Ok(content) = std::str::from_utf8(&data) else {
                return "неизвестно";
            };
            if content.contains(VSCODE_INJECT) && content.contains("const isChannelChanged = false;") {
                "пропатчен"
            } else if content.contains("[INSTALL] Checking Antigravity releases") {
                "не пропатчен"
            } else {
                "неизвестно"
            }
        }
        _ => match binary_plan(kind, &data) {
            Ok(plans) if plans.iter().all(|plan| plan.patched) => "пропатчен",
            Ok(_) => "не пропатчен",
            Err(_) => "неизвестно",
        },
    }
}

pub fn apply(path: &Path, kind: Kind) -> Result<bool> {
    ensure_regular_target(path)?;
    let original = read_file(path)?;
    let (updated, changed, labels) = match kind {
        Kind::Ide => {
            let content = std::str::from_utf8(&original)?;
            let (patched, changed) = patch_ide(content)
                .map_err(|message| IoError::new(ErrorKind::InvalidData, message))?;
            (patched.into_bytes(), changed, Vec::new())
        }
        Kind::Vscode => {
            let content = std::str::from_utf8(&original)?;
            let (patched, changed) = patch_vscode(content)
                .map_err(|message| IoError::new(ErrorKind::InvalidData, message))?;
            (patched.into_bytes(), changed, Vec::new())
        }
        _ => {
            let (patched, changed, labels) = patch_binary(kind, &original)
                .map_err(|message| IoError::new(ErrorKind::InvalidData, message))?;
            (patched, changed, labels)
        }
    };

    if !changed {
        println!("Файл уже пропатчен: {}", path.display());
        return Ok(false);
    }
    make_backup(path, kind, &original)?;
    atomic_write(path, &updated)?;
    if kind == Kind::Ide {
        clear_ide_caches();
    }
    for label in labels {
        println!("Применён патч: {label}");
    }
    resign(path);
    println!("Готово: {}", path.display());
    Ok(true)
}

pub fn restore(path: &Path, kind: Kind) -> Result<bool> {
    ensure_regular_target(path)?;
    let backup = backup_path(path, kind);
    if let Ok(metadata) = fs::symlink_metadata(&backup) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(
                IoError::new(ErrorKind::InvalidInput, "backup path must be a regular file").into(),
            );
        }
    }
    let data = match fs::read(&backup) {
        Ok(data) => data,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            println!("Резервная копия не найдена: {}", backup.display());
            return Ok(false);
        }
        Err(error) => return Err(error.into()),
    };
    atomic_write(path, &data)?;
    resign(path);
    println!("Восстановлено: {}", path.display());
    Ok(true)
}

#[cfg(target_os = "macos")]
fn resign(path: &Path) {
    let bundle = path.ancestors().find(|ancestor| {
        ancestor.extension().and_then(|value| value.to_str()) == Some("app")
    });
    if let Some(bundle) = bundle {
        let _ = Command::new("/usr/bin/codesign")
            .args(["--force", "--deep", "--sign", "-"])
            .arg(bundle)
            .status();
        let _ = Command::new("/usr/bin/xattr")
            .args(["-dr", "com.apple.quarantine"])
            .arg(bundle)
            .status();
    }
    if matches!(path.file_name().and_then(|value| value.to_str()), Some("language_server" | "antigravity" | "agy")) {
        let _ = Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-"])
            .arg(path)
            .status();
    }
}

#[cfg(not(target_os = "macos"))]
fn resign(_path: &Path) {}
