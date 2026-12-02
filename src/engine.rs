//! Closed, read-only tool registry. No dynamic execution, paths or shell input.
use crate::{health, intent::{self,Intent}};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, io::Write, os::{fd::AsRawFd,unix::fs::{PermissionsExt,DirBuilderExt,OpenOptionsExt,MetadataExt}}, path::{Path,PathBuf}, time::{Duration,Instant}};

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
fn valid_plan(items:&[Intent])->bool{
    !items.is_empty()&&items.len()<=3&&!items.contains(&Intent::Unknown)
        && !items.iter().enumerate().any(|(i,item)|items[..i].contains(item))
        && (items.len()==1||(!items.contains(&Intent::Help)&&!items.contains(&Intent::Status)))
}
async fn bounded_read(tool:Intent)->String{
    tokio::time::timeout(Duration::from_secs(2),execute_one(tool)).await.unwrap_or_else(|_|format!("{}: không khả dụng (hết thời gian)",name(tool)))
}
pub async fn collect(items:&[Intent])->Vec<ToolResult>{
    if !valid_plan(items){return Vec::new();}
    let mut out=Vec::new();
    for &tool in items{
        let mut text=bounded_read(tool).await;
        let mut state=quality(&text);
        let mut retried=false;
        if state==Quality::Unavailable && tool!=Intent::Help{
            tokio::time::sleep(Duration::from_millis(200)).await;
            let next=bounded_read(tool).await;
            state=quality(&next);text=next;retried=true;
        }
        out.push(ToolResult{tool,text,quality:state,retried});
    }
    out
}
pub async fn local_read(text:&str)->Result<String,&'static str>{
    if text.len()>2048{return Err("Yêu cầu quá dài");}
    let items=intent::local_plan(text);
    if !valid_plan(&items)||items.contains(&Intent::Help)||!crate::store::permitted(&items){return Err("Kế hoạch không hợp lệ hoặc công cụ bị tắt");}
    let started=Instant::now();
    let results=tokio::time::timeout(Duration::from_secs(15),collect(&items)).await.map_err(|_|"Hết thời gian đọc chỉ số")?;
    if !crate::store::permitted(&items){return Err("Quyền công cụ đã thay đổi trong lúc đọc.");}
    let rows=results.iter().map(|r|serde_json::json!({"tool":name(r.tool),"quality":match r.quality{Quality::Available=>"available",Quality::Partial=>"partial",Quality::Unavailable=>"unavailable"},"retried":r.retried,"text":r.text})).collect::<Vec<_>>();
    Ok(serde_json::json!({"elapsed_ms":started.elapsed().as_millis() as u64,"results":rows,"summary":format_results(&results,true)}).to_string())
}
// Deterministic local planner, reader and evaluator. No LLM, shell or external app execution.
fn assessment_plan(text:&str)->Result<Vec<Intent>,&'static str>{
    if text.len()>2048{return Err("Yêu cầu quá dài");}
    let items=intent::local_plan(text);
    if !valid_plan(&items)||items.contains(&Intent::Help){return Err("Chỉ chấp nhận tối đa ba công cụ giám sát rõ ràng.");}
    Ok(items)
}
pub fn assessment_preview(text:&str)->Result<String,&'static str>{
    let items=assessment_plan(text)?;
    let rows=items.iter().map(|i|serde_json::json!({"tool":name(*i),"allowed":crate::store::permitted(&[*i])})).collect::<Vec<_>>();
    Ok(serde_json::json!({"source":"local_rules","network_used":false,"executed":false,"allowed":crate::store::permitted(&items),"tools":rows}).to_string())
}
async fn timed_read(item:Intent)->Result<(ToolResult,u64),&'static str>{
    let start=Instant::now();
    if !crate::store::permitted(&[item]){return Err("Quyền công cụ đã thay đổi.");}
    let row=collect(&[item]).await.into_iter().next().ok_or("Không có kết quả công cụ.")?;
    Ok((row,start.elapsed().as_millis() as u64))
}
fn assessment_report(rows:Vec<(ToolResult,u64)>,mode:&str,elapsed:u64)->serde_json::Value{
    let available=rows.iter().filter(|(r,_)|r.quality==Quality::Available).count();
    let partial=rows.iter().filter(|(r,_)|r.quality==Quality::Partial).count();
    let unavailable=rows.len()-available-partial;
    let retry_count=rows.iter().filter(|(r,_)|r.retried).count();
    let results=rows.iter().map(|(r,ms)|serde_json::json!({"tool":name(r.tool),"quality":match r.quality{Quality::Available=>"available",Quality::Partial=>"partial",Quality::Unavailable=>"unavailable"},"elapsed_ms":ms,"retried":r.retried,"text":r.text})).collect::<Vec<_>>();
    let missing=rows.iter().filter(|(r,_)|r.quality!=Quality::Available).map(|(r,_)|name(r.tool)).collect::<Vec<_>>();
    serde_json::json!({"source":"local_rules","network_used":false,"executed":true,"mode":mode,"elapsed_ms":elapsed,"available":available,"partial":partial,"unavailable":unavailable,"retry_count":retry_count,"complete":available==rows.len()&&!rows.is_empty(),"incomplete_tools":missing,"results":results})
}
pub async fn assess_local(text:&str,mode:&str)->Result<String,&'static str>{
    if !matches!(mode,"sequential"|"parallel"){return Err("Chế độ không hợp lệ.");}
    let items=assessment_plan(text)?;
    if !crate::store::permitted(&items){return Err("Kế hoạch chứa công cụ bị tắt.");}
    let started=Instant::now();
    let work=async{
        let mut rows=Vec::new();
        if mode=="parallel"&&items.len()>=2{
            let (a,b)=tokio::join!(timed_read(items[0]),timed_read(items[1]));
            rows.push(a?);rows.push(b?);
            if items.len()==3{rows.push(timed_read(items[2]).await?);}
        }else{
            for &item in &items{rows.push(timed_read(item).await?);}
        }
        Ok::<_,&'static str>(rows)
    };
    let rows=tokio::time::timeout(Duration::from_secs(15),work).await.map_err(|_|"Hết thời gian đánh giá.")??;
    if !crate::store::permitted(&items){return Err("Quyền đã thay đổi; không trả dữ liệu.");}
    Ok(assessment_report(rows,mode,started.elapsed().as_millis() as u64).to_string())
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
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AliasFile { #[serde(default="plugin_schema")] schema_version:u32, aliases: BTreeMap<String,String> }
fn plugin_schema()->u32{1}
#[derive(Default)]
pub struct Plugins { aliases:BTreeMap<String,Intent> }
impl Plugins {
    fn parse(data:&str)->Result<Self,&'static str>{
        let f:AliasFile=serde_json::from_str(data).map_err(|_|"Manifest không hợp lệ")?;
        if f.schema_version!=plugin_schema(){return Err("Phiên bản manifest plugin không tương thích");}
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
        if !meta.is_file() || meta.len()>8192 || meta.permissions().mode()&0o077!=0 || meta.uid()!=unsafe{libc::geteuid()} {return Err("Manifest phải là file thường, quyền 0600");}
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
fn plugin_lock(path:&Path)->Result<fs::File,&'static str>{
    let dir=path.parent().ok_or("Thiếu thư mục plugin")?;
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|_|"Không tạo được thư mục")?;
    let meta=fs::symlink_metadata(dir).map_err(|_|"Không đọc được thư mục")?;
    if !meta.is_dir()||meta.permissions().mode()&0o077!=0||meta.uid()!=unsafe{libc::geteuid()}{return Err("Thư mục plugin không an toàn");}
    let file=fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK).open(dir.join("plugins.lock")).map_err(|_|"Không mở được lock plugin")?;
    let meta=file.metadata().map_err(|_|"Không đọc được lock")?;
    if !meta.is_file()||meta.permissions().mode()&0o077!=0||meta.uid()!=unsafe{libc::geteuid()}{return Err("Lock plugin không an toàn");}
    if unsafe{libc::flock(file.as_raw_fd(),libc::LOCK_EX|libc::LOCK_NB)}!=0{return Err("Đang có thao tác chỉnh plugin khác");}
    Ok(file)
}
fn edit_plugins(path:&Path,alias:&str,target:Option<&str>)->Result<(),&'static str>{
    let _lock=plugin_lock(path)?;
    let mut p=Plugins::load(path)?;
    if let Some(target)=target{
        let item=Plugins::parse(&serde_json::json!({"aliases":{(alias):target}}).to_string())?;
        p.aliases.extend(item.aliases);
    }else if p.aliases.remove(alias).is_none(){return Err("Alias không tồn tại");}
    let names:BTreeMap<_,_>=p.aliases.iter().map(|(k,i)|(k.as_str(),name(*i))).collect();
    let data=serde_json::to_vec_pretty(&serde_json::json!({"schema_version":plugin_schema(),"aliases":names})).map_err(|_|"Không mã hóa được plugin")?;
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
        ["--plugin-check"]=>{let p=Plugins::load(&path)?;return Ok(format!("Manifest schema: {} | tương thích | {} alias",plugin_schema(),p.aliases.len()));}
        ["--plugin-json"]=>{
            let p=Plugins::load(&path)?;
            let enabled=crate::store::aliases_enabled();
            let rows=p.aliases.iter().map(|(alias,i)|serde_json::json!({"alias":alias,"tool":name(*i),"global_enabled":enabled,"tool_allowed":crate::store::permitted(&[*i])})).collect::<Vec<_>>();
            return Ok(serde_json::json!({"schema_version":plugin_schema(),"aliases":rows}).to_string());
        }
        ["--plugin-preview",alias,target]=>{
            let _=Plugins::parse(&serde_json::json!({"aliases":{(*alias):target}}).to_string())?;
            let p=Plugins::load(&path)?;
            if !p.aliases.contains_key(*alias)&&p.aliases.len()>=32{return Err("Quá nhiều alias");}
            let allowed=crate::store::permitted(&[from_name(target)]);
            return Ok(format!("{} → {} | {} | quyền tool: {} | hệ alias: {} | chưa lưu",alias,target,if p.aliases.contains_key(*alias){"sửa"}else{"thêm"},if allowed{"ON"}else{"OFF"},if crate::store::aliases_enabled(){"ON"}else{"OFF"}));
        }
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
    #[test] fn typed_plan_validation(){
        assert!(valid_plan(&[Intent::Cpu,Intent::Memory]));
        assert!(!valid_plan(&[Intent::Cpu,Intent::Cpu]));
        assert!(!valid_plan(&[Intent::Status,Intent::Cpu]));
        assert!(!valid_plan(&[Intent::Help,Intent::Battery]));
        assert!(!valid_plan(&[Intent::Unknown]));
    }
    #[test] fn assessment_quality_report(){
        let rows=vec![(ToolResult{tool:Intent::Cpu,text:"CPU: 5%".into(),quality:Quality::Available,retried:false},200),
        (ToolResult{tool:Intent::Battery,text:"Pin: không phát hiện".into(),quality:Quality::Unavailable,retried:true},210)];
        let report=assessment_report(rows,"parallel",210);
        assert_eq!(report["available"],1);assert_eq!(report["unavailable"],1);
        assert_eq!(report["retry_count"],1);assert_eq!(report["complete"],false);
        assert_eq!(report["incomplete_tools"][0],"BATTERY");
        assert!(assessment_plan("check cpu and ram").is_ok());
        assert!(assessment_plan("check cpu and run shell").is_err());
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
        assert!(Plugins::parse(r#"{"schema_version":2,"aliases":{}}"#).is_err());
        assert!(Plugins::parse(r#"{"schema_version":1,"aliases":{}}"#).is_ok());
    }
    #[test] fn plugin_lock_prevents_concurrent_edit(){
        let dir=std::env::temp_dir().join(format!("agent-v-lock-test-{}",uuid::Uuid::new_v4()));
        let path=dir.join("plugins.json");
        let lock=plugin_lock(&path).unwrap();
        assert!(edit_plugins(&path,"/p_cpu",Some("CPU")).is_err());
        drop(lock);
        assert!(edit_plugins(&path,"/p_cpu",Some("CPU")).is_ok());
        fs::remove_dir_all(dir).unwrap();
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
}
