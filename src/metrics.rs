//! Local aggregate resource metrics. No process, interface address, or personal file data.
use serde::{Serialize,Deserialize};
use std::{fs,path::Path,time::{Duration,Instant,SystemTime,UNIX_EPOCH},collections::BTreeMap};
use rusqlite::{params,Connection};
#[derive(Debug,Default,Serialize,Deserialize,Clone)]
pub struct Sample {
 pub at:i64,pub cpu:Option<f64>,pub ram:Option<f64>,pub disk:Option<f64>,
 pub disk_total_gib:Option<f64>,pub disk_free_gib:Option<f64>,
 pub gpu:Option<f64>,pub gpu_count:usize,pub rx_bps:Option<f64>,pub tx_bps:Option<f64>,
 pub battery:Option<f64>,pub battery_health:Option<f64>,pub discharging:bool,pub temp:Option<f64>,
}
fn read(p:impl AsRef<Path>)->Option<String>{Some(fs::read_to_string(p).ok()?.trim().into())}
fn num(p:impl AsRef<Path>)->Option<f64>{read(p)?.parse::<f64>().ok().filter(|n|n.is_finite()&&*n>=0.0)}
fn percent(used:f64,total:f64)->Option<f64>{if total>0.0&&used>=0.0&&used<=total{Some(100.0*used/total)}else{None}}
fn cpu_ticks(s:&str)->Option<(u64,u64)>{
 let mut p=s.lines().next()?.split_whitespace();if p.next()?!="cpu"{return None;}
 let v=p.take(8).map(str::parse::<u64>).collect::<Result<Vec<_>,_>>().ok()?;
 if v.len()<4{return None;}Some((v.iter().try_fold(0u64,|a,b|a.checked_add(*b))?,v[3].checked_add(*v.get(4).unwrap_or(&0))?))
}
fn cpu_delta(a:(u64,u64),b:(u64,u64))->Option<f64>{
 let t=b.0.checked_sub(a.0)?;let idle=b.1.checked_sub(a.1)?;percent(t.checked_sub(idle)? as f64,t as f64)
}
fn mem(s:&str)->Option<f64>{
 let field=|name:&str|s.lines().find_map(|l|{let(k,v)=l.split_once(':')?;if k!=name{return None;}v.split_whitespace().next()?.parse::<u64>().ok()});
 let total=field("MemTotal")?;let avail=field("MemAvailable")?;percent(total.checked_sub(avail)? as f64,total as f64)
}
fn disk()->Option<(f64,f64,f64)>{
 let mut out=std::mem::MaybeUninit::<libc::statvfs>::uninit();
 // Constant NUL-terminated root path; statvfs only reads aggregate filesystem counters.
 if unsafe{libc::statvfs(c"/".as_ptr(),out.as_mut_ptr())}!=0{return None;}
 let v=unsafe{out.assume_init()};let total=v.f_blocks as f64;let used=total-v.f_bfree as f64;let available=v.f_bavail as f64;
 let gib=v.f_frsize as f64/1073741824.0;
 Some((percent(used,used+available)?,total*gib,available*gib))
}
fn networks(s:&str)->BTreeMap<String,(u64,u64)>{
 s.lines().filter_map(|line|{let(name,counters)=line.split_once(':')?;let name=name.trim();if name=="lo"||name.is_empty(){return None;}
 let v=counters.split_whitespace().map(str::parse::<u64>).collect::<Result<Vec<_>,_>>().ok()?;
 Some((name.into(),(*v.first()?,*v.get(8)?)))}).collect()
}
fn network_delta(a:&BTreeMap<String,(u64,u64)>,b:&BTreeMap<String,(u64,u64)>,seconds:f64)->Option<(f64,f64)>{
 if seconds<=0.0||a.is_empty()||a.keys().ne(b.keys()){return None;}
 let mut rx=0u64;let mut tx=0u64;
 for (name,(r,t)) in b{let old=a.get(name)?;rx=rx.checked_add(r.checked_sub(old.0)?)?;tx=tx.checked_add(t.checked_sub(old.1)?)?;}
 Some((rx as f64/seconds,tx as f64/seconds))
}
fn gpu()->(usize,Option<f64>){
 let mut count=0;let mut values:Vec<f64>=Vec::new();
 if let Ok(entries)=fs::read_dir("/sys/class/drm"){
  for e in entries.flatten(){let name=e.file_name();let name=name.to_string_lossy();if !name.strip_prefix("card").is_some_and(|s|!s.is_empty()&&s.bytes().all(|b|b.is_ascii_digit())){continue;}
   let dev=e.path().join("device");if !dev.exists(){continue;}count+=1;
   if let Some(v)=num(dev.join("gpu_busy_percent")).filter(|v|*v<=100.0){values.push(v);}
  }
 }(count,values.into_iter().reduce(f64::max))
}
fn battery()->(Option<f64>,Option<f64>,bool){
 if let Ok(entries)=fs::read_dir("/sys/class/power_supply"){
  let mut entries=entries.flatten().collect::<Vec<_>>();entries.sort_by_key(|e|e.file_name());
  for e in entries{let p=e.path();if read(p.join("type")).as_deref()!=Some("Battery"){continue;}
   let health= ["energy","charge"].iter().find_map(|kind|{let full=num(p.join(format!("{kind}_full")))?;let design=num(p.join(format!("{kind}_full_design")))?;if design>0.0{Some(100.0*full/design)}else{None}});
   return (num(p.join("capacity")).filter(|v|*v<=100.0),health,read(p.join("status")).as_deref()==Some("Discharging"));
  }
 }(None,None,false)
}
fn temp()->Option<f64>{
 fs::read_dir("/sys/class/thermal").ok()?.flatten().filter_map(|e|{
 let p=e.path();let kind=read(p.join("type"))?;if !matches!(kind.as_str(),"x86_pkg_temp"|"cpu_thermal"|"cpu-thermal"){return None;}
 let v=read(p.join("temp"))?.parse::<f64>().ok()?/1000.0;if (-40.0..=150.0).contains(&v){Some(v)}else{None}
 }).reduce(f64::max)
}
pub async fn sample()->Sample{
 let at=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
 let a=read("/proc/stat").and_then(|s|cpu_ticks(&s));let n=read("/proc/net/dev").map(|s|networks(&s));let start=Instant::now();
 tokio::time::sleep(Duration::from_millis(250)).await;
 let cpu=a.zip(read("/proc/stat").and_then(|s|cpu_ticks(&s))).and_then(|(a,b)|cpu_delta(a,b));
 let net=n.zip(read("/proc/net/dev").map(|s|networks(&s))).and_then(|(a,b)|network_delta(&a,&b,start.elapsed().as_secs_f64()));
 let d=disk();let (gpu_count,gpu)=gpu();let (battery,battery_health,discharging)=battery();
 Sample{at,cpu,ram:read("/proc/meminfo").and_then(|s|mem(&s)),disk:d.map(|d|d.0),disk_total_gib:d.map(|d|d.1),disk_free_gib:d.map(|d|d.2),gpu,gpu_count,rx_bps:net.map(|n|n.0),tx_bps:net.map(|n|n.1),battery,battery_health,discharging,temp:temp()}
}
const SCHEMA:&str="CREATE TABLE IF NOT EXISTS resource_samples(at INTEGER PRIMARY KEY, cpu REAL, ram REAL, disk REAL, gpu REAL, temp REAL, battery REAL); CREATE TABLE IF NOT EXISTS resource_alerts(kind TEXT PRIMARY KEY, active INTEGER NOT NULL, value REAL NOT NULL, at INTEGER NOT NULL);";
fn init(db:&Connection)->rusqlite::Result<()>{db.execute_batch(SCHEMA)}
const RULES:[(&str,f64,f64,bool);4]=[("TEMP",90.0,85.0,false),("RAM",90.0,85.0,false),("DISK",90.0,85.0,false),("BATTERY",15.0,20.0,true)];
fn transition(value:f64,active:bool,trigger:f64,reset:f64,low:bool)->bool{
 if low {if active{value<reset}else{value<=trigger}}else if active{value>reset}else{value>=trigger}
}
fn record(db:&mut Connection,s:&Sample)->rusqlite::Result<()>{
 init(db)?;let tx=db.transaction()?;
 tx.execute("INSERT OR REPLACE INTO resource_samples VALUES(?1,?2,?3,?4,?5,?6,?7)",params![s.at,s.cpu,s.ram,s.disk,s.gpu,s.temp,s.battery])?;
 for ((kind,trigger,reset,low),value) in RULES.into_iter().zip([s.temp,s.ram,s.disk,s.battery]){
  let Some(value)=value else{continue;};
  let old=tx.query_row("SELECT active FROM resource_alerts WHERE kind=?1",[kind],|r|r.get::<_,i64>(0)).unwrap_or(0)!=0;
  let active=if kind=="BATTERY"&&!s.discharging{false}else{transition(value,old,trigger,reset,low)};
  tx.execute("INSERT INTO resource_alerts VALUES(?1,?2,?3,?4) ON CONFLICT(kind) DO UPDATE SET active=excluded.active,value=excluded.value,at=CASE WHEN active!=excluded.active THEN excluded.at ELSE at END",params![kind,active as i64,value,s.at])?;
 }
 tx.execute("DELETE FROM resource_samples WHERE at<?1",[s.at-86400])?;
 tx.execute("DELETE FROM resource_samples WHERE at IN (SELECT at FROM resource_samples ORDER BY at DESC LIMIT -1 OFFSET 1440)",[])?;
 tx.commit()
}
#[derive(Serialize)]struct Point{at:i64,cpu:Option<f64>,ram:Option<f64>,gpu:Option<f64>}
#[derive(Serialize)]struct Alert{kind:String,value:f64,at:i64}
pub fn history()->Result<String,Box<dyn std::error::Error>>{
 let db=crate::store::open()?;init(&db)?;
 let mut q=db.prepare("SELECT at,cpu,ram,gpu FROM resource_samples ORDER BY at DESC LIMIT 120")?;
 let mut rows=q.query_map([],|r|Ok(Point{at:r.get(0)?,cpu:r.get(1)?,ram:r.get(2)?,gpu:r.get(3)?}))?.collect::<rusqlite::Result<Vec<_>>>()?;rows.reverse();
 let mut a=db.prepare("SELECT kind,value,at FROM resource_alerts WHERE active=1 ORDER BY kind")?;
 let alerts=a.query_map([],|r|Ok(Alert{kind:r.get(0)?,value:r.get(1)?,at:r.get(2)?}))?.collect::<rusqlite::Result<Vec<_>>>()?;
 Ok(serde_json::json!({"history":rows,"alerts":alerts}).to_string())
}
pub async fn worker(){
 loop{
  let s=sample().await;
  if let Ok(mut db)=crate::store::open(){if record(&mut db,&s).is_err(){eprintln!("Không lưu được mẫu tài nguyên.");}}
  tokio::time::sleep(Duration::from_secs(60)).await;
 }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn counters(){assert_eq!(cpu_delta((100,50),(200,75)),Some(75.0));assert_eq!(cpu_delta((100,50),(10,5)),None);assert_eq!(mem("MemTotal: 1000 kB\nMemAvailable: 250 kB"),Some(75.0));
 let a=networks("eth0: 100 0 0 0 0 0 0 0 200 0 0 0 0 0 0 0");let b=networks("eth0: 300 0 0 0 0 0 0 0 600 0 0 0 0 0 0 0");assert_eq!(network_delta(&a,&b,2.0),Some((100.0,200.0)));assert!(network_delta(&b,&a,1.0).is_none());}
 #[test]fn alerts_and_retention(){let mut db=Connection::open_in_memory().unwrap();let mut s=Sample{at:100000,cpu:Some(50.0),ram:Some(92.0),disk:Some(91.0),temp:Some(92.0),battery:Some(10.0),discharging:true,..Sample::default()};record(&mut db,&s).unwrap();let count=|db:&Connection|db.query_row("SELECT count(*) FROM resource_alerts WHERE active=1",[],|r|r.get::<_,i64>(0)).unwrap();assert_eq!(count(&db),4);
 s.at+=60;s.ram=Some(87.0);s.disk=Some(84.0);s.temp=Some(84.0);s.discharging=false;record(&mut db,&s).unwrap();assert_eq!(count(&db),1);s.at+=90000;s.ram=Some(80.0);record(&mut db,&s).unwrap();assert_eq!(count(&db),0);assert_eq!(db.query_row("SELECT count(*) FROM resource_samples",[],|r|r.get::<_,i64>(0)).unwrap(),1);}
}
