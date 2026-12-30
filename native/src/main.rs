#![windows_subsystem = "windows"]
mod account;
mod anis;
mod catalog;
mod dialog;
mod engine;
mod gateway;
mod hf_auth;
mod hub;
mod install;
mod lang;
mod llama;
mod model_updates;
mod notices;
mod paint;
mod platform;
mod state;
mod ui;
mod update;
mod verify;
mod window;

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() >= 3 && args[1] == "--render" {
        let dir = std::path::PathBuf::from(&args[2]);
        if let Err(e) = render(&dir) {
            let _ = std::fs::write(dir.join("error.txt"), format!("{e:#}"));
            std::process::exit(1);
        }
        return;
    }
    if args.len() >= 3 && args[1] == "--verify-engines" {
        let root = std::path::PathBuf::from(&args[2]);
        if !root.is_absolute() || std::fs::create_dir_all(&root).is_err() {
            std::process::exit(2);
        }
        if let Err(e) = verify::probe(
            &root,
            args.get(3).is_some_and(|v| v == "--all"),
            args.iter().skip(4).map(std::path::PathBuf::from),
        ) {
            let _ = std::fs::write(root.join("error.txt"), format!("{e:#}"));
            std::process::exit(1);
        }
        return;
    }
    let root = args
        .windows(2)
        .find(|w| w[0] == "--data-dir")
        .map(|w| std::path::PathBuf::from(&w[1]))
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
                .join("CatLoaderNative")
        });
    let result = if args.get(1).is_some_and(|arg| arg == "--licenses") {
        let prefs = catalog::Prefs::load(&root).unwrap_or_default();
        notices::show(std::ptr::null_mut(), &lang::Lang::new(&prefs.language))
    } else {
        window::run(root, args.iter().any(|v| v == "--start-in-tray"))
    };
    if let Err(e) = result {
        eprintln!("{e}");
        window::report_failure();
        std::process::exit(1);
    }
}
fn render(root: &std::path::Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(root)?;
    let mut v = state::State::new(root.join("empty"))?;
    for &(name, w, h, dpi, language, page) in &[
        ("download", 1120, 756, 1.0, "ko", state::Page::Local),
        ("main", 1120, 756, 1.0, "ko", state::Page::Local),
        ("mtp", 1120, 756, 1.0, "ko", state::Page::Local),
        ("context", 1120, 756, 1.0, "ko", state::Page::Local),
        ("small", 870, 640, 1.0, "de", state::Page::Local),
        ("chat", 960, 680, 1.0, "ko", state::Page::Chat),
        ("connected", 960, 680, 1.0, "ko", state::Page::Chat),
        ("anis", 1120, 756, 1.0, "ko", state::Page::Local),
        ("upgrade", 870, 640, 1.0, "ko", state::Page::Local),
        ("settings", 1040, 720, 1.0, "ko", state::Page::Settings),
        ("llama", 1040, 720, 1.0, "ko", state::Page::Settings),
        ("large", 1520, 1080, 1.5, "zh-tw", state::Page::Local),
    ] {
        let p = paint::Paint::new(w, h, dpi)?;
        v.selected = match name {
            "download" => 7,
            "anis" => 9,
            _ => 0,
        };
        v.chat.ready = name == "connected";
        v.signed = v.chat.ready;
        v.checks.available.clear();
        if name == "upgrade" {
            v.checks.available.insert(v.m().id.clone(), vec![]);
        }
        v.l = lang::Lang::new(language);
        v.page = page;
        v.tooltip = match name {
            "mtp" => Some(state::Action::Mtp),
            "context" => Some(state::Action::Context),
            "llama" => Some(state::Action::AutoLlama),
            _ => None,
        };
        ui::render(&mut v, &p);
        p.save(&root.join(format!("{name}.png")))?;
    }
    Ok(())
}
