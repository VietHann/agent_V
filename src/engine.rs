//! Closed, read-only tool registry. No dynamic execution, paths or shell input.
use crate::{health, intent::{self,Intent}};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, io::Write, os::unix::fs::{PermissionsExt,DirBuilderExt,OpenOptionsExt}, path::{Path,PathBuf}, time::{Duration,Instant}};

const TOOLS: &[(&str,Intent,&str)] = &[
    ("STATUS",Intent::Status,"system"), ("CPU",Intent::Cpu,"system"),
    ("RAM",Intent::Memory,"memory"), ("SWAP",Intent::Swap,"memory"),
    ("BATTERY",Intent::Battery,"power"), ("UPTIME",Intent::Uptime,"system"),
    ("TEMP",Intent::Temperature,"power"), ("LOAD",Intent::Load,"system"),
    ("HELP",Intent::Help,"core"),
];
pub fn name(i: Intent) -> &'static str {
    TOOLS.iter().find(|(_,x,_)| *x==i).map(|(name,_,_)| *name).unwrap_or("UNKNOWN")
}
pub fn from_name(s: &str) -> Intent {
    TOOLS.iter().find(|(name,_,_)| *name==s).map(|(_,i,_)| *i).unwrap_or(Intent::Unknown)
}
pub fn catalog() -> String {
    TOOLS.iter().map(|(n,_,p)| format!("{p}: {n} [read-only]")).collect::<Vec<_>>().join("\n")
}
pub fn plan(s: &str) -> Vec<Intent> {
    let mut result=Vec::new();
    for token in s.trim().split(',') {
        let i=from_name(token.trim());
        if i==Intent::Unknown || result.contains(&i) || result.len()>=3 { return Vec::new(); }
        result.push(i);
    }
    if result.len()>1 && (result.contains(&Intent::Help)||result.contains(&Intent::Status)) { return Vec::new(); }
    result
}
async fn execute_one(i: Intent) -> String {
    match i {
        Intent::Help=>intent::HELP.into(),Intent::Status=>health::status().await,
        Intent::Memory=>health::memory(),Intent::Cpu=>health::cpu().await,
        Intent::Battery=>health::battery(),Intent::Uptime=>health::uptime(),
        Intent::Temperature=>health::temperature(),Intent::Load=>health::load(),
        Intent::Swap=>health::swap(),Intent::Unknown=>"Yêu cầu không được hỗ trợ.".into(),
    }
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum Quality{Available,Partial,Unavailable}
fn quality(text:&str)->Quality{
    let mut good=0;let mut bad=0;
    for line in text.lines().filter(|l|!l.trim().is_empty()&&!l.starts_with("Laptop —")){
        if line.contains("không khả dụng")||line.contains("không phát hiện")||line.contains("không được hỗ trợ"){bad+=1;}else{good+=1;}
    }
    match (good,bad){(0,_)=>Quality::Unavailable,(_,0)=>Quality::Available,_=>Quality::Partial}
}
pub struct ToolResult{pub tool:Intent,pub text:String,pub quality:Quality,pub retried:bool}
pub async fn collect(items:&[Intent])->Vec<ToolResult>{
    if items.is_empty()||items.len()>3||items.contains(&Intent::Unknown){return Vec::new();}
    let mut out=Vec::new();
    for &tool in items{
        let mut text=execute_one(tool).await;
        let mut state=quality(&text);
        let mut retried=false;
        if state==Quality::Unavailable && tool!=Intent::Help{
            tokio::time::sleep(Duration::from_millis(200)).await;
            let next=execute_one(tool).await;
            state=quality(&next);text=next;retried=true;
        }
        out.push(ToolResult{tool,text,quality:state,retried});
    }
    out
}
pub fn format_results(results:&[ToolResult],detailed:bool)->String{
    if results.is_empty(){return "Yêu cầu không được hỗ trợ.".into();}
    if results.len()==1 && results[0].tool==Intent::Help{return results[0].text.clone();}
    let mut lines=Vec::new();
    if detailed || results.len()>1 {
        let good=results.iter().filter(|r|r.quality==Quality::Available).count();
        let partial=results.iter().filter(|r|r.quality==Quality::Partial).count();
        lines.push(format!("Kết quả: {good}/{} đầy đủ, {partial} một phần",results.len()));
    }
    for r in results{
        if detailed{
            lines.push(format!("[{} | {}{}]",name(r.tool),match r.quality{Quality::Available=>"OK",Quality::Partial=>"PARTIAL",Quality::Unavailable=>"N/A"},if r.retried{" | đã thử lại"}else{""}));
        }
        lines.push(r.text.clone());
    }
    lines.join("\n")
}
pub async fn execute(items: &[Intent]) -> String {
    if items.is_empty() || items.len()>3 || items.contains(&Intent::Unknown) {
        return "Chưa hỗ trợ yêu cầu này. Dùng /help.".into();
    }
    format_results(&collect(items).await,false)
}

#[derive(Default)]
pub struct Memory { last: Option<(Instant,Vec<Intent>)> }
impl Memory {
    pub fn remember(&mut self, items: &[Intent]) {
        if !items.is_empty() && !items.contains(&Intent::Help) && !items.contains(&Intent::Unknown) {
            self.last=Some((Instant::now(),items.to_vec()));
        }
    }
    pub fn recall(&self,text: &str)->Option<Vec<Intent>> {
        let normalized=text.trim().trim_end_matches(['?','!','.']).to_lowercase();
        if !matches!(normalized.as_str(),"kiểm tra lại"|"xem lại chỉ số"|"cập nhật lại chỉ số"){return None;}
        self.last.as_ref().filter(|(t,_)|t.elapsed()<Duration::from_secs(300)).map(|(_,v)|v.clone())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AliasFile { aliases: BTreeMap<String,String> }
#[derive(Default)]
pub struct Plugins { aliases:BTreeMap<String,Intent> }
impl Plugins {
    fn parse(data:&str)->Result<Self,&'static str>{
        let f:AliasFile=serde_json::from_str(data).map_err(|_|"Manifest không hợp lệ")?;
        if f.aliases.len()>32 {return Err("Quá nhiều alias");}
        let mut aliases=BTreeMap::new();
        for (key,value) in f.aliases {
            if key.len()>32 || !key.starts_with("/p_") || !key.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'_'||b==b'/') || key[1..].contains('/') {
                return Err("Alias không hợp lệ");
            }
            let i=from_name(&value);
            if i==Intent::Unknown || i==Intent::Help {return Err("Tool ngoài danh sách cho phép");}
            aliases.insert(key,i);
        }
        Ok(Self{aliases})
    }
    pub fn load(path:&Path)->Result<Self,&'static str>{
        let meta=match fs::symlink_metadata(path){
            Ok(m)=>m, Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(Self::default()),
            Err(_)=>return Err("Không đọc được manifest"),
        };
        if !meta.is_file() || meta.len()>8192 || meta.permissions().mode()&0o077!=0 {return Err("Manifest phải là file thường, quyền 0600");}
        Self::parse(&fs::read_to_string(path).map_err(|_|"Không đọc được manifest")?)
    }
    pub fn resolve(&self,text:&str)->Option<Intent>{self.aliases.get(text.trim()).copied()}
    pub fn list(&self)->String{self.aliases.iter().map(|(k,v)|format!("{k} → {}",name(*v))).collect::<Vec<_>>().join("\n")}
}
fn plugin_path()->Result<PathBuf,&'static str>{
    let home=std::env::var_os("HOME").ok_or("Thiếu HOME")?;
    Ok(Path::new(&home).join(".config/agent-v/plugins.json"))
}
pub fn plugins()->Result<Plugins,&'static str>{Plugins::load(&plugin_path()?)}
fn edit_plugins(path:&Path,alias:&str,target:Option<&str>)->Result<(),&'static str>{
    let mut p=Plugins::load(path)?;
    if let Some(target)=target{
        let item=Plugins::parse(&serde_json::json!({"aliases":{(alias):target}}).to_string())?;
        p.aliases.extend(item.aliases);
    }else if p.aliases.remove(alias).is_none(){return Err("Alias không tồn tại");}
    let names:BTreeMap<_,_>=p.aliases.iter().map(|(k,i)|(k.as_str(),name(*i))).collect();
    let data=serde_json::to_vec_pretty(&serde_json::json!({"aliases":names})).map_err(|_|"Không mã hóa được plugin")?;
    Plugins::parse(std::str::from_utf8(&data).map_err(|_|"UTF-8")?)?;
    let dir=path.parent().ok_or("Thiếu thư mục plugin")?;
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|_|"Không tạo được thư mục")?;
    let meta=fs::symlink_metadata(dir).map_err(|_|"Không đọc được thư mục")?;
    if !meta.is_dir()||meta.permissions().mode()&0o077!=0{return Err("Thư mục plugin cần quyền 0700");}
    let tmp=dir.join(format!(".plugins-{}.tmp",uuid::Uuid::new_v4()));
    let outcome=(||{
        let mut f=fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&tmp).map_err(|_|"Không tạo được manifest")?;
        f.write_all(&data).and_then(|_|f.sync_all()).map_err(|_|"Không ghi được manifest")?;
        fs::rename(&tmp,path).map_err(|_|"Không cập nhật được manifest")
    })();
    if outcome.is_err(){let _=fs::remove_file(tmp);}outcome
}
pub fn plugin_command(args:&[String])->Result<String,&'static str>{
    let path=plugin_path()?;
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice(){
        ["--plugin-set",alias,target]=>edit_plugins(&path,alias,Some(target))?,
        ["--plugin-remove",alias]=>edit_plugins(&path,alias,None)?,
        _=>return Err("Tham số plugin không hợp lệ"),
    }
    Ok("Đã cập nhật alias plugin".into())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn result_quality_and_summary(){
        assert_eq!(quality("Pin: không phát hiện thông tin"),Quality::Unavailable);
        assert_eq!(quality("Swap: không được cấu hình"),Quality::Available);
        assert_eq!(quality("Laptop — tổng quan\nCPU: 20%\nPin: không phát hiện thông tin"),Quality::Partial);
        let result=ToolResult{tool:Intent::Battery,text:"Pin: không khả dụng".into(),quality:Quality::Unavailable,retried:true};
        let formatted=format_results(&[result],true);
        assert!(formatted.contains("0/1 đầy đủ"));assert!(formatted.contains("đã thử lại"));
    }
    #[test] fn closed_plans(){
        assert_eq!(plan("CPU,RAM"),vec![Intent::Cpu,Intent::Memory]);
        for x in ["CPU,CPU","CPU,EXEC","CPU,RAM,TEMP,LOAD","STATUS,RAM","CPU; id","UNKNOWN",""] {assert!(plan(x).is_empty());}
    }
    #[test] fn manifest_data_only(){
        let p=Plugins::parse(r#"{"aliases":{"/p_pin":"BATTERY"}}"#).unwrap();
        assert_eq!(p.resolve("/p_pin"),Some(Intent::Battery));
        assert!(Plugins::parse(r#"{"aliases":{"/p_run":"SHELL"}}"#).is_err());
        assert!(Plugins::parse(r#"{"aliases":{},"command":"id"}"#).is_err());
        assert!(Plugins::parse(r#"{"aliases":{"/status":"CPU"}}"#).is_err());
    }
    #[test] fn plugin_edit_roundtrip(){
        let dir=std::env::temp_dir().join(format!("agent-v-plugin-test-{}",uuid::Uuid::new_v4()));
        let path=dir.join("plugins.json");
        edit_plugins(&path,"/p_pin",Some("BATTERY")).unwrap();
        assert_eq!(Plugins::load(&path).unwrap().resolve("/p_pin"),Some(Intent::Battery));
        assert!(edit_plugins(&path,"/p_bad",Some("EXEC")).is_err());
        edit_plugins(&path,"/p_pin",None).unwrap();
        assert!(Plugins::load(&path).unwrap().resolve("/p_pin").is_none());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test] fn memory_only_explicit(){
        let mut m=Memory::default();m.remember(&[Intent::Cpu]);
        assert_eq!(m.recall("kiểm tra lại?"),Some(vec![Intent::Cpu]));
        assert!(m.recall("mở terminal").is_none());
    }
}
