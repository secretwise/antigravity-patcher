mod discovery;
mod patch;

use discovery::{Targets, discover};
use patch::{Kind, Result};
use std::env;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process;

enum Mode {
    Apply,
    Restore,
}

fn paint(code: &str, value: &str) -> String {
    if env::var_os("NO_COLOR").is_some() {
        value.to_owned()
    } else {
        format!("\x1b[{code}m{value}\x1b[0m")
    }
}

fn banner() {
    println!("{}", paint("1;36", "  Antigravity Patcher"));
    println!("  v{}", env!("CARGO_PKG_VERSION"));
    println!();
}

fn input(prompt: &str) -> Result<String> {
    print!("{prompt}");
    io::stdout().flush()?;
    let mut value = String::new();
    io::stdin().read_line(&mut value)?;
    Ok(value.trim().to_owned())
}

fn describe(path: &Option<PathBuf>, kind: Kind) -> String {
    match path {
        Some(path) => format!(
            "{}  {}",
            paint("32", patch::status(path, kind)),
            paint("36", &path.display().to_string())
        ),
        None => paint("90", "не найден"),
    }
}

fn show_targets(targets: &Targets) {
    println!("  IDE       {}", describe(&targets.ide, Kind::Ide));
    println!("  Manager   {}", describe(&targets.manager, Kind::Manager));
    println!("  CLI       {}", describe(&targets.agy, Kind::Agy));
    println!("  VS Code   {}", describe(&targets.vscode, Kind::Vscode));
    if let Some(path) = &targets.vscode_agy {
        println!("  VS Code CLI  {}", paint("36", &path.display().to_string()));
    }
    println!();
}

fn show_about() {
    banner();
    println!("Открытый патчер для Antigravity IDE, Manager, CLI и VS Code.");
    println!("Автор Rust-порта: @cashgrabbing.");
    println!("Исходный проект: github.com/trustybird/AvenCores-open-antigravity-patcher");
    println!("Лицензия: GPL-3.0");
    println!();
}

fn detected_path(targets: &Targets, kind: Kind) -> Option<PathBuf> {
    match kind {
        Kind::Ide => targets.ide.clone(),
        Kind::Manager => targets.manager.clone(),
        Kind::Agy => targets.agy.clone(),
        Kind::Vscode => targets.vscode.clone(),
    }
}

fn resolve_path(kind: Kind, path: Option<PathBuf>, targets: &Targets) -> Result<PathBuf> {
    let candidate = path.or_else(|| detected_path(targets, kind));
    let Some(candidate) = candidate else {
        let label = match kind {
            Kind::Ide => "путь к main.js или папке Antigravity IDE",
            Kind::Manager => "путь к language_server или папке Antigravity",
            Kind::Agy => "путь к agy",
            Kind::Vscode => "путь к extension.js или папке расширений VS Code",
        };
        let value = input(&format!("Введите {label}: "))?;
        if value.is_empty() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "путь не указан").into());
        }
        let name = match kind {
            Kind::Ide => "ide",
            Kind::Manager => "manager",
            Kind::Agy => "agy",
            Kind::Vscode => "vscode",
        };
        return discovery::resolve(name, &value).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "файл по указанному пути не найден").into()
        });
    };
    if candidate.is_file() {
        return Ok(candidate);
    }
    let name = match kind {
        Kind::Ide => "ide",
        Kind::Manager => "manager",
        Kind::Agy => "agy",
        Kind::Vscode => "vscode",
    };
    discovery::resolve(name, &candidate.display().to_string())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("цель не найдена: {}", candidate.display()),
            )
            .into()
        })
}

fn confirm(prompt: &str) -> Result<bool> {
    let answer = input(&format!("{prompt} [y/N]: "))?;
    Ok(matches!(answer.to_ascii_lowercase().as_str(), "y" | "yes" | "д" | "да"))
}

