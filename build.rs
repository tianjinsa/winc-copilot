use std::{env, fs, path::PathBuf};

fn main() {
    let path = "plugins/copilot-suggestions/plugin.json";
    println!("cargo:rerun-if-changed={path}");
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(path).expect("read plugin manifest")).expect("valid JSON");
    let defaults = serde_json::json!({
        "contributes": {"settings": manifest["contributes"]["settings"]}
    });
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("settings.json"),
        serde_json::to_vec(&defaults).unwrap(),
    )
    .expect("write plugin settings");
}
