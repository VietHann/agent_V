//! Private SQLite storage and a bounded local health-task queue.
use crate::{engine,intent::Intent};
use rusqlite::{params,Connection,OptionalExtension,TransactionBehavior};
use serde::Serialize;
use std::{fs,io::Write,os::{fd::AsRawFd,unix::fs::{DirBuilderExt,OpenOptionsExt,PermissionsExt,MetadataExt}},path::{Path,PathBuf},time::{Duration,SystemTime,UNIX_EPOCH}};
type Result<T>=std::result::Result<T,Box<dyn std::error::Error>>;
const SCHEMA:&str=r#"
CREATE TABLE IF NOT EXISTS jobs(
 id TEXT PRIMARY KEY, plan TEXT NOT NULL, priority INTEGER NOT NULL,
 due INTEGER NOT NULL, created INTEGER NOT NULL, updated INTEGER NOT NULL,
 state TEXT NOT NULL CHECK(state IN ('QUEUED','RUNNING','DONE','FAILED','CANCELLED')),
 attempts INTEGER NOT NULL DEFAULT 0, max_attempts INTEGER NOT NULL,
 result TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS jobs_due ON jobs(state,due,priority);
CREATE INDEX IF NOT EXISTS jobs_retention ON jobs(state,updated);
CREATE INDEX IF NOT EXISTS jobs_created ON jobs(created DESC);
CREATE TABLE IF NOT EXISTS job_control(id TEXT PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE, paused INTEGER NOT NULL DEFAULT 0, parent TEXT, progress INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS imported_history(id TEXT PRIMARY KEY, plan TEXT NOT NULL, state TEXT NOT NULL, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS schedules(id TEXT PRIMARY KEY, plan TEXT NOT NULL, interval_seconds INTEGER NOT NULL, next_due INTEGER NOT NULL, priority INTEGER NOT NULL, max_attempts INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS schedule_jobs(job_id TEXT PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE, schedule_id TEXT NOT NULL REFERENCES schedules(id) ON DELETE CASCADE);
CREATE INDEX IF NOT EXISTS schedule_jobs_schedule ON schedule_jobs(schedule_id);
CREATE TABLE IF NOT EXISTS paused_schedules(id TEXT PRIMARY KEY REFERENCES schedules(id) ON DELETE CASCADE);
CREATE TABLE IF NOT EXISTS policy(tool TEXT PRIMARY KEY, enabled INTEGER NOT NULL CHECK(enabled IN(0,1)));
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS observations(id INTEGER PRIMARY KEY, at INTEGER NOT NULL, plan TEXT NOT NULL, delivered INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS conversation(id INTEGER PRIMARY KEY, at INTEGER NOT NULL, request TEXT NOT NULL, reply TEXT NOT NULL, plan TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS job_control_parent ON job_control(parent);
CREATE INDEX IF NOT EXISTS schedules_due ON schedules(next_due);
CREATE INDEX IF NOT EXISTS imported_history_at ON imported_history(at);
CREATE INDEX IF NOT EXISTS observations_at ON observations(at);
CREATE INDEX IF NOT EXISTS conversation_at ON conversation(at);
INSERT OR IGNORE INTO settings VALUES('retention_days',30),('memory_enabled',1),('transcript_enabled',0),('detailed_response',0),('aliases_enabled',1);
"#;
fn now()->i64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64}
fn private_dir()->Result<PathBuf>{
 let home=std::env::var_os("HOME").ok_or("Thiếu HOME")?;
 let dir=Path::new(&home).join(".local/state/agent-v");
 fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
 let m=fs::symlink_metadata(&dir)?;
 if !m.is_dir() || m.permissions().mode()&0o077!=0 || m.uid()!=unsafe{libc::geteuid()}{return Err("Thư mục dữ liệu phải có quyền 0700".into());}
 Ok(dir)
}
fn private_file(path:&Path)->Result<()>{
 match fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path){
  Ok(_)=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.into()),
 }
 let m=fs::symlink_metadata(path)?;
 if !m.is_file()||m.permissions().mode()&0o077!=0||m.uid()!=unsafe{libc::geteuid()}{return Err("File dữ liệu phải là file thường, quyền 0600".into());}
 Ok(())
}
pub fn service_lock()->Result<fs::File>{
 let path=private_dir()?.join("service.lock");
 let file=fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK).open(path)?;
 let m=file.metadata()?;
 if !m.is_file()||m.permissions().mode()&0o077!=0||m.uid()!=unsafe{libc::geteuid()}{return Err("Lock không an toàn".into());}
 if unsafe{libc::flock(file.as_raw_fd(),libc::LOCK_EX|libc::LOCK_NB)}!=0{return Err("Agent V service đã chạy".into());}
 Ok(file)
}
pub(crate) fn open()->Result<Connection>{
 let path=private_dir()?.join("agent-v.sqlite3");private_file(&path)?;
 let db=Connection::open(path)?;
 db.busy_timeout(Duration::from_secs(3))?;
 db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")?;
 db.execute_batch(SCHEMA)?;Ok(db)
}
fn encode(items:&[Intent])->String{items.iter().map(|i|engine::name(*i)).collect::<Vec<_>>().join(",")}
fn allowed(db:&Connection,items:&[Intent])->Result<bool>{
 if items.is_empty(){return Ok(false);}
 let mut names=items.iter().map(|i|engine::name(*i)).collect::<Vec<_>>();
 if names.contains(&"STATUS"){names.extend(["CPU","RAM","SWAP","BATTERY","TEMP","LOAD","UPTIME"]);}
 for name in names{
  let enabled=db.query_row("SELECT enabled FROM policy WHERE tool=?1",[name],|r|r.get::<_,i64>(0)).optional()?.unwrap_or(1);
  if enabled!=1 || name=="UNKNOWN"{return Ok(false);}
 }
 Ok(true)
}
pub fn permitted(items:&[Intent])->bool{open().and_then(|db|allowed(&db,items)).unwrap_or(false)}
fn setting(db:&Connection,key:&str)->Result<i64>{Ok(db.query_row("SELECT value FROM settings WHERE key=?1",[key],|r|r.get(0))?)}
fn prune(db:&Connection)->Result<()>{
 db.execute("DELETE FROM imported_history WHERE at<?1",[now()-setting(db,"retention_days")?.clamp(1,365)*86400])?;
 db.execute("DELETE FROM imported_history WHERE id IN (SELECT id FROM imported_history ORDER BY at DESC,id LIMIT -1 OFFSET 2000)",[])?;
 let cutoff=now()-setting(db,"retention_days")?.clamp(1,365)*86400;
 db.execute("DELETE FROM jobs WHERE state IN ('DONE','FAILED','CANCELLED') AND updated<?1 AND id NOT IN (SELECT parent FROM job_control WHERE parent IS NOT NULL)",[cutoff])?;
 db.execute("DELETE FROM observations WHERE at<?1",[cutoff])?;
 db.execute("DELETE FROM conversation WHERE at<?1",[cutoff])?;
 db.execute("DELETE FROM conversation WHERE id IN (SELECT id FROM conversation ORDER BY id DESC LIMIT -1 OFFSET 500)",[])?;
 db.execute("DELETE FROM observations WHERE id IN (SELECT id FROM observations ORDER BY id DESC LIMIT -1 OFFSET 2000)",[])?;
 db.execute("DELETE FROM jobs WHERE id IN (SELECT id FROM jobs WHERE state IN ('DONE','FAILED','CANCELLED') AND id NOT IN (SELECT parent FROM job_control WHERE parent IS NOT NULL) ORDER BY updated DESC LIMIT -1 OFFSET 2000)",[])?;
 Ok(())
}
pub fn observe(items:&[Intent],delivered:bool){
 let outcome=(||->Result<()>{
  let db=open()?;
  if setting(&db,"memory_enabled")?==1 && !items.contains(&Intent::Help){
   db.execute("INSERT INTO observations(at,plan,delivered) VALUES(?1,?2,?3)",params![now(),encode(items),delivered as i64])?;
   prune(&db)?;
  }Ok(())
 })();
 if outcome.is_err(){eprintln!("Không lưu được lịch sử tool SQLite.");}
}
#[derive(Serialize)]
struct Job{ id:String,plan:String,priority:i64,due:i64,state:String,attempts:i64,max_attempts:i64,result:String }
fn jobs(db:&Connection,limit:i64)->Result<Vec<Job>>{
 let mut q=db.prepare("SELECT id,plan,priority,due,state,attempts,max_attempts,result FROM jobs ORDER BY created DESC,rowid DESC LIMIT ?1")?;
 let rows=q.query_map([limit],|r|Ok(Job{id:r.get(0)?,plan:r.get(1)?,priority:r.get(2)?,due:r.get(3)?,state:r.get(4)?,attempts:r.get(5)?,max_attempts:r.get(6)?,result:r.get(7)?}))?;
 Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}
fn enqueue(db:&mut Connection,plan:&str,delay:i64,priority:i64,max_attempts:i64)->Result<String>{
 let items=engine::plan(plan);
 if items.is_empty()||items.contains(&Intent::Help){return Err("Chỉ chấp nhận 1–3 tool giám sát đã đăng ký".into());}
 if !(0..=2592000).contains(&delay)||!(0..=9).contains(&priority)||!(1..=3).contains(&max_attempts){return Err("Delay 0–2592000 giây, priority 0–9, attempts 1–3".into());}
 let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if !allowed(&tx,&items)?{return Err("Tool bị tắt theo chính sách".into());}
 let count:i64=tx.query_row("SELECT count(*) FROM jobs WHERE state IN ('QUEUED','RUNNING')",[],|r|r.get(0))?;
 if count>=100{return Err("Hàng đợi đã đầy".into());}
 let id=uuid::Uuid::new_v4().to_string();let t=now();
 tx.execute("INSERT INTO jobs(id,plan,priority,due,created,updated,state,max_attempts) VALUES(?1,?2,?3,?4,?5,?5,'QUEUED',?6)",params![id,encode(&items),priority,t+delay,t,max_attempts])?;
 tx.commit()?;Ok(id)
}
#[derive(Serialize)]
struct Schedule{id:String,plan:String,interval_seconds:i64,next_due:i64,priority:i64,max_attempts:i64,paused:bool}
fn schedules(db:&Connection)->Result<Vec<Schedule>>{
 let mut q=db.prepare("SELECT s.id,s.plan,s.interval_seconds,s.next_due,s.priority,s.max_attempts,p.id IS NOT NULL FROM schedules s LEFT JOIN paused_schedules p ON p.id=s.id ORDER BY s.next_due,s.id")?;
 let rows=q.query_map([],|r|Ok(Schedule{id:r.get(0)?,plan:r.get(1)?,interval_seconds:r.get(2)?,next_due:r.get(3)?,priority:r.get(4)?,max_attempts:r.get(5)?,paused:r.get(6)?}))?;
 Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}
fn add_schedule(db:&mut Connection,plan:&str,interval:i64,priority:i64,attempts:i64)->Result<String>{
 let items=engine::plan(plan);
 if items.is_empty()||items.contains(&Intent::Help)||!(60..=2592000).contains(&interval)||!(0..=9).contains(&priority)||!(1..=3).contains(&attempts){return Err("Lịch giám sát không hợp lệ".into());}
 let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if !allowed(&tx,&items)?{return Err("Tool bị tắt".into());}
 let count:i64=tx.query_row("SELECT count(*) FROM schedules",[],|r|r.get(0))?;
 if count>=20{return Err("Tối đa 20 lịch".into());}
 let id=uuid::Uuid::new_v4().to_string();
 tx.execute("INSERT INTO schedules VALUES(?1,?2,?3,?4,?5,?6)",params![id,encode(&items),interval,now()+interval,priority,attempts])?;
 tx.commit()?;Ok(id)
}
fn edit_schedule(db:&mut Connection,id:&str,plan:&str,interval:i64,priority:i64,attempts:i64)->Result<()>{
 let items=engine::plan(plan);
 if items.is_empty()||items.contains(&Intent::Help)||!(60..=2592000).contains(&interval)||!(0..=9).contains(&priority)||!(1..=3).contains(&attempts){return Err("Lịch không hợp lệ".into());}
 let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if !allowed(&tx,&items)?{return Err("Tool bị tắt".into());}
 if tx.execute("UPDATE schedules SET plan=?1,interval_seconds=?2,priority=?3,max_attempts=?4,next_due=?5 WHERE id=?6",params![encode(&items),interval,priority,attempts,now()+interval,id])?!=1{return Err("Không tìm thấy lịch".into());}
 tx.commit()?;Ok(())
}
fn edit_pending(db:&mut Connection,id:&str,delay:i64,priority:i64)->Result<()>{
 if !(0..=2592000).contains(&delay)||!(0..=9).contains(&priority){return Err("Delay hoặc priority không hợp lệ".into());}
 let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let plan:String=tx.query_row("SELECT plan FROM jobs WHERE id=?1 AND state='QUEUED'",[id],|r|r.get(0))?;
 if !allowed(&tx,&engine::plan(&plan))?{return Err("Tool bị tắt".into());}
 let t=now();
 tx.execute("UPDATE jobs SET due=?1,priority=?2,updated=?3 WHERE id=?4 AND state='QUEUED'",params![t+delay,priority,t,id])?;
 tx.commit()?;Ok(())
}
fn job_detail(db:&Connection,id:&str)->Result<String>{
 let row=db.query_row("SELECT j.id,j.plan,j.state,j.priority,j.due,j.created,j.updated,j.attempts,j.max_attempts,j.result,coalesce(c.paused,0),coalesce(c.progress,CASE WHEN j.state='DONE' THEN 100 ELSE 0 END),c.parent FROM jobs j LEFT JOIN job_control c ON c.id=j.id WHERE j.id=?1",[id],|r|Ok(serde_json::json!({"id":r.get::<_,String>(0)?,"plan":r.get::<_,String>(1)?,"state":r.get::<_,String>(2)?,"priority":r.get::<_,i64>(3)?,"due":r.get::<_,i64>(4)?,"created":r.get::<_,i64>(5)?,"updated":r.get::<_,i64>(6)?,"attempts":r.get::<_,i64>(7)?,"max_attempts":r.get::<_,i64>(8)?,"result":r.get::<_,String>(9)?,"paused":r.get::<_,i64>(10)?==1,"progress":r.get::<_,i64>(11)?,"parent":r.get::<_,Option<String>>(12)?})))?;
 Ok(serde_json::to_string_pretty(&row)?)
}
fn schedule_pause(db:&mut Connection,id:&str,pause:bool)->Result<()>{
 let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let interval:i64=tx.query_row("SELECT interval_seconds FROM schedules WHERE id=?1",[id],|r|r.get(0))?;
 if pause{tx.execute("INSERT OR IGNORE INTO paused_schedules VALUES(?1)",[id])?;}
 else{let removed=tx.execute("DELETE FROM paused_schedules WHERE id=?1",[id])?;
  if removed>0{tx.execute("UPDATE schedules SET next_due=?1 WHERE id=?2",params![now()+interval.clamp(60,2592000),id])?;}
 }
 tx.commit()?;Ok(())
}
fn schedules_ready(db:&Connection,t:i64)->Result<bool>{
 Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM schedules s LEFT JOIN paused_schedules p ON p.id=s.id WHERE s.next_due<=?1 AND p.id IS NULL)",[t],|r|r.get(0))?)
}
fn tick_schedules(db:&mut Connection,t:i64)->Result<()>{
 if !schedules_ready(db,t)?{return Ok(());}
 let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let due=schedules(&tx)?;
 for schedule in due.into_iter().filter(|s|!s.paused&&s.next_due<=t){
  let items=engine::plan(&schedule.plan);
  let count:i64=tx.query_row("SELECT count(*) FROM jobs WHERE state IN ('QUEUED','RUNNING')",[],|r|r.get(0))?;
  let pending:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM schedule_jobs sj JOIN jobs j ON j.id=sj.job_id WHERE sj.schedule_id=?1 AND j.state IN ('QUEUED','RUNNING'))",[&schedule.id],|r|r.get(0))?;
  if count<100 && !pending && !items.contains(&Intent::Help) && allowed(&tx,&items)?{
   let id=uuid::Uuid::new_v4().to_string();
   tx.execute("INSERT INTO jobs(id,plan,priority,due,created,updated,state,max_attempts) VALUES(?1,?2,?3,?4,?4,?4,'QUEUED',?5)",params![id,encode(&items),schedule.priority,t,schedule.max_attempts])?;
   tx.execute("INSERT INTO schedule_jobs VALUES(?1,?2)",params![id,schedule.id])?;
  }
  // Coalesce missed intervals after sleep; never create a backlog.
  tx.execute("UPDATE schedules SET next_due=?1 WHERE id=?2",params![t+schedule.interval_seconds.clamp(60,2592000),schedule.id])?;
 }
 tx.commit()?;Ok(())
}
fn local_plan(db:&Connection,text:&str)->Result<Vec<Intent>>{
 let plan=crate::intent::local_plan(text);
 if plan.is_empty()||plan.contains(&Intent::Help)||!allowed(db,&plan)?{return Err("Yêu cầu không khớp tool giám sát được phép".into());}
 Ok(plan)
}
fn plan_chain(db:&mut Connection,text:&str)->Result<Vec<String>>{
 let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let items=local_plan(&tx,text)?;
 let count:i64=tx.query_row("SELECT count(*) FROM jobs WHERE state IN ('QUEUED','RUNNING')",[],|r|r.get(0))?;
 if count+items.len() as i64>100{return Err("Hàng đợi đầy".into());}
 let mut ids:Vec<String>=Vec::new();let t=now();
 for item in items{
  let id=uuid::Uuid::new_v4().to_string();
  tx.execute("INSERT INTO jobs(id,plan,priority,due,created,updated,state,max_attempts) VALUES(?1,?2,5,?3,?3,?3,'QUEUED',2)",params![id,engine::name(item),t])?;
  if let Some(parent)=ids.last(){tx.execute("INSERT INTO job_control(id,parent) VALUES(?1,?2)",params![id,parent])?;}
  ids.push(id);
 }
 tx.commit()?;Ok(ids)
}
fn dependency(db:&mut Connection,plan:&str,parent:&str,priority:i64)->Result<String>{
 let items=engine::plan(plan);
 if items.is_empty()||items.contains(&Intent::Help)||!(0..=9).contains(&priority){return Err("Kế hoạch không hợp lệ".into());}
 let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
 if !allowed(&tx,&items)?{return Err("Tool bị tắt".into());}
 let parent_state:String=tx.query_row("SELECT state FROM jobs WHERE id=?1",[parent],|r|r.get(0))?;
 if matches!(parent_state.as_str(),"FAILED"|"CANCELLED"){return Err("Tác vụ cha không thành công".into());}
 let count:i64=tx.query_row("SELECT count(*) FROM jobs WHERE state IN ('QUEUED','RUNNING')",[],|r|r.get(0))?;
 if count>=100{return Err("Hàng đợi đầy".into());}
 let id=uuid::Uuid::new_v4().to_string();let t=now();
 tx.execute("INSERT INTO jobs(id,plan,priority,due,created,updated,state,max_attempts) VALUES(?1,?2,?3,?4,?4,?4,'QUEUED',2)",params![id,encode(&items),priority,t])?;
 tx.execute("INSERT INTO job_control(id,parent) VALUES(?1,?2)",params![id,parent])?;
 tx.commit()?;Ok(id)
}
fn pause(db:&mut Connection,id:&str,paused:bool)->Result<()>{
 let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let state:String=tx.query_row("SELECT state FROM jobs WHERE id=?1",[id],|r|r.get(0))?;
 if state!="QUEUED"{return Err("Chỉ tạm dừng/tiếp tục tác vụ chưa chạy".into());}
 tx.execute("INSERT INTO job_control(id,paused) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET paused=excluded.paused",params![id,paused as i64])?;
 tx.commit()?;Ok(())
}
fn recover_jobs(db:&Connection,t:i64)->Result<usize>{
 let count=db.execute("UPDATE jobs SET state=CASE WHEN attempts<max_attempts THEN 'QUEUED' ELSE 'FAILED' END, updated=?1, result='Tác vụ gián đoạn' WHERE state='RUNNING' AND updated<?2",params![t,t-60])?;
 if count>0{db.execute("UPDATE job_control SET progress=0 WHERE progress!=0 AND id IN (SELECT id FROM jobs WHERE state='QUEUED')",[])?;}
 Ok(count)
}
fn cascade_cancel(db:&Connection,t:i64)->Result<()>{
 db.execute("WITH RECURSIVE blocked(id) AS (SELECT id FROM jobs WHERE state IN ('FAILED','CANCELLED') UNION SELECT c.id FROM job_control c JOIN blocked b ON c.parent=b.id JOIN jobs j ON j.id=c.id WHERE j.state='QUEUED') UPDATE jobs SET state='CANCELLED',updated=?1,result='Tác vụ cha không thành công' WHERE state='QUEUED' AND id IN (SELECT id FROM blocked)",[t])?;
 db.execute("UPDATE job_control SET parent=NULL WHERE parent IS NOT NULL AND id IN (SELECT id FROM jobs WHERE state IN ('DONE','FAILED','CANCELLED'))",[])?;
 Ok(())
}
fn queue_ready(db:&Connection,t:i64)->Result<bool>{
 let ready=db.query_row("SELECT EXISTS(SELECT 1 FROM jobs WHERE state='RUNNING' AND updated<?1) OR EXISTS(SELECT 1 FROM jobs j LEFT JOIN job_control c ON c.id=j.id LEFT JOIN jobs p ON p.id=c.parent WHERE j.state='QUEUED' AND (p.state IN ('FAILED','CANCELLED') OR (j.due<=?2 AND coalesce(c.paused,0)=0 AND (c.parent IS NULL OR p.state='DONE'))))",params![t-60,t],|r|r.get(0))?;
 Ok(ready)
}
fn claim(db:&mut Connection,t:i64)->Result<Option<Job>>{
 if !queue_ready(db,t)?{return Ok(None);}
 let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
 // An expired lease can be recovered only for the same bounded read-only plan.
 recover_jobs(&tx,t)?;
 cascade_cancel(&tx,t)?;
 let active:i64=tx.query_row("SELECT count(*) FROM jobs WHERE state='RUNNING'",[],|r|r.get(0))?;
 if active>=2{tx.commit()?;return Ok(None);}
 let job=tx.query_row("SELECT j.id,j.plan,j.priority,j.due,j.state,j.attempts,j.max_attempts,j.result FROM jobs j LEFT JOIN job_control c ON c.id=j.id LEFT JOIN jobs p ON p.id=c.parent WHERE j.state='QUEUED' AND j.due<=?1 AND coalesce(c.paused,0)=0 AND (c.parent IS NULL OR p.state='DONE') ORDER BY j.priority DESC,j.due,j.created,j.rowid LIMIT 1",[t],|r|Ok(Job{id:r.get(0)?,plan:r.get(1)?,priority:r.get(2)?,due:r.get(3)?,state:r.get(4)?,attempts:r.get(5)?,max_attempts:r.get(6)?,result:r.get(7)?})).optional()?;
 let job=if let Some(mut j)=job{
  tx.execute("UPDATE jobs SET state='RUNNING',attempts=attempts+1,updated=?1 WHERE id=?2",params![t,j.id])?;
  tx.execute("INSERT INTO job_control(id,progress) VALUES(?1,0) ON CONFLICT(id) DO UPDATE SET progress=0",[&j.id])?;
  j.attempts+=1; j.state="RUNNING".into();Some(j)
 }else{None};
 tx.commit()?;Ok(job)
}
fn complete(db:&Connection,j:&Job,success:bool,output:&str,retryable:bool)->Result<()>{
 let state=if success{"DONE"}else if retryable&&j.attempts<j.max_attempts{"QUEUED"}else{"FAILED"};
 let t=now();let due=if state=="QUEUED"{t+15*j.attempts}else{j.due};
 let output:String=output.chars().take(2048).collect();
 let tx=db.unchecked_transaction()?;
 let changed=tx.execute("UPDATE jobs SET state=?1,result=?2,due=?3,updated=?4 WHERE id=?5 AND state='RUNNING' AND attempts=?6",params![state,output,due,t,j.id,j.attempts])?;
 if changed==1{
  tx.execute("UPDATE job_control SET parent=CASE WHEN ?1 IN ('DONE','FAILED') THEN NULL ELSE parent END, progress=CASE WHEN ?1='DONE' THEN 100 WHEN ?1='QUEUED' THEN 0 ELSE progress END WHERE id=?2",params![state,j.id])?;
  if state=="FAILED"{cascade_cancel(&tx,t)?;}
 }
 tx.commit()?;Ok(())
}
fn cancel(db:&Connection,id:&str)->Result<()>{
 let tx=db.unchecked_transaction()?;let t=now();
 if tx.execute("UPDATE jobs SET state='CANCELLED',updated=?1,result='' WHERE id=?2 AND state IN ('QUEUED','RUNNING')",params![t,id])?!=1{return Err("Không tìm thấy tác vụ đang chờ/chạy".into());}
 cascade_cancel(&tx,t)?;tx.commit()?;Ok(())
}
async fn run_job(j:Job){
 let Ok(db)=open() else{return;};
 let items=engine::plan(&j.plan);
 let result=if !allowed(&db,&items).unwrap_or(false){complete(&db,&j,false,"Tool bị tắt hoặc kế hoạch không hợp lệ",false)}
 else{
  let work=async{
   let mut results=Vec::new();
   for (index,item) in items.iter().enumerate(){
    let current=db.query_row("SELECT state FROM jobs WHERE id=?1 AND attempts=?2",params![j.id,j.attempts],|r|r.get::<_,String>(0)).ok();
    if current.as_deref()!=Some("RUNNING"){return None;}
    if !allowed(&db,&items).unwrap_or(false){return Some((false,"Tool bị tắt".into(),false));}
    results.extend(engine::collect(&[*item]).await);
    let progress=((index+1)*100/items.len()) as i64;
    let _=db.execute("UPDATE job_control SET progress=?1 WHERE id=?2 AND EXISTS(SELECT 1 FROM jobs WHERE id=?2 AND state='RUNNING' AND attempts=?3)",params![progress,j.id,j.attempts]);
   }
   if !allowed(&db,&items).unwrap_or(false){return Some((false,"Quyền tool đã thay đổi; kết quả không được lưu.".into(),false));}
   let ok=!results.is_empty()&&results.iter().all(|r|r.quality!=engine::Quality::Unavailable);
   Some((ok,engine::format_results(&results,false),true))
  };
  match tokio::time::timeout(Duration::from_secs(10),work).await{
   Ok(Some((ok,output,retry)))=>complete(&db,&j,ok,&output,retry),
   Ok(None)=>Ok(()),
   Err(_)=>complete(&db,&j,false,"Hết thời gian đọc chỉ số",true),
  }
 };
 if result.is_err(){eprintln!("Không cập nhật được tác vụ SQLite.");}
}
fn batch_ready(db:&mut Connection,last_prune:&mut Option<std::time::Instant>)->Result<Vec<Job>>{
 if last_prune.is_none_or(|last|last.elapsed()>=Duration::from_secs(3600)){
  let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
  prune(&tx)?;tx.commit()?;*last_prune=Some(std::time::Instant::now());
 }
 let t=now();
 tick_schedules(db,t)?;
 let mut jobs=Vec::new();
 for _ in 0..2{if let Some(j)=claim(db,t)?{jobs.push(j);}else{break;}}
 Ok(jobs)
}
pub async fn worker(){
 let mut last_prune=None;
 let mut connection=None;
 let mut delay=3u64;
 loop{
  let batch=(||->Result<Vec<Job>>{
   if connection.is_none(){connection=Some(open()?);}
   batch_ready(connection.as_mut().ok_or("Không có kết nối SQLite")?,&mut last_prune)
  })();
  match batch{
   Ok(mut jobs)=>{
    delay=3;
    if let Some(a)=jobs.pop(){if let Some(b)=jobs.pop(){tokio::join!(run_job(a),run_job(b));}else{run_job(a).await;}}
   }
   Err(_)=>{connection=None;eprintln!("Không đọc được hàng đợi SQLite.");delay=(delay*2).min(30);}
  }
  tokio::time::sleep(Duration::from_secs(delay)).await;
 }
}
pub fn detailed_response()->bool{open().and_then(|db|setting(&db,"detailed_response")).unwrap_or(0)==1}
pub fn persistent_recall(text:&str)->Option<Vec<Intent>>{
 if !crate::intent::recall_request(text){return None;}
 let db=open().ok()?;
 if setting(&db,"memory_enabled").ok()?!=1{return None;}
 let plan:String=db.query_row("SELECT plan FROM observations WHERE delivered=1 AND at>=?1 AND at<=?2 AND plan!='HELP' ORDER BY id DESC LIMIT 1",params![now()-86400,now()],|r|r.get(0)).ok()?;
 let plan=engine::plan(&plan);if plan.is_empty()||!allowed(&db,&plan).ok()?{None}else{Some(plan)}
}
// Only explicit opt-in accepted monitoring requests are stored. Never sent to GPT.
pub fn transcript(request:&str,reply:&str,items:&[Intent]){
 if items.is_empty()||items.contains(&Intent::Help){return;}
 let outcome=(||->Result<()>{
  let db=open()?;
  if setting(&db,"transcript_enabled")?!=1{return Ok(());}
  let request=request.chars().take(2048).collect::<String>();
  let reply=reply.chars().take(3000).collect::<String>();
  db.execute("INSERT INTO conversation(at,request,reply,plan) VALUES(?1,?2,?3,?4)",params![now(),request,reply,encode(items)])?;
  prune(&db)
 })();
 if outcome.is_err(){eprintln!("Không lưu được hội thoại cục bộ.");}
}
fn conversation(db:&Connection,query:&str)->Result<String>{conversation_page(db,query,i64::MAX)}
fn conversation_page(db:&Connection,query:&str,before:i64)->Result<String>{
 if query.chars().count()>128{return Err("Tìm kiếm quá dài".into());}
 let query=query.trim().to_lowercase();
 // SQLite lower() is ASCII-only by default; use Rust Unicode lowercase on bounded local records.
 let mut q=db.prepare("SELECT id,at,request,reply,plan FROM conversation WHERE id<?1 ORDER BY id DESC LIMIT 500")?;
 let rows=q.query_map([before],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?)))?;
 let mut result=Vec::new();
 for row in rows{
  let (id,at,request,reply,plan)=row?;
  if !query.is_empty()&&!request.to_lowercase().contains(&query)&&!plan.to_lowercase().contains(&query){continue;}
  result.push(serde_json::json!({"id":id,"at":at,"request":request,"reply":reply,"plan":plan}));
  if result.len()==20{break;}
 }
 Ok(serde_json::to_string(&result)?)
}
pub async fn ai_health_summary()->Result<String>{
 let db=open()?;
 let items=[Intent::Cpu,Intent::Memory,Intent::Battery,Intent::Temperature,Intent::Swap,Intent::Load,Intent::Uptime];
 let mut result=Vec::new();
 for item in items{if allowed(&db,&[item])?{result.extend(engine::collect(&[item]).await);}}
 let mut checked=Vec::new();
 for row in result{if allowed(&db,&[row.tool])?{checked.push(row);}}
 let result=checked;
 if result.is_empty(){return Err("Không có công cụ được phép".into());}
 Ok(engine::format_results(&result,true))
}
pub fn ai_history_summary()->Result<String>{
 let db=open()?;
 let mut q=db.prepare("SELECT plan,count(*) FROM conversation GROUP BY plan ORDER BY count(*) DESC LIMIT 20")?;
 let rows=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let safe=rows.into_iter().filter_map(|(plan,n)|{let items=engine::plan(&plan);if items.is_empty(){None}else{Some(format!("{}: {} lượt",encode(&items),n))}}).collect::<Vec<_>>();
 if safe.is_empty(){return Err("Chưa có thống kê hội thoại".into());}
 Ok(safe.join("\n"))
}
pub fn aliases_enabled()->bool{open().and_then(|db|setting(&db,"aliases_enabled")).unwrap_or(0)==1}
fn history(db:&Connection)->Result<String>{
 let mut q=db.prepare("SELECT plan,count(*),sum(delivered) FROM observations GROUP BY plan ORDER BY count(*) DESC,plan LIMIT 20")?;
 let rows=q.query_map([],|r|Ok(format!("{} | {} yêu cầu | {} đã gửi",r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?)))?;
 let lines=rows.collect::<rusqlite::Result<Vec<_>>>()?;
 Ok(format!("Memory metadata: {} | retention {} ngày\n{}",if setting(db,"memory_enabled")?==1{"ON"}else{"OFF"},setting(db,"retention_days")?,lines.join("\n")))
}
fn import_legacy(db:&mut Connection,path:&Path)->Result<usize>{
 let m=fs::symlink_metadata(path)?;
 if !m.is_file()||m.len()>65536||m.permissions().mode()&0o077!=0{return Err("File lịch sử cũ không hợp lệ".into());}
 let data:serde_json::Value=serde_json::from_str(&fs::read_to_string(path)?)?;
 let rows=data["records"].as_array().ok_or("Sai định dạng")?;
 let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let mut count=0;
 for r in rows.iter().rev().take(64){
  let Some(id)=r["id"].as_str().filter(|v|uuid::Uuid::parse_str(v).is_ok()) else{continue;};
  let Some(status)=r["status"].as_str().filter(|v|matches!(*v,"COMPLETED"|"DELIVERY_FAILED"|"INTERRUPTED")) else{continue;};
  let Some(tools)=r["tools"].as_array() else{continue;};
  if tools.iter().any(|x|x.as_str().is_none()){continue;}
  let plan=tools.iter().filter_map(|x|x.as_str()).collect::<Vec<_>>().join(",");
  let items=engine::plan(&plan);
  if items.is_empty()||items.contains(&Intent::Help){continue;}
  let Some(at)=r["started"].as_i64().filter(|v|*v>0&&*v<=now()) else{continue;};
  if at<now()-setting(&tx,"retention_days")?.clamp(1,365)*86400{continue;}
  count+=tx.execute("INSERT OR IGNORE INTO imported_history VALUES(?1,?2,?3,?4)",params![id,encode(&items),status,at])?;
 }
 prune(&tx)?;tx.commit()?;Ok(count)
}
// Restore only validated historical metadata from a local backup. Never restore jobs,
// permissions, settings, conversation text or runnable state.
fn restore_history(db:&mut Connection,path:&Path)->Result<usize>{
 let m=fs::symlink_metadata(path)?;
 if !m.is_file()||m.len()>32*1024*1024||m.permissions().mode()&0o077!=0{return Err("Backup không hợp lệ".into());}
 let source=Connection::open_with_flags(path,rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
 source.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
 let ok:String=source.query_row("PRAGMA quick_check(1)",[],|r|r.get(0))?;
 if ok!="ok"{return Err("Backup lỗi integrity".into());}
 let mut q=source.prepare("SELECT at,plan,delivered FROM observations ORDER BY id DESC LIMIT 2000")?;
 let rows=q.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?)))?;
 let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let mut count=0;
 for row in rows{
  let (at,plan,delivered)=row?;
  let items=engine::plan(&plan);
  if items.is_empty()||items.contains(&Intent::Help)||at<now()-setting(&tx,"retention_days")?.clamp(1,365)*86400||at>now()||!matches!(delivered,0|1){continue;}
  count+=tx.execute("INSERT INTO observations(at,plan,delivered) SELECT ?1,?2,?3 WHERE NOT EXISTS(SELECT 1 FROM observations WHERE at=?1 AND plan=?2 AND delivered=?3)",params![at,encode(&items),delivered])?;
 }
 prune(&tx)?;tx.commit()?;Ok(count)
}
fn backup_name(name:&str)->bool{
 name.strip_prefix("backup-").and_then(|v|v.strip_suffix(".sqlite3")).is_some_and(|v|v.len()==36&&uuid::Uuid::parse_str(v).is_ok())
}
fn backup_file(name:&str)->Result<PathBuf>{
 if !backup_name(name){return Err("Tên backup không hợp lệ".into());}
 let p=private_dir()?.join(name);let m=fs::symlink_metadata(&p)?;
 if !m.is_file()||m.permissions().mode()&0o077!=0||m.uid()!=unsafe{libc::geteuid()}||m.len()>32*1024*1024{return Err("Backup không hợp lệ".into());}Ok(p)
}
fn backup_list()->Result<String>{
 let mut rows=Vec::new();
 for entry in fs::read_dir(private_dir()?)?.take(4096).flatten(){
  let name=entry.file_name().to_string_lossy().into_owned();
  if !backup_name(&name){continue;}
  let Ok(m)=fs::symlink_metadata(entry.path())else{continue;};
  if m.is_file()&&m.permissions().mode()&0o077==0&&m.uid()==unsafe{libc::geteuid()}{
   let modified=m.modified().ok().and_then(|t|t.duration_since(UNIX_EPOCH).ok()).map(|t|t.as_secs()).unwrap_or(0);
   rows.push((modified,name,m.len()));
  }
 }
 rows.sort_by(|a,b|b.0.cmp(&a.0));Ok(serde_json::to_string(&rows.into_iter().take(50).map(|(at,name,bytes)|serde_json::json!({"name":name,"bytes":bytes,"modified":at})).collect::<Vec<_>>())?)
}
fn check_backup(name:&str)->Result<String>{
 let source=Connection::open_with_flags(backup_file(name)?,rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
 source.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
 let check:String=source.query_row("PRAGMA quick_check(1)",[],|r|r.get(0))?;
 let mut statement=source.prepare("PRAGMA foreign_key_check")?;
 if check!="ok"||statement.exists([])?{return Err("Backup không vượt qua kiểm tra SQLite".into());}
 let tables:i64=source.query_row("SELECT count(*) FROM sqlite_schema WHERE type='table' AND name IN ('jobs','settings','observations')",[],|r|r.get(0))?;
 if tables!=3{return Err("Không nhận diện được backup Agent V".into());}Ok("Backup: kiểm tra SQLite thành công; chưa khôi phục dữ liệu.".into())
}
fn export(db:&Connection,backup:bool)->Result<PathBuf>{
 let dir=private_dir()?;
 let path=dir.join(format!("{}-{}.{}",if backup{"backup"}else{"export"},uuid::Uuid::new_v4(),if backup{"sqlite3"}else{"json"}));
 let mut file=fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&path)?;
 let result=(||->Result<()>{
  if backup{drop(file);db.execute("VACUUM INTO ?1",[path.to_str().ok_or("Đường dẫn không hợp lệ")?])?;
   let verified=Connection::open_with_flags(&path,rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
   verified.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
   let check:String=verified.query_row("PRAGMA quick_check(1)",[],|r|r.get(0))?;
   if check!="ok"{return Err("Backup vừa tạo không vượt qua kiểm tra SQLite".into());}
   drop(verified);fs::File::open(&path)?.sync_all()?;
  }
  else{
   let tx=db.unchecked_transaction()?;
   let mut q=tx.prepare("SELECT at,plan,delivered FROM observations ORDER BY id DESC LIMIT 2000")?;
   let metadata=q.query_map([],|r|Ok(serde_json::json!({"at":r.get::<_,i64>(0)?,"plan":r.get::<_,String>(1)?,"delivered":r.get::<_,i64>(2)?==1})))?.collect::<rusqlite::Result<Vec<_>>>()?;
   drop(q);
   let resources=crate::metrics::export_metadata(&tx)?;
   let data=serde_json::json!({"schema_version":2,"exported_at":now(),"jobs":jobs(&tx,2100)?,"history_summary":history(&tx)?,"observations":metadata,"schedules":schedules(&tx)?,"resources":resources,"includes_conversation_text":false});
   tx.commit()?;
   file.write_all(&serde_json::to_vec_pretty(&data)?)?;file.sync_all()?;
  }
  Ok(())
 })();
 if let Err(e)=result{let _=fs::remove_file(&path);return Err(e);}
 Ok(path)
}
pub fn command(args:&[String])->Result<String>{
 let mut db=open()?;
 let args=args.iter().map(String::as_str).collect::<Vec<_>>();
 match args.as_slice(){
  ["--plan-preview",text]=>{let items=local_plan(&db,text)?;Ok(items.iter().enumerate().map(|(i,tool)|format!("{}. {} | chỉ đọc | {}",i+1,engine::name(*tool),if i==0{"bắt đầu"}else{"sau bước trước"})).collect::<Vec<_>>().join("\n"))}
  ["--plan-add",text]=>Ok(format!("Đã tạo chuỗi tác vụ:\n{}",plan_chain(&mut db,text)?.join("\n"))),
  ["--conversation-summary"]=>{
   let mut q=db.prepare("SELECT plan,count(*),min(at),max(at) FROM conversation GROUP BY plan ORDER BY count(*) DESC,plan LIMIT 20")?;
   let rows=q.query_map([],|r|Ok(format!("{} | {} lượt | từ {} đến {}",r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
   Ok(if rows.is_empty(){"Chưa có hội thoại đã lưu.".into()}else{format!("Tóm tắt thống kê cục bộ (không dùng LLM):\n{}",rows.join("\n"))})
  }
  ["--queue-json"]=>{
   let mut q=db.prepare("SELECT j.id,j.plan,j.state,coalesce(c.paused,0),coalesce(c.progress,CASE WHEN j.state='DONE' THEN 100 ELSE 0 END),j.priority FROM jobs j LEFT JOIN job_control c ON c.id=j.id ORDER BY CASE WHEN j.state='RUNNING' THEN 0 WHEN j.state='QUEUED' THEN 1 ELSE 2 END,j.created DESC LIMIT 100")?;
   let rows=q.query_map([],|r|{let state:String=r.get(2)?;let paused:i64=r.get(3)?;Ok(serde_json::json!({"id":r.get::<_,String>(0)?,"plan":r.get::<_,String>(1)?,"state":if paused==1&&state=="QUEUED"{"PAUSED".to_owned()}else{state},"progress":r.get::<_,i64>(4)?,"priority":r.get::<_,i64>(5)?}))})?.collect::<rusqlite::Result<Vec<_>>>()?;
   Ok(serde_json::to_string(&rows)?)
  }
  ["--queue-events"]=>{
   let mut q=db.prepare("SELECT id,state,updated FROM jobs WHERE state IN ('DONE','FAILED') ORDER BY updated DESC,id LIMIT 100")?;
   let events=q.query_map([],|r|Ok(serde_json::json!({"id":r.get::<_,String>(0)?,"state":r.get::<_,String>(1)?,"at":r.get::<_,i64>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
   Ok(serde_json::to_string(&events)?)
  }
  ["--task-progress",id]=>{
   let (state,paused,progress,parent):(String,i64,i64,Option<String>)=db.query_row("SELECT j.state,coalesce(c.paused,0),coalesce(c.progress,CASE WHEN j.state='DONE' THEN 100 ELSE 0 END),c.parent FROM jobs j LEFT JOIN job_control c ON c.id=j.id WHERE j.id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
   Ok(format!("{} | {}% | {} | phụ thuộc: {}",if paused==1&&state=="QUEUED"{"PAUSED"}else{&state},progress, id,parent.as_deref().unwrap_or("không")))
  }
  ["--task-after",plan,parent,priority]=>Ok(format!("Đã tạo tác vụ phụ thuộc: {}",dependency(&mut db,plan,parent,priority.parse()?)?)),
  ["--task-pause",id]=>{pause(&mut db,id,true)?;Ok("Đã tạm dừng tác vụ chờ".into())}
  ["--task-resume",id]=>{pause(&mut db,id,false)?;Ok("Đã tiếp tục tác vụ".into())}
  ["--memory-status"]=>{let count:i64=db.query_row("SELECT count(*) FROM conversation",[],|r|r.get(0))?;let metadata:i64=db.query_row("SELECT count(*) FROM observations",[],|r|r.get(0))?;Ok(format!("Metadata: {} | {} bản ghi\nHội thoại: {} | {} bản ghi\nRetention: {} ngày",setting(&db,"memory_enabled")?,metadata,setting(&db,"transcript_enabled")?,count,setting(&db,"retention_days")?))}
  ["--data-import-legacy"]=>Ok(format!("Đã nhập {} bản ghi lịch sử cũ, không chạy lại tác vụ",import_legacy(&mut db,&private_dir()?.join("tasks.json"))?)),
  ["--legacy-history"]=>{
   let mut q=db.prepare("SELECT id,plan,state,at FROM imported_history ORDER BY at DESC LIMIT 20")?;
   let rows=q.query_map([],|r|Ok(format!("{} | {} | {} | {}",r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,i64>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
   Ok(if rows.is_empty(){"Chưa có lịch sử nhập".into()}else{rows.join("\n")})
  }
  ["--data-restore-history",name]=>{
   let path=backup_file(name)?;
   check_backup(name)?;
   Ok(format!("Đã nhập {} bản ghi metadata từ backup",restore_history(&mut db,&path)?))
  }
  ["--queue"]=>{let rows=jobs(&db,20)?;Ok(if rows.is_empty(){"Hàng đợi trống".into()}else{rows.into_iter().map(|j|format!("{} | {} | {} | ưu tiên {} | {}/{} | due {}\n{}",j.id,j.plan,j.state,j.priority,j.attempts,j.max_attempts,j.due,j.result)).collect::<Vec<_>>().join("\n")})}
  ["--task-add",plan,delay,priority,attempts]=>Ok(format!("Đã đưa vào hàng đợi: {}",enqueue(&mut db,plan,delay.parse()?,priority.parse()?,attempts.parse()?)?)),
  ["--task-cancel",id]=>{cancel(&db,id)?;Ok("Đã hủy; nếu đang đọc chỉ số, kết quả sẽ bị bỏ qua.".into())}
  ["--task-retry",id]=>{
   let (plan,priority,attempts):(String,i64,i64)=db.query_row("SELECT plan,priority,max_attempts FROM jobs WHERE id=?1 AND state='FAILED'",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
   Ok(format!("Đã tạo tác vụ retry: {}",enqueue(&mut db,&plan,0,priority,attempts)?))
  }
  ["--schedule-json"]=>Ok(serde_json::to_string(&schedules(&db)?)?),
  ["--schedule-list"]=>{let rows=schedules(&db)?;Ok(if rows.is_empty(){"Chưa có lịch định kỳ".into()}else{rows.into_iter().map(|s|format!("{} | {} | mỗi {} giây | next {} | ưu tiên {} | {}",s.id,s.plan,s.interval_seconds,s.next_due,s.priority,if s.paused{"PAUSED"}else{"ACTIVE"})).collect::<Vec<_>>().join("\n")})}
  ["--schedule-add",plan,interval,priority,attempts]=>Ok(format!("Đã tạo lịch: {}",add_schedule(&mut db,plan,interval.parse()?,priority.parse()?,attempts.parse()?)?)),
  ["--schedule-edit",id,plan,interval,priority,attempts]=>{edit_schedule(&mut db,id,plan,interval.parse()?,priority.parse()?,attempts.parse()?)?;Ok("Đã chỉnh lịch; giữ trạng thái tạm dừng và không sửa tác vụ đã tạo.".into())}
  ["--task-edit",id,delay,priority]=>{edit_pending(&mut db,id,delay.parse()?,priority.parse()?)?;Ok("Đã cập nhật thời gian và ưu tiên tác vụ đang chờ.".into())}
  ["--task-detail",id]=>job_detail(&db,id),
  ["--schedule-pause",id]=>{schedule_pause(&mut db,id,true)?;Ok("Đã tạm dừng lịch; tác vụ đã tạo không thay đổi.".into())}
  ["--schedule-resume",id]=>{schedule_pause(&mut db,id,false)?;Ok("Đã tiếp tục lịch, không chạy bù.".into())}
  ["--schedule-remove",id]=>{if db.execute("DELETE FROM schedules WHERE id=?1",[id])?!=1{return Err("Không tìm thấy lịch".into());}Ok("Đã dừng lịch tương lai; tác vụ đã tạo vẫn nằm trong queue.".into())}
  ["--policy-json"]=>{
   let mut rows=Vec::new();
   for name in ["STATUS","CPU","RAM","SWAP","BATTERY","TEMP","LOAD","UPTIME","HELP"]{
    rows.push(serde_json::json!({"tool":name,"allowed":allowed(&db,&[engine::from_name(name)])?}));
   }
   Ok(serde_json::to_string(&rows)?)
  }
  ["--aliases",mode] if matches!(*mode,"on"|"off")=>{db.execute("UPDATE settings SET value=?1 WHERE key='aliases_enabled'",[(*mode=="on") as i64])?;Ok("Đã cập nhật trạng thái alias plugin".into())}
  ["--aliases-status"]=>Ok(if setting(&db,"aliases_enabled")?==1{"ON".into()}else{"OFF".into()}),
  ["--policy"]=>{let mut lines=Vec::new();for tool in ["STATUS","CPU","RAM","SWAP","BATTERY","TEMP","LOAD","UPTIME","HELP"]{lines.push(format!("{tool}: {}",if allowed(&db,&[engine::from_name(tool)])?{"ON"}else{"OFF"}));}Ok(lines.join("\n"))}
  ["--policy-set",tool,state]=>{
   if engine::from_name(tool)==Intent::Unknown||*tool=="HELP"||!matches!(*state,"on"|"off"){return Err("Tool hoặc trạng thái không hợp lệ".into());}
   db.execute("INSERT INTO policy(tool,enabled) VALUES(?1,?2) ON CONFLICT(tool) DO UPDATE SET enabled=excluded.enabled",params![tool,(*state=="on") as i64])?;Ok("Đã cập nhật quyền công cụ".into())
  }
  ["--history"]=>history(&db),
  ["--conversation"]=>conversation(&db,""),
  ["--conversation-search",query]=>conversation(&db,query),
  ["--conversation-page",query,before]=>conversation_page(&db,query,before.parse::<i64>()?),
  ["--conversation-delete",id]=>{
   let id=id.parse::<i64>()?;
   if db.execute("DELETE FROM conversation WHERE id=?1",[id])?!=1{return Err("Không tìm thấy bản ghi hội thoại".into());}
   Ok("Đã xóa bản ghi hội thoại; metadata và backup cũ không thay đổi.".into())
  }
  ["--transcript",mode] if matches!(*mode,"on"|"off")=>{db.execute("UPDATE settings SET value=?1 WHERE key='transcript_enabled'",[(*mode=="on") as i64])?;Ok("Đã cập nhật lưu hội thoại cục bộ".into())}
  ["--response-style",mode] if matches!(*mode,"compact"|"detailed")=>{db.execute("UPDATE settings SET value=?1 WHERE key='detailed_response'",[(*mode=="detailed") as i64])?;Ok("Đã lưu kiểu phản hồi".into())}
  ["--conversation-clear"]=>{db.execute("DELETE FROM conversation",[])?;Ok("Đã xóa hội thoại cục bộ; backup cũ không đổi".into())}
  ["--memory",mode] if matches!(*mode,"on"|"off")=>{db.execute("UPDATE settings SET value=?1 WHERE key='memory_enabled'",[(*mode=="on") as i64])?;Ok("Đã cập nhật lưu lịch sử metadata".into())}
  ["--memory-clear"]=>{let tx=db.transaction()?;tx.execute("DELETE FROM observations",[])?;tx.execute("DELETE FROM conversation",[])?;tx.commit()?;Ok("Đã xóa lịch sử metadata và hội thoại".into())}
  ["--data-prune",days]=>{let days:i64=days.parse()?;if !(1..=365).contains(&days){return Err("Retention 1–365 ngày".into());}let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;tx.execute("UPDATE settings SET value=?1 WHERE key='retention_days'",[days])?;prune(&tx)?;tx.commit()?;Ok("Đã cập nhật retention và dọn dữ liệu hết hạn".into())}
  ["--data-export"]=>Ok(format!("Đã xuất dữ liệu cục bộ: {}",export(&db,false)?.display())),
  ["--data-inventory"]=>{
   let mut counts=Vec::new();
   for (label,sql) in [("jobs","SELECT count(*) FROM jobs"),("schedules","SELECT count(*) FROM schedules"),("metadata","SELECT count(*) FROM observations"),("conversations","SELECT count(*) FROM conversation"),("legacy","SELECT count(*) FROM imported_history")]{
    let count:i64=db.query_row(sql,[],|r|r.get(0))?;counts.push(serde_json::json!({"kind":label,"count":count}));
   }
   let dir=private_dir()?;
   let bytes=|name:&str|fs::symlink_metadata(dir.join(name)).ok().filter(|m|m.is_file()&&m.uid()==unsafe{libc::geteuid()}).map(|m|m.len()).unwrap_or(0);
   let page_size:i64=db.query_row("PRAGMA page_size",[],|r|r.get(0))?;
   let free_pages:i64=db.query_row("PRAGMA freelist_count",[],|r|r.get(0))?;
   Ok(serde_json::json!({"records":counts,"database_bytes":bytes("agent-v.sqlite3"),"wal_bytes":bytes("agent-v.sqlite3-wal"),"shm_bytes":bytes("agent-v.sqlite3-shm"),"reusable_page_bytes":page_size.saturating_mul(free_pages),"retention_days":setting(&db,"retention_days")?}).to_string())
  }
  ["--backup-list"]=>backup_list(),
  ["--backup-check",name]=>check_backup(name),
  ["--backup-delete",name]=>{let p=backup_file(name)?;fs::remove_file(p)?;Ok("Đã xóa backup được chọn, database hiện tại không thay đổi.".into())}
  ["--data-check"]=>{
   let quick:String=db.query_row("PRAGMA quick_check(1)",[],|r|r.get(0))?;
   let mut stmt=db.prepare("PRAGMA foreign_key_check")?;
   let violations=stmt.exists([])?;
   if quick!="ok"||violations{return Err("SQLite integrity check thất bại".into());}
   Ok("SQLite: quick_check OK | foreign_key_check OK".into())
  }
  ["--data-backup"]=>Ok(format!("Đã sao lưu SQLite cục bộ: {}",export(&db,true)?.display())),
  _=>Err("Tham số không hợp lệ; xem docs/REQUIREMENTS.md".into()),
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 fn db()->Connection{let c=Connection::open_in_memory().unwrap();c.execute_batch("PRAGMA foreign_keys=ON;").unwrap();c.execute_batch(SCHEMA).unwrap();c}
 #[test]fn idle_poll_is_read_only_and_delayed_tasks_remain_pending(){
  let mut c=db();
  assert!(!queue_ready(&c,now()).unwrap());assert!(!schedules_ready(&c,now()).unwrap());
  let id=enqueue(&mut c,"RAM",600,5,2).unwrap();
  let schedule=add_schedule(&mut c,"RAM",60,5,2).unwrap();
  let t=now();
  let changes=c.total_changes();
  tick_schedules(&mut c,t).unwrap();assert!(claim(&mut c,t).unwrap().is_none());
  assert_eq!(c.total_changes(),changes);
  assert!(schedules_ready(&c,t+61).unwrap());
  schedule_pause(&mut c,&schedule,true).unwrap();assert!(!schedules_ready(&c,t+61).unwrap());
  assert!(queue_ready(&c,t+601).unwrap());assert_eq!(claim(&mut c,t+601).unwrap().unwrap().id,id);
 }
 #[test]fn queue_order_cancel_and_retry(){
  let mut c=db();let a=enqueue(&mut c,"CPU",0,1,2).unwrap();let b=enqueue(&mut c,"RAM",0,9,2).unwrap();
  let j=claim(&mut c,now()).unwrap().unwrap();assert_eq!(j.id,b);complete(&c,&j,false,"timeout",true).unwrap();
  let j=claim(&mut c,now()).unwrap().unwrap();assert_eq!(j.id,a);cancel(&c,&a).unwrap();complete(&c,&j,true,"CPU",false).unwrap();
  assert_eq!(c.query_row("SELECT state FROM jobs WHERE id=?1",[a],|r|r.get::<_,String>(0)).unwrap(),"CANCELLED");
  let j=claim(&mut c,now()+60).unwrap().unwrap();assert_eq!(j.id,b);assert_eq!(j.attempts,2);complete(&c,&j,false,"timeout",true).unwrap();
  assert!(claim(&mut c,now()+100).unwrap().is_none());
 }
 #[test]fn policy_denies_composite_and_unknown(){
  let mut c=db();c.execute("INSERT INTO policy VALUES('CPU',0)",[]).unwrap();
  assert!(!allowed(&c,&[Intent::Status]).unwrap());
  assert!(enqueue(&mut c,"CPU",0,1,1).is_err());assert!(enqueue(&mut c,"EXEC",0,1,1).is_err());assert!(enqueue(&mut c,"RAM",0,1,1).is_ok());
 }
 #[test]fn schedules_coalesce_and_respect_policy(){
  let mut c=db();let id=add_schedule(&mut c,"CPU",60,5,2).unwrap();
  tick_schedules(&mut c,now()+3600).unwrap();
  assert_eq!(jobs(&c,20).unwrap().len(),1);
  tick_schedules(&mut c,now()+3601).unwrap();assert_eq!(jobs(&c,20).unwrap().len(),1);
  c.execute("INSERT INTO policy VALUES('CPU',0)",[]).unwrap();
  tick_schedules(&mut c,now()+7200).unwrap();assert_eq!(jobs(&c,20).unwrap().len(),1);
  c.execute("DELETE FROM schedules WHERE id=?1",[id]).unwrap();assert!(schedules(&c).unwrap().is_empty());
 }
 #[test]fn transcript_defaults_search_and_prune(){
  let c=db();assert_eq!(setting(&c,"transcript_enabled").unwrap(),0);assert_eq!(setting(&c,"detailed_response").unwrap(),0);
  c.execute("INSERT INTO conversation(at,request,reply,plan) VALUES(?1,'check ram','RAM: 40%','RAM')",[now()]).unwrap();
  assert!(conversation(&c,"RAM").unwrap().contains("check ram"));
  assert_eq!(conversation(&c,"CPU").unwrap(),"[]");
  c.execute("UPDATE conversation SET at=0",[]).unwrap();prune(&c).unwrap();
  assert_eq!(conversation(&c,"").unwrap(),"[]");
 }
 #[test]fn pause_dependency_and_parallel_cap(){
  let mut c=db();let a=enqueue(&mut c,"CPU",0,5,2).unwrap();
  let b=dependency(&mut c,"RAM",&a,9).unwrap();
  pause(&mut c,&a,true).unwrap();assert!(claim(&mut c,now()).unwrap().is_none());
  pause(&mut c,&a,false).unwrap();let first=claim(&mut c,now()).unwrap().unwrap();assert_eq!(first.id,a);
  let x=enqueue(&mut c,"TEMP",0,5,2).unwrap();let second=claim(&mut c,now()).unwrap().unwrap();assert_eq!(second.id,x);
  assert!(claim(&mut c,now()).unwrap().is_none());
  complete(&c,&first,true,"ok",false).unwrap();assert_eq!(claim(&mut c,now()).unwrap().unwrap().id,b);
 }
 #[test]fn failed_parent_cancels_child(){
  let mut c=db();let a=enqueue(&mut c,"CPU",0,5,1).unwrap();
  let b=dependency(&mut c,"RAM",&a,5).unwrap();let j=claim(&mut c,now()).unwrap().unwrap();
  complete(&c,&j,false,"error",false).unwrap();assert!(claim(&mut c,now()).unwrap().is_none());
  assert_eq!(c.query_row("SELECT state FROM jobs WHERE id=?1",[b],|r|r.get::<_,String>(0)).unwrap(),"CANCELLED");
 }
 #[test]fn legacy_import_is_idempotent_and_never_queues(){
  let p=std::env::temp_dir().join(format!("agent-v-legacy-{}.json",uuid::Uuid::new_v4()));
  let data=serde_json::json!({"records":[{"id":uuid::Uuid::new_v4().to_string(),"tools":["CPU"],"status":"COMPLETED","started":now()},{"id":uuid::Uuid::new_v4().to_string(),"tools":["EXEC"],"status":"COMPLETED","started":now()}]});
  let mut file=fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&p).unwrap();
  file.write_all(data.to_string().as_bytes()).unwrap();drop(file);
  let mut c=db();assert_eq!(import_legacy(&mut c,&p).unwrap(),1);assert_eq!(import_legacy(&mut c,&p).unwrap(),0);
  assert!(jobs(&c,20).unwrap().is_empty());fs::remove_file(p).unwrap();
 }
 #[test]fn restore_only_imports_valid_metadata(){
  let p=std::env::temp_dir().join(format!("agent-v-restore-{}.sqlite3",uuid::Uuid::new_v4()));
  fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&p).unwrap();
  {let source=Connection::open(&p).unwrap();source.execute_batch(SCHEMA).unwrap();
   source.execute("INSERT INTO observations(at,plan,delivered) VALUES(?1,'RAM',1),(?1,'EXEC',1)",[now()]).unwrap();
   source.execute("INSERT INTO policy VALUES('CPU',0)",[]).unwrap();}
  let mut c=db();assert_eq!(restore_history(&mut c,&p).unwrap(),1);assert_eq!(restore_history(&mut c,&p).unwrap(),0);
  assert!(allowed(&c,&[Intent::Cpu]).unwrap());assert!(jobs(&c,20).unwrap().is_empty());fs::remove_file(p).unwrap();
 }
 #[test]fn plan_chain_is_atomic_and_ordered(){
  let mut c=db();
  assert!(plan_chain(&mut c,"check CPU and run shell").is_err());
  assert!(jobs(&c,20).unwrap().is_empty());
  let ids=plan_chain(&mut c,"check cpu and ram").unwrap();
  assert_eq!(ids.len(),2);
  let first=claim(&mut c,now()).unwrap().unwrap();assert_eq!(first.id,ids[0]);assert!(claim(&mut c,now()).unwrap().is_none());
  complete(&c,&first,true,"ok",false).unwrap();assert_eq!(claim(&mut c,now()).unwrap().unwrap().id,ids[1]);
 }
 #[test]fn paused_schedule_does_not_enqueue(){
  let mut c=db();let id=add_schedule(&mut c,"CPU",60,5,2).unwrap();
  schedule_pause(&mut c,&id,true).unwrap();tick_schedules(&mut c,now()+3600).unwrap();
  assert!(jobs(&c,20).unwrap().is_empty());assert!(schedules(&c).unwrap()[0].paused);
  schedule_pause(&mut c,&id,false).unwrap();tick_schedules(&mut c,now()).unwrap();assert!(jobs(&c,20).unwrap().is_empty());
  tick_schedules(&mut c,now()+61).unwrap();assert_eq!(jobs(&c,20).unwrap().len(),1);
 }
 #[test]fn backup_names_are_bounded(){
  assert!(backup_name(&format!("backup-{}.sqlite3",uuid::Uuid::new_v4())));
  assert!(!backup_name("../backup.sqlite3"));assert!(!backup_name("backup-other.sqlite3"));
 }
 #[test]fn unicode_conversation_search(){
  let c=db();c.execute("INSERT INTO conversation(at,request,reply,plan) VALUES(?1,'KIỂM TRA NHIỆT ĐỘ','ok','TEMP')",[now()]).unwrap();
  assert!(conversation(&c,"kiểm tra nhiệt độ").unwrap().contains("TEMP"));
  assert!(conversation(&c,"NHIỆT ĐỘ").unwrap().contains("TEMP"));
  assert_eq!(conversation(&c,"pin").unwrap(),"[]");
 }
 #[test]fn recovery_lease_attempt_limit(){
  let mut c=db();
  let a=enqueue(&mut c,"CPU",0,5,2).unwrap();
  let first=claim(&mut c,now()).unwrap().unwrap();
  assert_eq!(first.id,a);
  c.execute("UPDATE jobs SET updated=?1 WHERE id=?2",params![now()-61,a]).unwrap();
  let second=claim(&mut c,now()).unwrap().unwrap();
  assert_eq!(second.attempts,2);
  c.execute("UPDATE jobs SET updated=?1 WHERE id=?2",params![now()-61,a]).unwrap();
  assert!(claim(&mut c,now()).unwrap().is_none());
  assert_eq!(jobs(&c,20).unwrap()[0].state,"FAILED");
 }
 #[test]fn cancel_chain_immediately(){
  let mut c=db();let ids=plan_chain(&mut c,"check cpu, ram and battery").unwrap();
  cancel(&c,&ids[0]).unwrap();
  assert!(jobs(&c,20).unwrap().iter().all(|j|j.state=="CANCELLED"));
 }
 #[test]fn conversation_pages_do_not_overlap(){
  let c=db();
  for _ in 0..25{c.execute("INSERT INTO conversation(at,request,reply,plan) VALUES(?1,'cpu','ok','CPU')",[now()]).unwrap();}
  let a:serde_json::Value=serde_json::from_str(&conversation(&c,"cpu").unwrap()).unwrap();
  let before=a[19]["id"].as_i64().unwrap();
  let b:serde_json::Value=serde_json::from_str(&conversation_page(&c,"cpu",before).unwrap()).unwrap();
  assert_eq!(a.as_array().unwrap().len(),20);
  assert_eq!(b.as_array().unwrap().len(),5);
  assert!(b.as_array().unwrap().iter().all(|r|r["id"].as_i64().unwrap()<before));
 }
 #[test]fn schedule_does_not_duplicate_pending_jobs(){
  let mut c=db();let id=add_schedule(&mut c,"RAM",60,5,2).unwrap();let t=now()+61;
  tick_schedules(&mut c,t).unwrap();tick_schedules(&mut c,t+61).unwrap();
  assert_eq!(jobs(&c,20).unwrap().len(),1);
  schedule_pause(&mut c,&id,true).unwrap();
  edit_schedule(&mut c,&id,"CPU",120,8,3).unwrap();
  let schedules=schedules(&c).unwrap();assert!(schedules[0].paused);assert_eq!(schedules[0].plan,"CPU");assert_eq!(schedules[0].priority,8);
  assert!(edit_schedule(&mut c,&id,"EXEC",120,8,3).is_err());
 }
 #[test]fn pending_job_edit_and_detail(){
  let mut c=db();let id=enqueue(&mut c,"CPU",0,5,2).unwrap();
  edit_pending(&mut c,&id,360,9).unwrap();
  assert!(claim(&mut c,now()).unwrap().is_none());
  let detail:serde_json::Value=serde_json::from_str(&job_detail(&c,&id).unwrap()).unwrap();
  assert_eq!(detail["priority"],9);assert_eq!(detail["state"],"QUEUED");
  cancel(&c,&id).unwrap();assert!(edit_pending(&mut c,&id,0,5).is_err());
 }
 #[test]fn delayed_jobs_not_claimed(){
  let mut c=db();enqueue(&mut c,"TEMP",100,1,1).unwrap();assert!(claim(&mut c,now()).unwrap().is_none());
 }
}
