//! Bridge 2.0 GPT sender: bounded worker, 8s prepress rescan recovery (3.9.6).
use serde::Deserialize;
use serde_json::json;
use std::{io::{self,Read},path::PathBuf,time::{Duration,Instant}};
const STEP:Duration=Duration::from_millis(500);
#[derive(Clone,Deserialize,PartialEq)]
struct Row{role:String,text:String}
#[derive(Deserialize)]
struct Request{send:String,before:Vec<Row>}
#[derive(Clone,Deserialize)]
struct ScanData{session:String,busy:bool,editors:usize,sends:usize,rows:Vec<Row>,draft:Option<String>}
struct Snapshot<H>{handle:H,data:ScanData}
trait AxBackend{type Handle;fn scan(&mut self)->Result<Snapshot<Self::Handle>,i32>;fn same_window(&self,a:&Self::Handle,b:&Self::Handle)->bool;fn current_window(&self,a:&Self::Handle)->bool;fn set_value(&mut self,a:&Self::Handle,body:&str)->bool;fn press(&mut self,a:&Self::Handle)->bool;fn wait(&mut self,d:Duration){std::thread::sleep(d);}}
fn strip(s:&str)->&str{s.trim()}
fn echo_count(rows:&[Row],m:&str)->usize{rows.iter().filter(|r|r.role=="user"&&strip(&r.text)==strip(m)).count()}
fn unique_tail(before:&[Row],obs:&[Row],m:&str)->bool{let old:Vec<&str>=before.iter().filter(|r|r.role=="user").map(|r|r.text.as_str()).collect();let new:Vec<&str>=obs.iter().filter(|r|r.role=="user").map(|r|r.text.as_str()).collect();match new.split_last(){Some((last,retained))=>*last==m&&!retained.is_empty()&&old.ends_with(retained)&&old.windows(retained.len()).filter(|w|*w==retained).count()==1,_=>false}}
fn postwrite(reason:&str)->i32{println!("{}",json!({"postwrite_check":reason}));16}
struct Sender<B>{backend:B,pause:PathBuf}
impl<B:AxBackend> Sender<B>{
 fn send_message(&mut self,message:&str,before:&[Row])->Result<bool,i32>{let total_deadline=Instant::now()+Duration::from_secs(22);
  if strip(message).is_empty()||before.is_empty(){return Err(31);}
  if !self.pause.is_file(){return Err(17);}
  let initial=self.backend.scan()?;let s=&initial.data;
  if s.session.is_empty(){return Err(32);}
  if s.busy{return Err(12);}
  if s.editors!=1{return Err(30);}
  let draft=s.draft.as_deref().ok_or(33)?;
  if !strip(draft).is_empty(){return Err(34);}
  if !s.rows.ends_with(before)||!self.backend.current_window(&initial.handle){return Err(32);}
  let before_echoes=echo_count(&s.rows,message);
  if !self.pause.is_file(){return Err(17);}
  if Instant::now()>=total_deadline{return Err(postwrite("prepress_timeout"));}let deadline=std::cmp::min(Instant::now()+Duration::from_secs(8),total_deadline);if !self.backend.set_value(&initial.handle,message){return Err(postwrite("input_failed"));}
  // 8s prepress recovery: rescan same window/session/draft, press once.
  let mut press_handle=None;
  loop{
   self.backend.wait(STEP);
   if !self.pause.is_file(){return Err(postwrite("pause_lost"));}
   match self.backend.scan(){
    Ok(next)=>{
     let n=&next.data;
     if self.backend.same_window(&initial.handle,&next.handle)&&n.session==s.session&&!n.busy&&n.editors==1&&n.sends==1&&n.draft.as_deref()==Some(message)&&n.rows.iter().filter(|r|r.role=="user").map(|r|&r.text).eq(s.rows.iter().filter(|r|r.role=="user").map(|r|&r.text))&&self.backend.current_window(&next.handle){
      press_handle=Some(next);break;
     }
     if n.draft.as_deref().is_some_and(|d|d!=message)&&self.backend.same_window(&initial.handle,&next.handle){return Err(postwrite("readback_mismatch"));}
    }
    Err(_)=>{}
   }
   if Instant::now()>=deadline{return Err(postwrite("prepress_timeout"));}
  }
  let next=press_handle.unwrap();if Instant::now()>=deadline{return Err(postwrite("prepress_timeout"));}if !self.pause.is_file(){return Err(postwrite("pause_lost"));}
  let _pressed=self.backend.press(&next.handle);
  let deadline=std::cmp::min(Instant::now()+Duration::from_secs(10),total_deadline);
  loop{
   if Instant::now()>=deadline{break;}
   self.backend.wait(STEP);
   if let Ok(obs)=self.backend.scan(){
    if self.backend.same_window(&initial.handle,&obs.handle)&&obs.data.session==s.session&&unique_tail(&s.rows,&obs.data.rows,message){return Ok(true);}
   }
  }
  Err(postwrite("echo_missing"))
 }
}
#[cfg(target_os="macos")]
mod mac{
 use super::*;use std::{ffi::c_void,ptr,slice};
 #[link(name="bridge_ax_scan",kind="static")]#[link(name="Cocoa",kind="framework")]#[link(name="ApplicationServices",kind="framework")]#[link(name="CoreFoundation",kind="framework")]extern "C"{
  fn bridge_ax_scan(status:*mut i32)->*mut c_void;
  fn bridge_ax_snapshot_json(handle:*mut c_void,length:*mut usize)->*const u8;
  fn bridge_ax_snapshot_element(handle:*mut c_void,which:i32)->*mut c_void;
  fn bridge_ax_same_window(a:*mut c_void,b:*mut c_void)->i32;
  fn bridge_ax_current_window(h:*mut c_void)->i32;
  fn bridge_ax_release(h:*mut c_void);
  fn CFStringCreateWithBytes(a:*const c_void,bytes:*const u8,len:isize,enc:u32,ext:u8)->*const c_void;
  fn CFRelease(v:*const c_void);
  fn AXUIElementSetAttributeValue(e:*mut c_void,attr:*const c_void,val:*const c_void)->i32;
  fn AXUIElementPerformAction(e:*mut c_void,action:*const c_void)->i32;
 }
 pub struct Handle(*mut c_void);
 impl Drop for Handle{fn drop(&mut self){unsafe{bridge_ax_release(self.0)}}}
 struct Cf(*const c_void);
 impl Cf{fn new(s:&str)->Option<Self>{let p=unsafe{CFStringCreateWithBytes(ptr::null(),s.as_ptr(),s.len() as isize,0x08000100,0)};if p.is_null(){None}else{Some(Self(p))}}}
 impl Drop for Cf{fn drop(&mut self){unsafe{CFRelease(self.0)}}}
 pub struct NativeAx;
 impl AxBackend for NativeAx{
  type Handle=Handle;
  fn scan(&mut self)->Result<Snapshot<Handle>,i32>{let mut st=13;let p=unsafe{bridge_ax_scan(&mut st)};if p.is_null(){return Err(st);}let mut len=0;let bytes=unsafe{bridge_ax_snapshot_json(p,&mut len)};if bytes.is_null()||len>4_194_304{unsafe{bridge_ax_release(p)};return Err(13);}let data=match serde_json::from_slice(unsafe{slice::from_raw_parts(bytes,len)}){Ok(d)=>d,Err(_)=>{unsafe{bridge_ax_release(p)};return Err(13);}};Ok(Snapshot{handle:Handle(p),data})}
  fn same_window(&self,a:&Handle,b:&Handle)->bool{unsafe{bridge_ax_same_window(a.0,b.0)!=0}}
  fn current_window(&self,a:&Handle)->bool{unsafe{bridge_ax_current_window(a.0)!=0}}
  fn set_value(&mut self,a:&Handle,body:&str)->bool{let (Some(k),Some(v))=(Cf::new("AXValue"),Cf::new(body)) else{return false};let e=unsafe{bridge_ax_snapshot_element(a.0,0)};!e.is_null()&&unsafe{AXUIElementSetAttributeValue(e,k.0,v.0)==0}}
  fn press(&mut self,a:&Handle)->bool{let Some(act)=Cf::new("AXPress") else{return false};let b=unsafe{bridge_ax_snapshot_element(a.0,1)};!b.is_null()&&unsafe{AXUIElementPerformAction(b,act.0)==0}}
 }
}
fn main(){
 let pause=PathBuf::from(std::env::var_os("PM_PAUSE_FILE").unwrap_or_default());
 let mut raw=Vec::new();if io::stdin().take(4_194_305).read_to_end(&mut raw).is_err(){std::process::exit(17);}
 let req:Request=match serde_json::from_slice(&raw){Ok(r)=>r,Err(_)=>std::process::exit(17)};
 #[cfg(target_os="macos")]
 {let mut s=Sender{backend:mac::NativeAx,pause};match s.send_message(&req.send,&req.before){Ok(_)=>println!("{}",json!({"sent":true,"echo_confirmed":true,"ledger_fresh_echo":true,"ledger_echo_proof":"unique_user_tail"})),Err(c)=>std::process::exit(c)}}
 #[cfg(not(target_os="macos"))]
 {let _=(req,pause);std::process::exit(17);}
}
#[cfg(test)]
mod tests{
 use super::*;use std::collections::VecDeque;
 struct Fake{scans:VecDeque<Result<ScanData,i32>>,sets:usize,presses:usize}
 fn data(draft:Option<&str>,rows:Vec<Row>)->ScanData{ScanData{session:"s".into(),busy:false,editors:1,sends:1,rows,draft:draft.map(|x|x.into())}}
 fn row(t:&str)->Row{Row{role:"user".into(),text:t.into()}}
 impl AxBackend for Fake{type Handle=();fn scan(&mut self)->Result<Snapshot<()>,i32>{self.scans.pop_front().unwrap_or(Err(12)).map(|d|Snapshot{handle:(),data:d})}fn same_window(&self,_a:&(),_b:&())->bool{true}fn current_window(&self,_a:&())->bool{true}fn set_value(&mut self,_a:&(),_b:&str)->bool{self.sets+=1;true}fn press(&mut self,_a:&())->bool{self.presses+=1;true}fn wait(&mut self,_d:Duration){}}
 #[test] fn g01_recovery_press_once(){
  let before=vec![row("hi")];
  let mut f=Fake{scans:VecDeque::from(vec![Ok(data(Some(""),before.clone())),Err(12),Ok(data(Some("msg"),before.clone())),Ok(data(Some(""),vec![row("hi"),row("msg")]))]),sets:0,presses:0};
  let pause=std::env::temp_dir().join("bridge-test-pause");std::fs::write(&pause,"").unwrap();
  let mut s=Sender{backend:f,pause};assert!(s.send_message("msg",&before).unwrap());assert_eq!(s.backend.sets,1);assert_eq!(s.backend.presses,1);
 }
 #[test] fn g02_existing_draft_rejected(){
  let before=vec![row("hi")];
  let f=Fake{scans:VecDeque::from(vec![Ok(data(Some("msg"),before.clone()))]),sets:0,presses:0};
  let pause=std::env::temp_dir().join("bridge-test-pause");std::fs::write(&pause,"").unwrap();
  let mut s=Sender{backend:f,pause};assert_eq!(s.send_message("msg",&before),Err(34));assert_eq!(s.backend.sets,0);
 }
}
