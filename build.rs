use std::process::Command;
fn main() {
    println!("cargo:rerun-if-env-changed=AGENT_V_RELEASE_BUILD");
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/refs/heads/main");
    let sha = std::env::var("GITHUB_SHA").ok().or_else(|| {
        let output = Command::new("git").args(["rev-parse","HEAD"]).output().ok()?;
        if !output.status.success() {return None;}
        Some(String::from_utf8(output.stdout).ok()?.trim().to_owned())
    }).filter(|s| s.len()==40 && s.bytes().all(|b|b.is_ascii_hexdigit())).unwrap_or_else(||"unknown".into());
    println!("cargo:rustc-env=AGENT_V_BUILD_SHA={sha}");
    let channel = if std::env::var("AGENT_V_RELEASE_BUILD").as_deref()==Ok("1") {"Release candidate"} else {"Development"};
    println!("cargo:rustc-env=AGENT_V_BUILD_CHANNEL={channel}");
}
