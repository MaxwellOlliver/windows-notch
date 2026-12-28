fn main() {
    println!("cargo:rerun-if-changed=../.env");
    println!("cargo:rerun-if-env-changed=DISCORD_CLIENT_ID");
    // A variable that is already set wins, so a build server needs no file.
    let id = std::env::var("DISCORD_CLIENT_ID").ok().or_else(|| from_file("DISCORD_CLIENT_ID"));
    if let Some(id) = id.filter(|id| !id.is_empty()) {
        println!("cargo:rustc-env=DISCORD_CLIENT_ID={id}");
    }
    tauri_build::build()
}

fn from_file(name: &str) -> Option<String> {
    let file = std::fs::read_to_string("../.env").ok()?;
    file.lines()
        .filter_map(|line| line.split_once('='))
        .find(|(key, _)| key.trim() == name)
        .map(|(_, value)| value.trim().trim_matches('"').to_owned())
}