fn run_action(kind: Kind, path: Option<PathBuf>, mode: &Mode, targets: &Targets) -> Result<()> {
    let target = resolve_path(kind, path, targets)?;
    if matches!(mode, Mode::Restore)
        && !confirm(&format!("Восстановить резервную копию для {}?", target.display()))?
    {
        println!("Восстановление отменено.");
        return Ok(());
    }

    match (kind, mode) {
        (Kind::Vscode, Mode::Apply) => {
            let binary = match &targets.vscode_agy {
                Some(path) => path.clone(),
                None => {
                    let value = input(
                        "Введите путь к бинарному файлу Antigravity из ~/.gemini/bin: ",
                    )?;
                    PathBuf::from(value)
                }
            };
            if !binary.is_file() {
                return Err(
                    io::Error::new(
                        io::ErrorKind::NotFound,
                        "бинарный файл расширения не найден",
                    )
                    .into(),
                );
            }
            patch::apply(&target, Kind::Vscode)?;
            patch::apply(&binary, Kind::Agy)?;
        }
        (Kind::Vscode, Mode::Restore) => {
            patch::restore(&target, Kind::Vscode)?;
            if let Some(binary) = &targets.vscode_agy {
                if binary.is_file() {
                    patch::restore(binary, Kind::Agy)?;
                }
            }
        }
        (_, Mode::Apply) => {
            patch::apply(&target, kind)?;
        }
        (_, Mode::Restore) => {
            patch::restore(&target, kind)?;
        }
    }
    Ok(())
}

fn menu(targets: &Targets) -> Result<()> {
    loop {
        banner();
        show_targets(targets);
        println!("  1  Пропатчить Antigravity IDE");
        println!("  2  Пропатчить Antigravity Manager");
        println!("  3  Пропатчить Antigravity CLI");
        println!("  4  Пропатчить расширение VS Code");
        println!("  5  Восстановить из резервной копии");
        println!("  6  О программе");
        println!("  0  Выход");
        let choice = input(&format!("\n{} ", paint("1;36", "Выберите действие >")))?;
        if choice == "6" {
            show_about();
            let _ = input("Нажмите Enter, чтобы продолжить...");
            continue;
        }
        let action = match choice.as_str() {
            "1" => Some((Kind::Ide, Mode::Apply)),
            "2" => Some((Kind::Manager, Mode::Apply)),
            "3" => Some((Kind::Agy, Mode::Apply)),
            "4" => Some((Kind::Vscode, Mode::Apply)),
            "5" => {
                let target = input("Цель (ide / manager / agy / vscode): ")?;
                let Some(kind) = Kind::from_name(&target) else {
                    println!("Неизвестная цель.");
                    continue;
                };
                Some((kind, Mode::Restore))
            }
            "0" | "q" | "quit" => return Ok(()),
            _ => {
                println!("Неизвестный пункт меню.");
                continue;
            }
        };
        if let Some((kind, mode)) = action {
            if let Err(error) = run_action(kind, None, &mode, targets) {
                eprintln!("{} {error}", paint("31", "Ошибка:"));
            }
            let _ = input("\nНажмите Enter, чтобы продолжить...");
        }
    }
}

fn print_help() {
    println!("Antigravity Patcher {}", env!("CARGO_PKG_VERSION"));
    println!();
    println!("Использование:");
    println!("  antigravity-patcher");
    println!("  antigravity-patcher --patch --target ide [--path PATH]");
    println!("  antigravity-patcher --restore --target agy [--path PATH]");
    println!("  antigravity-patcher --rollback PATH");
    println!("  antigravity-patcher --about");
    println!();
    println!("Цели: ide, manager, agy, vscode.");
}

fn run() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help();
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("antigravity-patcher {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--about") {
        show_about();
        return Ok(());
    }

    let mut mode = Mode::Apply;
    let mut kind = None;
    let mut path = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--restore" | "--rollback" | "-r" => mode = Mode::Restore,
            "--patch" => mode = Mode::Apply,
            "--target" | "-t" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "после --target укажите цель")
                })?;
                kind = Kind::from_name(value);
                if kind.is_none() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("неизвестная цель: {value}"),
                    )
                    .into());
                }
            }
            "--path" | "-p" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "после --path укажите путь")
                })?;
                path = Some(PathBuf::from(value));
            }
            value if value.starts_with('-') => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("неизвестный параметр: {value}"),
                )
                .into());
            }
            value => {
                if path.is_some() {
                    return Err(io::Error::new(io::ErrorKind::InvalidInput, "укажите только один путь").into());
                }
                path = Some(PathBuf::from(value));
            }
        }
        index += 1;
    }

    let targets = discover();
    let Some(kind) = kind.or_else(|| path.as_deref().and_then(discovery::classify).and_then(Kind::from_name)) else {
        return menu(&targets);
    };
    let selected = match path {
        Some(path) if path.is_dir() => {
            let name = match kind {
                Kind::Ide => "ide",
                Kind::Manager => "manager",
                Kind::Agy => "agy",
                Kind::Vscode => "vscode",
            };
            discovery::resolve(name, &path.display().to_string()).or(Some(path))
        }
        value => value,
    };
    run_action(kind, selected, &mode, &targets)
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{} {error}", paint("31", "Ошибка:"));
        process::exit(1);
    }
}
