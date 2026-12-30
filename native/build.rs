fn main() -> std::io::Result<()> {
    use std::{fs, path::PathBuf};
    let locales = "../src/GemmaLauncher.Core/Locales";
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo output directory"));
    let labels = fs::read_to_string("labels.txt")?;
    let rows: Vec<Vec<_>> = labels.lines().map(|r| r.split('|').collect()).collect();
    assert!(
        rows.iter()
            .all(|r| r.len() == 18 && r.iter().all(|v| !v.trim().is_empty()))
    );
    let mut code = String::from("pub const PACKS: &[(&str,&str)]=&[\n");
    println!("cargo:rerun-if-changed=labels.txt");
    for i in 1..18 {
        let lang = rows[0][i];
        let mut dict = std::collections::BTreeMap::new();
        for row in &rows[1..] {
            assert!(dict.insert(row[0].to_owned(), row[i].to_owned()).is_none())
        }
        for domain in ["ui", "models", "engine"] {
            let file = format!("{locales}/{lang}.{domain}.json");
            println!("cargo:rerun-if-changed={file}");
            let vals: std::collections::BTreeMap<String, String> =
                serde_json::from_slice(&fs::read(file)?)?;
            dict.extend(
                vals.into_iter()
                    .map(|(k, v)| (k.trim_start_matches("ui.").to_owned(), v)),
            );
        }
        fs::write(out.join(format!("{lang}.json")), serde_json::to_vec(&dict)?)?;
        code.push_str(&format!("(\"{lang}\",include_str!(\"{lang}.json\")),\n"));
    }
    fs::write(out.join("packs.rs"), code + "];")?;
    let icon = "../src/GemmaLauncher.App/Assets/launcher.ico";
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=dialogs.rc");
    winresource::WindowsResource::new()
        .set_icon(icon)
        .append_rc_content(include_str!("dialogs.rc"))
        .set("ProductName", "Cat Loader")
        .set("FileDescription", "Cat Loader for Windows")
        .compile()
}
