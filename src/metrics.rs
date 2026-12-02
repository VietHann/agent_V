//! Local aggregate resource metrics. No process, interface address, or personal file data.
use serde::{Serialize,Deserialize};
use std::{fs,path::Path,time::{Duration,Instant,SystemTime,UNIX_EPOCH},collections::BTreeMap};
use rusqlite::{params,Connection,OptionalExtension};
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
fn init(db:&Connection)->rusqlite::Result<()>{
 db.execute_batch(SCHEMA)?;
 db.execute_batch("CREATE TABLE IF NOT EXISTS alert_freshness(kind TEXT PRIMARY KEY, last_seen INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS alert_settings(kind TEXT PRIMARY KEY, threshold REAL NOT NULL, enabled INTEGER NOT NULL CHECK(enabled IN(0,1))); CREATE TABLE IF NOT EXISTS alert_events(id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, active INTEGER NOT NULL, value REAL NOT NULL, at INTEGER NOT NULL);")
}
const RULES:[(&str,f64,f64,bool);4]=[("TEMP",90.0,85.0,false),("RAM",90.0,85.0,false),("DISK",90.0,85.0,false),("BATTERY",15.0,20.0,true)];
fn threshold_valid(kind:&str,threshold:f64)->bool{
 threshold.is_finite()&&match kind{"TEMP"=>(60.0..=100.0).contains(&threshold),"RAM"|"DISK"=>(50.0..=99.0).contains(&threshold),"BATTERY"=>(5.0..=50.0).contains(&threshold),_=>false}
}
fn rule(db:&Connection,kind:&str,default:f64)->rusqlite::Result<(f64,bool)>{
 Ok(db.query_row("SELECT threshold,enabled FROM alert_settings WHERE kind=?1",[kind],|r|Ok((r.get::<_,f64>(0)?,r.get::<_,i64>(1)?==1))).optional()?.filter(|(v,_)|threshold_valid(kind,*v)).unwrap_or((default,true)))
}
fn transition(value:f64,active:bool,trigger:f64,reset:f64,low:bool)->bool{
 if low {if active{value<reset}else{value<=trigger}}else if active{value>reset}else{value>=trigger}
}
#[cfg(test)]
fn record(db:&mut Connection,s:&Sample)->rusqlite::Result<()>{
 init(db)?;record_initialized(db,s)
}
fn record_initialized(db:&mut Connection,s:&Sample)->rusqlite::Result<()>{
 let tx=db.transaction()?;
 tx.execute("INSERT OR REPLACE INTO resource_samples VALUES(?1,?2,?3,?4,?5,?6,?7)",params![s.at,s.cpu,s.ram,s.disk,s.gpu,s.temp,s.battery])?;
 for ((kind,default,default_reset,low),value) in RULES.into_iter().zip([s.temp,s.ram,s.disk,s.battery]){
  let (trigger,enabled)=rule(&tx,kind,default)?;
  let reset=trigger+(default_reset-default);
  let Some(value)=value else{continue;};
  tx.execute("INSERT INTO alert_freshness VALUES(?1,?2) ON CONFLICT(kind) DO UPDATE SET last_seen=excluded.last_seen",params![kind,s.at])?;
  let old=tx.query_row("SELECT active FROM resource_alerts WHERE kind=?1",[kind],|r|r.get::<_,i64>(0)).unwrap_or(0)!=0;
  let active=enabled && !(kind=="BATTERY"&&!s.discharging) && transition(value,old,trigger,reset,low);
  if active!=old{tx.execute("INSERT INTO alert_events(kind,active,value,at) VALUES(?1,?2,?3,?4)",params![kind,active as i64,value,s.at])?;}
  tx.execute("INSERT INTO resource_alerts VALUES(?1,?2,?3,?4) ON CONFLICT(kind) DO UPDATE SET active=excluded.active,value=excluded.value,at=CASE WHEN active!=excluded.active THEN excluded.at ELSE at END",params![kind,active as i64,value,s.at])?;
 }
 tx.execute("DELETE FROM resource_samples WHERE at<?1",[s.at-86400])?;
 tx.execute("DELETE FROM resource_samples WHERE at IN (SELECT at FROM resource_samples ORDER BY at DESC LIMIT -1 OFFSET 1440)",[])?;
 tx.execute("DELETE FROM alert_events WHERE at<?1",[s.at-604800])?;
 tx.execute("DELETE FROM alert_events WHERE id IN (SELECT id FROM alert_events ORDER BY id DESC LIMIT -1 OFFSET 500)",[])?;
 tx.commit()
}
#[derive(Serialize)]struct Point{at:i64,cpu:Option<f64>,ram:Option<f64>,gpu:Option<f64>}
#[derive(Serialize)]struct Alert{kind:String,value:f64,at:i64}
pub fn history()->Result<String,Box<dyn std::error::Error>>{
 let db=crate::store::open()?;init(&db)?;
 let mut q=db.prepare("SELECT at,cpu,ram,gpu FROM resource_samples ORDER BY at DESC LIMIT 120")?;
 let mut rows=q.query_map([],|r|Ok(Point{at:r.get(0)?,cpu:r.get(1)?,ram:r.get(2)?,gpu:r.get(3)?}))?.collect::<rusqlite::Result<Vec<_>>>()?;rows.reverse();
 let timestamp=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
 let mut a=db.prepare("SELECT a.kind,a.value,a.at FROM resource_alerts a LEFT JOIN alert_settings s ON s.kind=a.kind JOIN alert_freshness f ON f.kind=a.kind WHERE a.active=1 AND coalesce(s.enabled,1)=1 AND f.last_seen BETWEEN ?1 AND ?2 ORDER BY a.kind")?;
 let alerts=a.query_map(params![timestamp-150,timestamp+5],|r|Ok(Alert{kind:r.get(0)?,value:r.get(1)?,at:r.get(2)?}))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let last_sample:Option<i64>=db.query_row("SELECT max(at) FROM resource_samples",[],|r|r.get(0))?;
 let mut stale=Vec::new();
 for (kind,_,_,_) in RULES{
  let seen=db.query_row("SELECT last_seen FROM alert_freshness WHERE kind=?1",[kind],|r|r.get::<_,i64>(0)).optional()?;
  if !seen.is_some_and(|at|at>=timestamp-150&&at<=timestamp+5){stale.push(kind);}
 }
 Ok(serde_json::json!({"history":rows,"alerts":alerts,"last_sample":last_sample,"stale_sensors":stale}).to_string())
}
pub fn export_metadata(db:&Connection)->rusqlite::Result<serde_json::Value>{
 init(db)?;
 let mut q=db.prepare("SELECT at,cpu,ram,disk,gpu,temp,battery FROM resource_samples ORDER BY at DESC LIMIT 1440")?;
 let samples=q.query_map([],|r|Ok(serde_json::json!({"at":r.get::<_,i64>(0)?,"cpu":r.get::<_,Option<f64>>(1)?,"ram":r.get::<_,Option<f64>>(2)?,"disk":r.get::<_,Option<f64>>(3)?,"gpu":r.get::<_,Option<f64>>(4)?,"temp":r.get::<_,Option<f64>>(5)?,"battery":r.get::<_,Option<f64>>(6)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let mut q=db.prepare("SELECT kind,active,value,at FROM alert_events ORDER BY id DESC LIMIT 500")?;
 let events=q.query_map([],|r|Ok(serde_json::json!({"kind":r.get::<_,String>(0)?,"active":r.get::<_,i64>(1)?==1,"value":r.get::<_,f64>(2)?,"at":r.get::<_,i64>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 Ok(serde_json::json!({"samples":samples,"alert_events":events}))
}
pub fn command(args:&[String])->Result<String,Box<dyn std::error::Error>>{
 let db=crate::store::open()?;init(&db)?;
 match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice(){
  ["--alert-settings"]=>{
   let mut rows=Vec::new();
   for (kind,default,_,_) in RULES{let (threshold,enabled)=rule(&db,kind,default)?;rows.push(serde_json::json!({"kind":kind,"threshold":threshold,"enabled":enabled}));}
   Ok(serde_json::to_string(&rows)?)
  }
  ["--alert-set",kind,threshold,mode]=>{
   let threshold:f64=threshold.parse()?;
   if !threshold_valid(kind,threshold)||!matches!(*mode,"on"|"off"){return Err("Ngưỡng hoặc trạng thái không hợp lệ".into());}
   let tx=db.unchecked_transaction()?;
   tx.execute("INSERT INTO alert_settings VALUES(?1,?2,?3) ON CONFLICT(kind) DO UPDATE SET threshold=excluded.threshold,enabled=excluded.enabled",params![kind,threshold,(*mode=="on") as i64])?;
   tx.execute("DELETE FROM resource_alerts WHERE kind=?1",[kind])?;
   tx.commit()?;
   Ok("Đã cập nhật cảnh báo; áp dụng khi có mẫu tiếp theo.".into())
  }
  ["--alert-events"]=>{
   let mut q=db.prepare("SELECT id,kind,active,value,at FROM alert_events ORDER BY id DESC LIMIT 100")?;
   let rows=q.query_map([],|r|Ok(serde_json::json!({"id":r.get::<_,i64>(0)?,"kind":r.get::<_,String>(1)?,"active":r.get::<_,i64>(2)?==1,"value":r.get::<_,f64>(3)?,"at":r.get::<_,i64>(4)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
   Ok(serde_json::to_string(&rows)?)
  }
  _=>Err("Lệnh cảnh báo không hợp lệ".into())
 }
}
pub async fn worker(){
 let mut connection=None;
 let mut interval=tokio::time::interval(Duration::from_secs(60));
 interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
 loop{
  interval.tick().await;
  let s=sample().await;
  let result=(||->Result<(),Box<dyn std::error::Error>>{
   if connection.is_none(){let db=crate::store::open()?;init(&db)?;connection=Some(db);}
   record_initialized(connection.as_mut().ok_or("Không có kết nối SQLite")?,&s)?;
   Ok(())
  })();
  if result.is_err(){connection=None;eprintln!("Không lưu được mẫu tài nguyên.");}
 }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn custom_alerts_and_events(){
  let mut db=Connection::open_in_memory().unwrap();init(&db).unwrap();
  assert!(!threshold_valid("RAM",100.0));assert!(!threshold_valid("TEMP",f64::NAN));
  db.execute("INSERT INTO alert_settings VALUES('RAM',75,1),('TEMP',90,0)",[]).unwrap();
  let mut s=Sample{at:100000,ram:Some(80.0),temp:Some(95.0),..Sample::default()};
  record(&mut db,&s).unwrap();s.at+=60;record(&mut db,&s).unwrap();
  assert_eq!(db.query_row("SELECT count(*) FROM alert_events",[],|r|r.get::<_,i64>(0)).unwrap(),1);
  s.at+=60;s.ram=Some(69.0);record(&mut db,&s).unwrap();
  assert_eq!(db.query_row("SELECT count(*) FROM alert_events",[],|r|r.get::<_,i64>(0)).unwrap(),2);
 }
 #[test]fn sensor_freshness_and_export(){
  let mut db=Connection::open_in_memory().unwrap();
  let mut s=Sample{at:100000,ram:Some(95.0),..Sample::default()};
  record(&mut db,&s).unwrap();s.at+=60;s.ram=None;record(&mut db,&s).unwrap();
  assert_eq!(db.query_row("SELECT last_seen FROM alert_freshness WHERE kind='RAM'",[],|r|r.get::<_,i64>(0)).unwrap(),100000);
  let data=export_metadata(&db).unwrap();assert_eq!(data["samples"].as_array().unwrap().len(),2);assert_eq!(data["alert_events"].as_array().unwrap().len(),1);
 }
 #[test]fn counters(){assert_eq!(cpu_delta((100,50),(200,75)),Some(75.0));assert_eq!(cpu_delta((100,50),(10,5)),None);assert_eq!(mem("MemTotal: 1000 kB\nMemAvailable: 250 kB"),Some(75.0));
 let a=networks("eth0: 100 0 0 0 0 0 0 0 200 0 0 0 0 0 0 0");let b=networks("eth0: 300 0 0 0 0 0 0 0 600 0 0 0 0 0 0 0");assert_eq!(network_delta(&a,&b,2.0),Some((100.0,200.0)));assert!(network_delta(&b,&a,1.0).is_none());}
 #[test]fn alerts_and_retention(){let mut db=Connection::open_in_memory().unwrap();let mut s=Sample{at:100000,cpu:Some(50.0),ram:Some(92.0),disk:Some(91.0),temp:Some(92.0),battery:Some(10.0),discharging:true,..Sample::default()};record(&mut db,&s).unwrap();let count=|db:&Connection|db.query_row("SELECT count(*) FROM resource_alerts WHERE active=1",[],|r|r.get::<_,i64>(0)).unwrap();assert_eq!(count(&db),4);
 s.at+=60;s.ram=Some(87.0);s.disk=Some(84.0);s.temp=Some(84.0);s.discharging=false;record(&mut db,&s).unwrap();assert_eq!(count(&db),1);s.at+=90000;s.ram=Some(80.0);record(&mut db,&s).unwrap();assert_eq!(count(&db),0);assert_eq!(db.query_row("SELECT count(*) FROM resource_samples",[],|r|r.get::<_,i64>(0)).unwrap(),1);}
}
