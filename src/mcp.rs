//! Explicit local MCP metadata discovery, never tool execution.
use reqwest::{Client,Response,header::{ACCEPT,HeaderValue},redirect::Policy};
use rusqlite::{params,Connection,OptionalExtension};
use serde_json::{json,Value};
use std::time::{Duration,Instant,SystemTime,UNIX_EPOCH};
type Result<T>=std::result::Result<T,Box<dyn std::error::Error>>;
const VERSION:&str="2025-11-25";
fn init(db:&Connection)->Result<()>{
 db.execute_batch("CREATE TABLE IF NOT EXISTS mcp_local(id INTEGER PRIMARY KEY CHECK(id=1),port INTEGER NOT NULL CHECK(port BETWEEN 1 AND 65535),enabled INTEGER NOT NULL CHECK(enabled IN (0,1))); CREATE TABLE IF NOT EXISTS mcp_visibility(name TEXT PRIMARY KEY,visible INTEGER NOT NULL CHECK(visible IN (0,1))); CREATE TABLE IF NOT EXISTS mcp_last_probe(id INTEGER PRIMARY KEY CHECK(id=1),port INTEGER NOT NULL,at INTEGER NOT NULL,success INTEGER NOT NULL,elapsed_ms INTEGER NOT NULL);")?;Ok(())
}
fn valid_name(s:&str)->bool{!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'_'|b'-'|b'.'))}
fn display(s:&str)->String{s.chars().filter(|c|!c.is_control()).take(120).collect()}
fn endpoint(port:u16)->String{format!("http://127.0.0.1:{port}/mcp")}
fn configured(db:&Connection)->Result<Option<(u16,bool)>>{
 Ok(db.query_row("SELECT port,enabled FROM mcp_local WHERE id=1",[],|r|Ok((r.get::<_,u16>(0)?,r.get::<_,i64>(1)?==1))).optional()?)
}
fn config_json(db:&Connection)->Result<String>{
 let config=configured(db)?;
 let last=db.query_row("SELECT port,at,success,elapsed_ms FROM mcp_last_probe WHERE id=1",[],|r|Ok(json!({"port":r.get::<_,u16>(0)?,"at":r.get::<_,i64>(1)?,"success":r.get::<_,i64>(2)?==1,"elapsed_ms":r.get::<_,i64>(3)?}))).optional()?;
 Ok(json!({"port":config.map(|c|c.0),"enabled":config.is_some_and(|c|c.1),"last_probe":last,"execution_allowed":false}).to_string())
}
fn response_result(v:Value,id:u64)->Result<Value>{
 if v["jsonrpc"]!="2.0"||v["id"].as_u64()!=Some(id)||v.get("error").is_some(){return Err("MCP trả phản hồi không hợp lệ hoặc báo lỗi".into());}
 Ok(v.get("result").ok_or("MCP thiếu result")?.clone())
}
async fn read_response(mut response:Response,id:u64)->Result<Value>{
 if !response.status().is_success(){return Err("MCP HTTP thất bại".into());}
 let sse=response.headers().get("content-type").and_then(|v|v.to_str().ok()).is_some_and(|v|v.starts_with("text/event-stream"));
 let mut bytes=Vec::new();
 while let Some(chunk)=response.chunk().await?{
  if bytes.len()+chunk.len()>262144{return Err("MCP response quá lớn".into());}
  bytes.extend_from_slice(&chunk);
  if sse{
   if let Ok(text)=std::str::from_utf8(&bytes){
    for event in text.replace("\r\n","\n").split("\n\n"){
     let data=event.lines().filter_map(|l|l.strip_prefix("data:")).map(str::trim_start).collect::<Vec<_>>().join("\n");
     if let Ok(v)=serde_json::from_str::<Value>(&data){if v["id"].as_u64()==Some(id){return response_result(v,id);}}
    }
   }
  }
 }
 if sse{return Err("MCP stream thiếu phản hồi".into());}
 response_result(serde_json::from_slice(&bytes)?,id)
}
struct Session{http:Client,url:String,version:String,session:Option<HeaderValue>}
impl Session{
 fn new(port:u16)->Result<Self>{
  if port==0{return Err("Port không hợp lệ".into());}
  Ok(Self{http:Client::builder().no_proxy().redirect(Policy::none()).timeout(Duration::from_secs(5)).build()?,url:endpoint(port),version:VERSION.into(),session:None})
 }
 fn request(&self,method:&str,body:Value)->reqwest::RequestBuilder{
  let mut r=self.http.post(&self.url).header(ACCEPT,"application/json, text/event-stream").header("MCP-Protocol-Version",&self.version).header("Mcp-Method",method).json(&body);
  if let Some(id)=&self.session{r=r.header("Mcp-Session-Id",id.clone());}
  r
 }
 async fn initialize(&mut self)->Result<Value>{
  let r=self.request("initialize",json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":VERSION,"capabilities":{},"clientInfo":{"name":"Agent V metadata client","version":env!("CARGO_PKG_VERSION")}}})).send().await?;
  self.session=r.headers().get("Mcp-Session-Id").filter(|v|v.as_bytes().len()<=256).cloned();
  let result=read_response(r,1).await?;
  let version=result["protocolVersion"].as_str().ok_or("MCP thiếu protocol version")?;
  if !matches!(version,"2025-11-25"|"2025-06-18"|"2025-03-26"){return Err("MCP protocol chưa hỗ trợ".into());}
  self.version=version.into();
  let notification=self.request("notifications/initialized",json!({"jsonrpc":"2.0","method":"notifications/initialized"})).send().await?;
  if notification.status().as_u16()!=202{return Err("MCP chưa xác nhận initialized".into());}
  Ok(result)
 }
 async fn list(&self,info:&Value)->Result<Vec<String>>{
  if info.pointer("/capabilities/tools").is_none(){return Ok(Vec::new());}
  let mut names=Vec::new();let mut cursor:Option<String>=None;
  for id in 2..=5{
   let params=cursor.as_ref().map_or_else(||json!({}),|c|json!({"cursor":c}));
   let r=self.request("tools/list",json!({"jsonrpc":"2.0","id":id,"method":"tools/list","params":params})).send().await?;
   let page=read_response(r,id).await?;
   let rows=page["tools"].as_array().ok_or("MCP thiếu danh sách tools")?;
   for row in rows{
    if let Some(name)=row["name"].as_str().filter(|n|valid_name(n)){
     if !names.iter().any(|n|n==name){names.push(name.to_owned());}
    }
    if names.len()>128{return Err("MCP vượt giới hạn 128 tool".into());}
   }
   cursor=page.get("nextCursor").and_then(Value::as_str).map(str::to_owned);
   if cursor.is_none(){return Ok(names);}
   if cursor.as_ref().is_some_and(|c|c.len()>1024){return Err("MCP cursor quá lớn".into());}
  }
  Err("MCP vượt giới hạn phân trang".into())
 }
 async fn close(&self){
  if let Some(id)=&self.session{let _=self.http.delete(&self.url).header("MCP-Protocol-Version",&self.version).header("Mcp-Session-Id",id.clone()).timeout(Duration::from_secs(1)).send().await;}
 }
}
async fn probe(db:&Connection,port:u16,visible_only:bool)->Result<String>{
 let mut session=Session::new(port)?;
 let result=async{
  let info=session.initialize().await?;
  let names=session.list(&info).await?;
  let mut tools=Vec::new();
  for name in names{
   let visible=db.query_row("SELECT visible FROM mcp_visibility WHERE name=?1",[&name],|r|r.get::<_,i64>(0)).optional()?.unwrap_or(0)==1;
   if !visible_only||visible{tools.push(json!({"name":name,"visible":visible,"execution_allowed":false}));}
  }
  Ok(json!({"state":"CONNECTED_METADATA","server":display(info.pointer("/serverInfo/name").and_then(Value::as_str).unwrap_or("unknown")),"protocol":session.version,"tools":tools,"execution_allowed":false}).to_string())
 }.await;
 session.close().await;result
}
pub async fn command(args:&[String])->Result<String>{
 let db=crate::store::open()?;init(&db)?;
 match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice(){
  ["--mcp-config",port]=>{
   let port:u16=port.parse()?;if port==0{return Err("Port không hợp lệ".into());}
   let tx=db.unchecked_transaction()?;
   if configured(&tx)?.map(|v|v.0)!=Some(port){tx.execute("DELETE FROM mcp_visibility",[])?;tx.execute("DELETE FROM mcp_last_probe",[])?;}
   tx.execute("INSERT INTO mcp_local VALUES(1,?1,1) ON CONFLICT(id) DO UPDATE SET port=excluded.port,enabled=1",[port])?;
   tx.commit()?;Ok(format!("Đã bật cấu hình MCP metadata: {}",endpoint(port)))
  }
  ["--mcp-config-json"]=>config_json(&db),
  ["--mcp-reset-visibility"]=>{db.execute("DELETE FROM mcp_visibility",[])?;Ok("Đã xóa mọi quyền hiển thị MCP.".into())}
  ["--mcp-disable"]=>{let tx=db.unchecked_transaction()?;tx.execute("UPDATE mcp_local SET enabled=0 WHERE id=1",[])?;tx.execute("DELETE FROM mcp_last_probe",[])?;tx.commit()?;Ok("Đã tắt kết nối MCP".into())}
  ["--mcp-status"]=>Ok(match configured(&db)?{Some((port,on))=>format!("{} | {} | chỉ metadata; không thực thi",endpoint(port),if on{"ENABLED"}else{"DISABLED"}),None=>"Chưa cấu hình MCP".into()}),
  ["--mcp-probe"]|["--mcp-visible"]=>{
   let (port,true)=configured(&db)?.ok_or("Chưa cấu hình MCP")? else{return Err("MCP đang tắt".into());};
   let started=Instant::now();
   let result=match tokio::time::timeout(Duration::from_secs(20),probe(&db,port,args[0]=="--mcp-visible")).await{Ok(v)=>v,Err(_)=>Err("MCP hết thời gian".into())};
   let tx=db.unchecked_transaction()?;
   if configured(&tx)?!=Some((port,true)){return Err("Cấu hình MCP đã thay đổi trong lúc kiểm tra".into());}
   let at=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
   tx.execute("INSERT INTO mcp_last_probe VALUES(1,?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET port=excluded.port,at=excluded.at,success=excluded.success,elapsed_ms=excluded.elapsed_ms",params![port,at,result.is_ok() as i64,started.elapsed().as_millis() as i64])?;
   tx.commit()?;result
  }
  ["--mcp-tool-visible",name,mode] if valid_name(name)&&matches!(*mode,"on"|"off")=>{
   if !configured(&db)?.is_some_and(|(_,on)|on){return Err("MCP chưa bật".into());}
   let count:i64=db.query_row("SELECT count(*) FROM mcp_visibility",[],|r|r.get(0))?;
   if count>=128 && db.query_row("SELECT visible FROM mcp_visibility WHERE name=?1",[name],|r|r.get::<_,i64>(0)).optional()?.is_none(){return Err("Quá giới hạn metadata".into());}
   db.execute("INSERT INTO mcp_visibility VALUES(?1,?2) ON CONFLICT(name) DO UPDATE SET visible=excluded.visible",params![name,(*mode=="on") as i64])?;
   Ok("Đã cập nhật quyền hiển thị; mọi tool vẫn không được thực thi".into())
  }
  _=>Err("Lệnh MCP không hợp lệ".into()),
 }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn strict_metadata(){assert!(valid_name("check_status"));assert!(!valid_name("bad\nname"));assert_eq!(endpoint(49374),"http://127.0.0.1:49374/mcp");assert!(response_result(json!({"jsonrpc":"2.0","id":1,"result":{}}),1).is_ok());assert!(response_result(json!({"jsonrpc":"2.0","id":2,"result":{}}),1).is_err());assert!(response_result(json!({"jsonrpc":"2.0","id":1,"error":{"code":-1}}),1).is_err());}
 #[test]fn config_defaults_off(){let db=Connection::open_in_memory().unwrap();init(&db).unwrap();assert!(configured(&db).unwrap().is_none());}
}
