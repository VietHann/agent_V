//! Bounded local health-task journal. Stores IDs, tool names and delivery status only.
use serde::{Deserialize,Serialize};
use std::{fs,io::Write,os::unix::fs::{DirBuilderExt,OpenOptionsExt,PermissionsExt},path::{Path,PathBuf},time::{SystemTime,UNIX_EPOCH}};
const LIMIT:usize=64;
#[derive(Debug,Clone,Serialize,Deserialize)]
struct Record { id:String, tools:Vec<String>, status:String, started:u64, finished:Option<u64> }
#[derive(Default,Serialize,Deserialize)]
struct State { records:Vec<Record> }
pub struct Journal { path:PathBuf,state:State }
fn now()->u64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()}
fn path()->Result<PathBuf,&'static str>{
    let home=std::env::var_os("HOME").ok_or("Thiếu HOME")?;
    let dir=Path::new(&home).join(".local/state/agent-v");
    fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).map_err(|_|"Không tạo được thư mục lịch sử")?;
    let m=fs::symlink_metadata(&dir).map_err(|_|"Không đọc được thư mục lịch sử")?;
    if !m.is_dir()||m.permissions().mode()&0o077!=0{return Err("Thư mục lịch sử cần quyền 0700");}
    Ok(dir.join("tasks.json"))
}
fn read(path:&Path)->Result<State,&'static str>{
    let m=match fs::symlink_metadata(path){
        Ok(m)=>m,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(State::default()),
        Err(_)=>return Err("Không đọc được lịch sử"),
    };
    if !m.is_file()||m.len()>65536||m.permissions().mode()&0o077!=0{return Err("File lịch sử không an toàn");}
    let mut s:State=serde_json::from_str(&fs::read_to_string(path).map_err(|_|"Không đọc được lịch sử")?).map_err(|_|"Lịch sử không hợp lệ")?;
    if s.records.len()>LIMIT {s.records.drain(..s.records.len()-LIMIT);}
    Ok(s)
}
impl Journal{
    pub fn open()->Result<Self,&'static str>{
        let path=path()?;let mut state=read(&path)?;
        for r in &mut state.records {if r.status=="RUNNING"{r.status="INTERRUPTED".into();r.finished=Some(now());}}
        let j=Self{path,state};j.save()?;Ok(j)
    }
    fn save(&self)->Result<(),&'static str>{
        let tmp=self.path.with_extension(format!("{}.tmp",uuid::Uuid::new_v4()));
        let result=(||{
            let bytes=serde_json::to_vec(&self.state).map_err(|_|"Không mã hóa được lịch sử")?;
            let mut f=fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).map_err(|_|"Không tạo được lịch sử")?;
            f.write_all(&bytes).and_then(|_|f.sync_all()).map_err(|_|"Không ghi được lịch sử")?;
            fs::rename(&tmp,&self.path).map_err(|_|"Không cập nhật được lịch sử")
        })();
        if result.is_err(){let _=fs::remove_file(tmp);}result
    }
    pub fn start(&mut self,tools:&[crate::intent::Intent])->String{
        let id=uuid::Uuid::new_v4().to_string();
        self.state.records.push(Record{id:id.clone(),tools:tools.iter().map(|i|crate::engine::name(*i).into()).collect(),status:"RUNNING".into(),started:now(),finished:None});
        if self.state.records.len()>LIMIT{self.state.records.remove(0);}
        if self.save().is_err(){eprintln!("Không lưu được trạng thái tác vụ.");}
        id
    }
    pub fn finish(&mut self,id:&str,delivered:bool){
        if let Some(r)=self.state.records.iter_mut().find(|r|r.id==id){
            r.status=if delivered{"COMPLETED"}else{"DELIVERY_FAILED"}.into();r.finished=Some(now());
            if self.save().is_err(){eprintln!("Không lưu được kết quả tác vụ.");}
        }
    }
}
pub fn list()->Result<String,&'static str>{
    let s=read(&path()?)?;
    if s.records.is_empty(){return Ok("Chưa có tác vụ giám sát.".into());}
    Ok(s.records.iter().rev().take(20).map(|r|format!("{} | {} | {} | {}",r.id.chars().take(8).collect::<String>(),r.tools.join(","),r.status,r.started)).collect::<Vec<_>>().join("\n"))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn bounded_journal(){
        let dir=std::env::temp_dir().join(format!("agent-v-test-{}",uuid::Uuid::new_v4()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let p=dir.join("tasks.json");
        let mut j=Journal{path:p.clone(),state:State::default()};
        for _ in 0..70 {let id=j.start(&[crate::intent::Intent::Cpu]);j.finish(&id,true);}
        let s=read(&p).unwrap();assert_eq!(s.records.len(),LIMIT);assert_eq!(s.records.last().unwrap().status,"COMPLETED");
        fs::remove_dir_all(dir).unwrap();
    }
}
