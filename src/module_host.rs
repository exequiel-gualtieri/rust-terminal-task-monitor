//! Owns the optional module lifecycle. No network or child process until requested.
use crate::module_download::{download, sha256_file};
use crate::settings::{ModuleKind, Settings};
use crate::tui::{ModuleStatus, ModuleView};
use std::{fs, io::{Read, BufReader}, path::{Path, PathBuf}, process::{Child, Command, Stdio}, sync::{Arc, Mutex}, thread, time::{Duration, Instant}};
use std::os::windows::{fs::{MetadataExt,OpenOptionsExt},process::CommandExt};
const REPARSE: u32=0x400;
const SHARE_READ: u32=1;
const NO_WINDOW: u32=0x0800_0000;
const POLL: Duration=Duration::from_millis(250);
const MAX_LINE: usize=128;
fn pin(kind:ModuleKind)->Option<&'static str>{
    let p=match kind {ModuleKind::Disk=>option_env!("TASKMON_DISK_SHA256"),ModuleKind::Network=>option_env!("TASKMON_NETWORK_SHA256")};
    p.filter(|p|p.len()==64&&p.bytes().all(|c|c.is_ascii_hexdigit()))
}
fn asset(kind:ModuleKind)->String{format!("taskmon-module-{}-v{}-windows-x64.exe",kind.id(),env!("CARGO_PKG_VERSION"))}
fn url(kind:ModuleKind)->String{
    #[cfg(feature="module-preview")] {format!("http://127.0.0.1:4399/{}",asset(kind))}
    #[cfg(not(feature="module-preview"))] {format!("https://github.com/exequiel-gualtieri/rust-terminal-task-monitor/releases/download/v{}/{}",env!("CARGO_PKG_VERSION"),asset(kind))}
}
fn ordinary_dir(path:&Path)->bool{fs::symlink_metadata(path).is_ok_and(|m|m.is_dir()&&m.file_attributes()&REPARSE==0)}
fn ordinary_file(path:&Path)->bool{fs::symlink_metadata(path).is_ok_and(|m|m.is_file()&&m.file_attributes()&REPARSE==0)}
fn verified(path:&Path,expected:&str)->bool{path.parent().is_some_and(ordinary_dir)&&ordinary_file(path)&&sha256_file(path).is_ok_and(|h|h.eq_ignore_ascii_case(expected))}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Reading { Waiting, Sample(Option<(u64,u64)>,Instant), Bad, Ended }
fn parse(kind:ModuleKind,line:&str)->Result<Option<(u64,u64)>,()>{
    let mut parts=line.split_ascii_whitespace();if parts.next()!=Some(kind.id()){return Err(())}
    let first=parts.next().ok_or(())?;
    if first=="unavailable"&&parts.next().is_none(){return Ok(None)}
    let a=first.parse::<u64>().map_err(|_|())?;let b=parts.next().ok_or(())?.parse::<u64>().map_err(|_|())?;
    if parts.next().is_some(){return Err(())} Ok(Some((a,b)))
}
fn write_reading(slot:&Mutex<Reading>,v:Reading){if let Ok(mut r)=slot.lock(){*r=v;}}
fn reader(kind:ModuleKind,mut input:impl Read,slot:Arc<Mutex<Reading>>){
    let mut buf=[0u8;MAX_LINE];let mut line=Vec::with_capacity(MAX_LINE);let mut hello=false;
    loop{ match input.read(&mut buf){Ok(0)|Err(_)=>{write_reading(&slot,Reading::Ended);return},Ok(n)=>{
        for &b in &buf[..n]{ if b==b'\n'{
            let Ok(s)=std::str::from_utf8(&line) else {write_reading(&slot,Reading::Bad);return};
            if !hello {if s.trim_end_matches('\r')!=format!("TASKMON/1 {}",kind.id()){write_reading(&slot,Reading::Bad);return}hello=true;}
            else {match parse(kind,s){Ok(v)=>write_reading(&slot,Reading::Sample(v,Instant::now())),Err(_)=>{write_reading(&slot,Reading::Bad);return}}}
            line.clear();
        }else{if line.len()>=MAX_LINE{write_reading(&slot,Reading::Bad);return}line.push(b)}}
    }}}
}
struct Running{child:Child,reading:Arc<Mutex<Reading>>,started:Instant}
impl Drop for Running{fn drop(&mut self){let _=self.child.kill();let _=self.child.wait();}}
struct Slot{kind:ModuleKind,path:PathBuf,expected:Option<&'static str>,installed:bool,state:ModuleView,download:Option<Arc<Mutex<ModuleStatus>>>,running:Option<Running>}
impl Slot{
    fn new(kind:ModuleKind,dir:&Path)->Self{
        let path=dir.join(asset(kind));let expected=if path.is_absolute(){pin(kind)}else{None};
        let state=if let Some(h)=expected {
            match fs::symlink_metadata(&path){Ok(_)=>if verified(&path,h){ModuleStatus::Installed}else{ModuleStatus::Invalid},Err(e) if e.kind()==std::io::ErrorKind::NotFound=>if dir.exists()&&!ordinary_dir(dir){ModuleStatus::Invalid}else{ModuleStatus::Available},Err(_)=>ModuleStatus::Invalid}
        }else{ModuleStatus::NotReady};
        Self{kind,path,expected,installed:state==ModuleStatus::Installed,state:ModuleView::new(state),download:None,running:None}
    }
    fn status(&mut self,state:ModuleStatus){self.state=ModuleView::new(state)}
    fn download(&mut self){
        let Some(expected)=self.expected else{return};let Some(dir)=self.path.parent()else{return};
        if !dir.exists()&&fs::create_dir(dir).is_err(){self.status(ModuleStatus::Failed);return}
        if !ordinary_dir(dir)||self.path.exists(){self.status(ModuleStatus::Invalid);return}
        let progress=Arc::new(Mutex::new(ModuleStatus::Downloading{received:0,total:None}));let writer=progress.clone();let path=self.path.clone();let u=url(self.kind);
        self.download=Some(progress);self.status(ModuleStatus::Downloading{received:0,total:None});
        let result=thread::Builder::new().name("module-download".into()).spawn(move||{
            let outcome=download(&u,&path,expected,|received,total|{if let Ok(mut s)=writer.lock(){*s=if total.is_some_and(|t|t>0&&received>=t){ModuleStatus::Installing}else{ModuleStatus::Downloading{received,total}}}});
            let final_status=if outcome.is_ok(){ModuleStatus::Installed}else if path.exists(){ModuleStatus::Invalid}else{ModuleStatus::Failed};
            if let Ok(mut s)=writer.lock(){*s=final_status;}
        });
        if result.is_err(){self.download=None;self.status(ModuleStatus::Failed)}
    }
    fn start(&mut self)->bool{
        let Some(expected)=self.expected else{return false};
        if !ordinary_file(&self.path){self.installed=false;self.status(ModuleStatus::Invalid);return false}
        // Deny mutation/deletion while rechecking and launching; executable path is fixed under the owned modules directory.
        let Ok(_guard)=fs::OpenOptions::new().read(true).share_mode(SHARE_READ).open(&self.path) else{self.status(ModuleStatus::Failed);return false};
        if !verified(&self.path,expected){self.installed=false;self.status(ModuleStatus::Invalid);return false}
        let mut command=Command::new(&self.path);
        command.current_dir(self.path.parent().unwrap()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).env_clear().creation_flags(NO_WINDOW);
        // PDH needs the Windows system directories to locate its counter providers. Do not inherit credentials, PATH or other application variables.
        for name in ["SystemRoot","WINDIR"] { if let Some(value)=std::env::var_os(name){command.env(name,value);} }
        let spawn=command.spawn();
        let Ok(mut child)=spawn else{self.status(ModuleStatus::Failed);return false};
        let Some(pipe)=child.stdout.take() else{let _=child.kill();let _=child.wait();self.status(ModuleStatus::Failed);return false};
        let reading=Arc::new(Mutex::new(Reading::Waiting));let dst=reading.clone();let kind=self.kind;
        if thread::Builder::new().name("module-output".into()).spawn(move||reader(kind,BufReader::new(pipe),dst)).is_err(){let _=child.kill();let _=child.wait();self.status(ModuleStatus::Failed);return false}
        self.running=Some(Running{child,reading,started:Instant::now()});self.status(ModuleStatus::Active);true
    }
    fn stop(&mut self){self.running=None;self.status(ModuleStatus::Installed)}
    fn request(&mut self)->Option<bool>{
        if self.download.is_some(){return None}
        if self.running.is_some(){self.stop();return Some(false)}
        if self.installed{return Some(self.start())}
        if matches!(self.state.status,ModuleStatus::Available|ModuleStatus::Failed){self.download();}
        None
    }
    fn poll(&mut self,now:Instant)->bool{
        if let Some(job)=self.download.as_ref(){
            let next=job.try_lock().ok().map(|s|*s);
            if let Some(next)=next { if matches!(next,ModuleStatus::Installed|ModuleStatus::Failed|ModuleStatus::Invalid){self.installed=next==ModuleStatus::Installed;self.download=None;}self.status(next); }
        }
        let Some(run)=self.running.as_mut()else{return false};
        let reading=run.reading.try_lock().ok().map(|r|*r);
        let ended=run.child.try_wait().is_ok_and(|s|s.is_some())||matches!(reading,Some(Reading::Bad|Reading::Ended))||matches!(reading,Some(Reading::Waiting))&&now.saturating_duration_since(run.started)>Duration::from_secs(8);
        if ended {self.running=None;self.status(ModuleStatus::Failed);return true}
        self.state.rate=match reading{Some(Reading::Sample(v,t)) if now.saturating_duration_since(t)<=Duration::from_secs(3)=>v,Some(_)=>None,None=>self.state.rate};false
    }
}
pub struct Host { slots:[Slot;2],next_poll:Instant }
impl Host {
    pub fn new(settings:&Settings)->Self{
        let dir=std::env::current_exe().ok().and_then(|p|p.parent().map(|p|p.join("modules"))).unwrap_or_else(||PathBuf::from("invalid-module-root"));
        let mut slots=ModuleKind::ALL.map(|kind|Slot::new(kind,&dir));
        for slot in &mut slots{if slot.installed&&settings.module_active(slot.kind){slot.start();}}
        Self{slots,next_poll:Instant::now()}
    }
    pub fn views(&self)->[ModuleView;2]{[self.slots[0].state,self.slots[1].state]}
    pub fn active(&self,kind:ModuleKind)->bool{self.slots[kind.index()].running.is_some()}
    pub fn request(&mut self,kind:ModuleKind)->Option<bool>{self.slots[kind.index()].request()}
    pub fn poll(&mut self,now:Instant)->[bool;2]{if now<self.next_poll{return [false;2]}self.next_poll=now+POLL;[self.slots[0].poll(now),self.slots[1].poll(now)]}
}
#[cfg(test)] mod tests{use super::*;
#[test] fn strict_protocol(){assert_eq!(parse(ModuleKind::Disk,"disk 12 34"),Ok(Some((12,34))));assert_eq!(parse(ModuleKind::Network,"network unavailable"),Ok(None));assert!(parse(ModuleKind::Disk,"network 1 2").is_err());assert!(parse(ModuleKind::Disk,"disk 1 2 extra").is_err());assert!(parse(ModuleKind::Disk,"disk -1 2").is_err());}
#[test] fn child_output_bounded(){let s=Arc::new(Mutex::new(Reading::Waiting));reader(ModuleKind::Disk,&b"wrong\ndisk 1 2\n"[..],s.clone());assert_eq!(*s.lock().unwrap(),Reading::Bad);let data=vec![b'x';MAX_LINE+1];reader(ModuleKind::Disk,&data[..],s.clone());assert_eq!(*s.lock().unwrap(),Reading::Bad);}
}
