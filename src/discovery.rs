//! Local, read-only discovery. Never execute a discovered executable.
use std::{collections::HashSet,fs,os::unix::fs::PermissionsExt,path::{Path,PathBuf}};

const PROGRAMS:&[(&str,&str)]=&[
    ("AGY CLI","agy"),("AGY Lab","agy-lab"),("Antigravity","antigravity"),
    ("Codex CLI","codex"),("Gemini CLI","gemini"),("Claude Code","claude"),
    ("VS Code","code"),("Obsidian","obsidian"),
];

fn executable(path:&Path)->bool{
    fs::metadata(path).is_ok_and(|m|m.is_file() && m.permissions().mode()&0o111!=0)
}

fn collect_dirs(home:&Path,path:Option<&std::ffi::OsStr>)->Vec<PathBuf>{
    let mut dirs=Vec::new();
    if let Some(path)=path{
        dirs.extend(std::env::split_paths(path).filter(|p|p.is_absolute()).take(128));
    }
    dirs.extend([home.join(".local/bin"),home.join(".cargo/bin"),home.join(".npm-global/bin"),
        home.join("bin"),PathBuf::from("/usr/local/bin"),PathBuf::from("/usr/bin"),PathBuf::from("/snap/bin")]);
    let nvm=home.join(".nvm/versions/node");
    if let Ok(entries)=fs::read_dir(nvm){
        let mut versions=entries.take(128).flatten().filter_map(|entry|{
            let name=entry.file_name();
            let name=name.to_str()?.strip_prefix('v')?;
            let numbers=name.split('.').map(str::parse::<u32>).collect::<Result<Vec<_>,_>>().ok()?;
            if numbers.len()!=3{return None;}
            Some((numbers,entry.path().join("bin")))
        }).collect::<Vec<_>>();
        versions.sort_by(|a,b|b.0.cmp(&a.0));
        dirs.extend(versions.into_iter().map(|(_,p)|p));
    }
    let mut seen=HashSet::new();
    dirs.retain(|p|seen.insert(p.clone()));
    dirs
}

fn find(dirs:&[PathBuf],name:&str)->Vec<PathBuf>{
    let mut seen=HashSet::new();
    dirs.iter().map(|p|p.join(name)).filter(|p|{
        executable(p)&&seen.insert(fs::canonicalize(p).unwrap_or_else(|_|p.clone()))
    }).take(4).collect()
}

fn safe_version(value:&str)->Option<String>{
    if value.is_empty() || value.len()>64 || !value.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'-'|b'+'|b'~'|b':'|b'_')) {return None;}
    if !value.bytes().any(|b|b.is_ascii_digit()){return None;} Some(value.to_owned())
}
fn package_version(path:&Path,program:&str)->Option<String>{
    let canonical=fs::canonicalize(path).ok()?;
    let names:&[&str]=match program{
        "codex"=>&["@openai/codex"],"gemini"=>&["@google/gemini-cli"],
        "claude"=>&["@anthropic-ai/claude-code"],"agy"=>&["agy","@google/agy"],_=>&[],
    };
    for dir in canonical.ancestors().skip(1).take(6){
        let meta=dir.join("package.json");
        let Ok(m)=fs::metadata(&meta) else{continue;};
        if !m.is_file()||m.len()>131072{continue;}
        let Ok(data)=fs::read_to_string(meta) else{continue;};
        let Ok(v)=serde_json::from_str::<serde_json::Value>(&data) else{continue;};
        if v.get("name").and_then(|v|v.as_str()).is_some_and(|n|names.contains(&n)){
            return v.get("version").and_then(|v|v.as_str()).and_then(safe_version);
        }
    }
    None
}
#[derive(serde::Serialize)]
struct Integration{ label:&'static str, program:&'static str, detected:bool, version:Option<String>, capability:&'static str }
pub fn metadata()->String{
    let home=std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let path=std::env::var_os("PATH");
    let dirs=collect_dirs(&home,path.as_deref());
    let rows=PROGRAMS.iter().map(|&(label,program)|{
        let files=find(&dirs,program);
        let version=files.first().and_then(|p|package_version(p,program));
        Integration{label,program,detected:!files.is_empty(),version,capability:if files.is_empty(){"NOT_FOUND"}else{"DISCOVERY_ONLY"}}
    }).collect::<Vec<_>>();
    serde_json::to_string(&rows).unwrap_or_else(|_|"[]".into())
}
pub fn report()->String{
    let home=std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let path=std::env::var_os("PATH");
    let dirs=collect_dirs(&home,path.as_deref());
    let mut lines=Vec::new();
    for (label,program) in PROGRAMS{
        let found=find(&dirs,program);
        if found.is_empty(){
            lines.push(format!("{label}: chưa phát hiện"));
        }else{
            for p in found{
                let safe=p.to_string_lossy().chars().map(|c|if c.is_control(){'�'}else{c}).collect::<String>();
                lines.push(format!("{label}: {safe}"));
            }
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn npm_version_without_executing(){
        let home=std::env::temp_dir().join(format!("agent-v-version-{}",uuid::Uuid::new_v4()));
        let package=home.join("node_modules/@openai/codex");
        fs::create_dir_all(package.join("bin")).unwrap();
        let path=package.join("bin/codex.js");
        fs::write(&path,b"never execute").unwrap();
        fs::write(package.join("package.json"),br#"{"name":"@openai/codex","version":"0.173.0"}"#).unwrap();
        assert_eq!(package_version(&path,"codex").as_deref(),Some("0.173.0"));
        assert!(package_version(&path,"claude").is_none());
        assert!(safe_version("1.2\nsecret").is_none());
        fs::remove_dir_all(home).unwrap();
    }
    #[test]
    fn finds_nvm_without_path_and_checks_permissions(){
        let home=std::env::temp_dir().join(format!("agent-v-discovery-{}",uuid::Uuid::new_v4()));
        let bin=home.join(".nvm/versions/node/v24.22.2/bin");
        fs::create_dir_all(&bin).unwrap();
        let file=bin.join("codex");
        fs::write(&file,b"not executed").unwrap();
        fs::set_permissions(&file,fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(bin.join("agy"),b"not executable").unwrap();
        let dirs=collect_dirs(&home,None);
        assert!(find(&dirs,"codex").contains(&file));
        assert!(!find(&dirs,"agy").contains(&bin.join("agy")));
        fs::remove_dir_all(home).unwrap();
    }
}
