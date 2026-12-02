//! Local, read-only discovery. Never execute a discovered executable.
use std::{collections::HashSet,fs,os::unix::fs::{PermissionsExt,MetadataExt},path::{Path,PathBuf}};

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
        "claude"=>&["@anthropic-ai/claude-code"],"agy"=>&["agy","@google/agy"],"agy-lab"=>&["agy-lab"],"code"=>&["code","vscode"],_=>&[],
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
fn deb_version(program:&str,status:&str)->Option<String>{
    let candidates:&[&str]=match program{
        "code"=>&["code"],"agy-lab"=>&["agy-lab"],"antigravity"=>&["antigravity"],"obsidian"=>&["obsidian"],"claude"=>&["claude-code"],_=>&[],
    };
    status.split("\n\n").find_map(|record|{
        let field=|key:&str|record.lines().find_map(|line|line.strip_prefix(key));
        if !candidates.contains(&field("Package: ")?)||field("Status: ")?!="install ok installed"{return None;}
        field("Version: ").and_then(safe_version)
    })
}
fn deb_status()->String{
    let p=Path::new("/var/lib/dpkg/status");
    if !fs::metadata(p).is_ok_and(|m|m.is_file()&&m.len()<=32*1024*1024){return String::new();}
    fs::read_to_string(p).unwrap_or_default()
}
// Same-user process metadata only; no arguments, environment, files or network.
fn running_matches(proc_root:&Path,uid:u32,known:&[PathBuf])->usize{
    let canonical:HashSet<_>=known.iter().filter_map(|p|fs::canonicalize(p).ok()).collect();
    if canonical.is_empty(){return 0;}
    let Ok(entries)=fs::read_dir(proc_root) else{return 0;};
    entries.take(8192).flatten().filter(|entry|{
        let name=entry.file_name();
        if !name.to_str().is_some_and(|n|!n.is_empty()&&n.bytes().all(|b|b.is_ascii_digit())){return false;}
        if !entry.metadata().is_ok_and(|m|m.uid()==uid){return false;}
        fs::read_link(entry.path().join("exe")).is_ok_and(|p|canonical.contains(&p))
    }).count()
}
#[derive(serde::Serialize)]
struct Candidate{version:Option<String>,source:&'static str}
fn candidate(path:&Path,program:&str)->Candidate{
    let version=package_version(path,program);
    let source=if path.starts_with("/usr/bin")||path.starts_with("/usr/local/bin"){"system"}else if path.starts_with("/snap/bin"){"snap"}else{"user"};
    Candidate{version,source}
}
#[derive(serde::Serialize)]
struct Integration{ label:&'static str, program:&'static str, manual_handoff:bool, detected:bool, version:Option<String>, capability:&'static str, version_source:&'static str, candidates:Vec<Candidate>, running_native:usize }
pub fn metadata()->String{
    let home=std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let path=std::env::var_os("PATH");
    let dirs=collect_dirs(&home,path.as_deref());
    let status=deb_status();
    let uid=unsafe{libc::geteuid()};
    let rows=PROGRAMS.iter().map(|&(label,program)|{
        let files=find(&dirs,program);
        let npm=files.first().and_then(|p|package_version(p,program));
        let deb=if npm.is_none()&&files.first().is_some_and(|p|p.starts_with("/usr/bin")){deb_version(program,&status)}else{None};
        let version_source=if npm.is_some(){"npm_metadata"}else if deb.is_some(){"deb_metadata"}else{"unknown"};
        let version=npm.or(deb);
        let running_native=running_matches(Path::new("/proc"),uid,&files);
        Integration{label,program,manual_handoff:matches!(program,"agy-lab"|"codex"|"gemini"|"claude"|"code"),detected:!files.is_empty(),version,capability:if files.is_empty(){"NOT_FOUND"}else{"DISCOVERY_ONLY"},version_source,candidates:files.iter().map(|p|candidate(p,program)).collect(),running_native}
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
    fn deb_metadata_only_installed(){
        let status="Package: code\nStatus: install ok installed\nVersion: 1.120.2-1\n\nPackage: agy-lab\nStatus: deinstall ok config-files\nVersion: 3.0\n";
        assert_eq!(deb_version("code",status).as_deref(),Some("1.120.2-1"));
        assert!(deb_version("agy-lab",status).is_none());
        assert!(deb_version("codex",status).is_none());
    }
    #[test]
    fn native_process_matches_exact_executable(){
        use std::os::unix::fs::symlink;
        let dir=std::env::temp_dir().join(format!("agent-v-proc-{}",uuid::Uuid::new_v4()));
        fs::create_dir_all(dir.join("proc/123")).unwrap();
        fs::create_dir_all(dir.join("proc/456")).unwrap();
        fs::write(dir.join("code"),"fixture").unwrap();
        fs::write(dir.join("other"),"fixture").unwrap();
        let exe=fs::canonicalize(dir.join("code")).unwrap();
        symlink(&exe,dir.join("proc/123/exe")).unwrap();
        symlink(dir.join("other"),dir.join("proc/456/exe")).unwrap();
        assert_eq!(running_matches(&dir.join("proc"),unsafe{libc::geteuid()},&[exe]),1);
        fs::remove_dir_all(dir).unwrap();
    }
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
