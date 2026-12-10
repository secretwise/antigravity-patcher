use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Targets {
    pub ide: Option<PathBuf>,
    pub manager: Option<PathBuf>,
    pub agy: Option<PathBuf>,
    pub vscode: Option<PathBuf>,
    pub vscode_agy: Option<PathBuf>,
}

fn home() -> PathBuf {
    env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn file(path: PathBuf) -> Option<PathBuf> {
    path.is_file().then_some(path)
}

fn first_file(candidates: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    candidates.into_iter().find_map(file)
}

fn ide_from_root(root: &Path) -> Option<PathBuf> {
    let relative = [
        "resources/app/out/main.js",
        "resources/app/main.js",
        "out/main.js",
        "main.js",
        "Contents/Resources/app/out/main.js",
        "Contents/Resources/app/main.js",
        "Contents/resources/app/out/main.js",
        "Contents/resources/app/main.js",
    ];
    first_file(relative.into_iter().map(|path| root.join(path)))
}

fn manager_from_root(root: &Path) -> Option<PathBuf> {
    let executable = if cfg!(windows) { "language_server.exe" } else { "language_server" };
    let relative = [
        format!("resources/bin/{executable}"),
        format!("Contents/Resources/bin/{executable}"),
        format!("Contents/resources/bin/{executable}"),
        executable.to_owned(),
    ];
    first_file(relative.into_iter().map(|path| root.join(path)))
}

fn agy_from_root(root: &Path) -> Option<PathBuf> {
    let executable = if cfg!(windows) { "agy.exe" } else { "agy" };
    first_file([
        root.join(executable),
        root.join("bin").join(executable),
        root.join("agy").join("bin").join(executable),
    ])
}

fn newest(paths: Vec<PathBuf>) -> Option<PathBuf> {
    paths.into_iter().max_by_key(|path| {
        fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .ok()
    })
}

fn extension_js(root: &Path) -> Option<PathBuf> {
    let direct = root.join("extension.js");
    if direct.is_file() {
        return Some(direct);
    }
    let entries = fs::read_dir(root).ok()?;
    let mut candidates = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|value| value.to_str()).unwrap_or_default();
        if path.is_dir() && name.starts_with("google.google-antigravity-") {
            let candidate = path.join("extension.js");
            if candidate.is_file() {
                candidates.push(candidate);
            }
        }
    }
    newest(candidates)
}

fn extensions() -> Option<PathBuf> {
    let user = home();
    let mut roots = Vec::new();
    if let Some(path) = env::var_os("VSCODE_EXTENSIONS") {
        roots.push(PathBuf::from(path));
    }
    roots.extend([
        user.join(".vscode/extensions"),
        user.join(".vscode-insiders/extensions"),
        user.join(".vscode-oss/extensions"),
        user.join(".vscode-server/extensions"),
        user.join(".vscode-server-insiders/extensions"),
    ]);
    for root in roots {
        if let Some(path) = extension_js(&root) {
            return Some(path);
        }
    }
    None
}

fn on_path(names: &[&str]) -> Option<PathBuf> {
    let extensions: &[&str] = if cfg!(windows) { &["", ".exe"] } else { &[""] };
    for directory in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        for name in names {
            for suffix in extensions {
                let candidate = directory.join(format!("{name}{suffix}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

pub fn discover() -> Targets {
    let user = home();
    let mut roots = vec![
        env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        PathBuf::from("/Applications/Antigravity IDE.app"),
        user.join("Applications/Antigravity IDE.app"),
        PathBuf::from("/usr/share/antigravity-ide"),
        PathBuf::from("/opt/Antigravity IDE"),
        PathBuf::from("/opt/antigravity-ide"),
        user.join(".local/share/antigravity-ide"),
    ];
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join("Programs/Antigravity IDE"));
    }
    if let Some(program_files) = env::var_os("PROGRAMFILES") {
        roots.push(PathBuf::from(program_files).join("Antigravity IDE"));
    }

    let mut targets = Targets::default();
    for root in &roots {
        if targets.ide.is_none() {
            targets.ide = ide_from_root(root);
        }
        if targets.manager.is_none() {
            targets.manager = manager_from_root(root);
        }
    }

    targets.manager = targets.manager.or_else(|| on_path(&["language_server"]));

    let mut agy_candidates = vec![
        user.join(".local/bin/agy"),
        user.join("bin/agy"),
        user.join(".gemini/bin/antigravity"),
        user.join(".gemini/bin/agy"),
        PathBuf::from("/usr/local/bin/agy"),
        PathBuf::from("/usr/bin/agy"),
        PathBuf::from("/opt/antigravity/bin/agy"),
    ];
    if cfg!(windows) {
        for variable in ["LOCALAPPDATA", "PROGRAMFILES", "PROGRAMFILES(X86)", "ProgramData"] {
            if let Some(root) = env::var_os(variable) {
                let root = PathBuf::from(root);
                agy_candidates.push(root.join("agy/bin/agy.exe"));
                agy_candidates.push(root.join("Programs/agy/bin/agy.exe"));
            }
        }
    }
    if let Some(scoop) = env::var_os("SCOOP") {
        agy_candidates.push(PathBuf::from(scoop).join("apps/agy/current/bin/agy.exe"));
    }
    targets.agy = first_file(agy_candidates).or_else(|| on_path(&["agy"]));
    targets.vscode = extensions();
    targets.vscode_agy = first_file([
        user.join(".gemini/bin/antigravity"),
        user.join(".gemini/bin/agy"),
        user.join(".gemini/bin/antigravity.exe"),
        user.join(".gemini/bin/agy.exe"),
    ]);
    targets
}

pub fn resolve(kind: &str, raw: &str) -> Option<PathBuf> {
    let cleaned = raw.trim().trim_matches('"').trim_matches('\'');
    if cleaned.is_empty() {
        return None;
    }
    let path = PathBuf::from(cleaned);
    if path.is_file() {
        return Some(path);
    }
    if !path.is_dir() {
        return None;
    }
    match kind {
        "ide" => ide_from_root(&path),
        "manager" => manager_from_root(&path),
        "agy" => agy_from_root(&path),
        "vscode" => extension_js(&path),
        _ => None,
    }
}

pub fn classify(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    match name.as_str() {
        "main.js" => Some("ide"),
        "language_server" | "language_server.exe" => Some("manager"),
        "agy" | "agy.exe" | "antigravity" | "antigravity.exe" => Some("agy"),
        "extension.js" => Some("vscode"),
        _ => None,
    }
}
