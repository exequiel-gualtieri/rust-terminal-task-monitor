//! Owns the optional module lifecycle. No network or child process until requested.
use crate::module_download::{download, sha256_file};
use crate::settings::{ModuleKind, Settings};
use crate::tui::{CatalogView, ModuleStatus, ModuleView};
use crate::catalog_refresh;
use std::{fs, io::{Read, BufReader}, path::{Path, PathBuf}, process::{Child, Command, Stdio}, sync::{Arc, Mutex}, thread, time::{Duration, Instant}};
use std::os::windows::{fs::{MetadataExt,OpenOptionsExt},process::CommandExt};
const REPARSE: u32=0x400;
const SHARE_READ: u32=1;
const NO_WINDOW: u32=0x0800_0000;
const POLL: Duration=Duration::from_millis(250);
const MAX_LINE: usize=128;
#[cfg(feature="module-preview")]
fn pin(kind:ModuleKind)->Option<&'static str>{
    let p=match kind {ModuleKind::Disk=>option_env!("TASKMON_DISK_SHA256"),ModuleKind::Network=>option_env!("TASKMON_NETWORK_SHA256")};
    p.filter(|p|p.len()==64&&p.bytes().all(|c|c.is_ascii_hexdigit()))
}
fn asset(kind:ModuleKind)->String{
    #[cfg(feature="module-preview")] {format!("taskmon-module-{}-v0.5.0-windows-x64.exe",kind.id())}
    #[cfg(not(feature="module-preview"))] {format!("taskmon-module-{}.exe",kind.id())}
}
fn catalog_path(kind:ModuleKind,dir:&Path)->PathBuf{dir.join(format!("{}.catalog",kind.id()))}
fn expected_for(kind:ModuleKind,dir:&Path)->Option<String>{
    #[cfg(feature="module-preview")] {let _=dir;pin(kind).map(str::to_owned)}
    #[cfg(not(feature="module-preview"))] {
        let catalog=catalog_path(kind,dir);if !ordinary_dir(dir)||!ordinary_file(&catalog){return None}
        let mut bytes=Vec::new();fs::File::open(catalog).ok()?.take(513).read_to_end(&mut bytes).ok()?;
        crate::module_catalog::parse(kind.id(),&bytes).ok().map(|c|c.hash)
    }
}
#[cfg(feature="module-preview")]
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
struct Slot{kind:ModuleKind,path:PathBuf,expected:Option<String>,installed:bool,state:ModuleView,download:Option<Arc<Mutex<ModuleStatus>>>,running:Option<Running>,paused:bool,paused_active:bool}
impl Slot{
    fn new(kind:ModuleKind,dir:&Path)->Self{
        let path=dir.join(asset(kind));let expected=if path.is_absolute(){expected_for(kind,dir)}else{None};
        let state=if !path.is_absolute() || (dir.exists()&&!ordinary_dir(dir)){ModuleStatus::Invalid}
        else {match fs::symlink_metadata(&path){
            Ok(_)=>if expected.as_deref().is_some_and(|h|verified(&path,h)){ModuleStatus::Installed}else{ModuleStatus::Invalid},
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>if catalog_path(kind,dir).exists(){ModuleStatus::Invalid}else{ModuleStatus::Available},
            Err(_)=>ModuleStatus::Invalid
        }};
        Self{kind,path,expected,installed:state==ModuleStatus::Installed,state:ModuleView::new(state),download:None,running:None,paused:false,paused_active:false}
    }
    fn status(&mut self,state:ModuleStatus){self.state=ModuleView::new(state)}
    fn download(&mut self){
        let Some(dir)=self.path.parent()else{return};
        if !dir.exists()&&fs::create_dir(dir).is_err(){self.status(ModuleStatus::Failed);return}
        if !ordinary_dir(dir)||self.path.exists(){self.status(ModuleStatus::Invalid);return}
        let progress=Arc::new(Mutex::new(ModuleStatus::Downloading{received:0,total:None}));let writer=progress.clone();let path=self.path.clone();let kind=self.kind;
        self.download=Some(progress);self.status(ModuleStatus::Downloading{received:0,total:None});
        let result=thread::Builder::new().name("module-download".into()).spawn(move||{
            let progress=|received,total:Option<u64>|{if let Ok(mut s)=writer.lock(){*s=if total.is_some_and(|t|t>0&&received>=t){ModuleStatus::Installing}else{ModuleStatus::Downloading{received,total}}}};
            #[cfg(feature="module-preview")]
            let outcome=pin(kind).ok_or("Missing preview pin".to_string()).and_then(|expected|download(&url(kind),&path,expected,progress));
            #[cfg(not(feature="module-preview"))]
            let outcome=(|| {
                let bytes=crate::module_download::fetch_catalog(kind.id())?;
                let catalog=crate::module_catalog::parse(kind.id(),&bytes)?;
                download(&catalog.url,&path,&catalog.hash,progress)?;
                let dest=catalog_path(kind,path.parent().ok_or("Missing parent")?);
                use std::io::Write;
                let mut file=fs::OpenOptions::new().write(true).create_new(true).share_mode(0).open(&dest).map_err(|e|e.to_string())?;
                file.write_all(&bytes).and_then(|_|file.sync_all()).map_err(|e|e.to_string())
            })();
            let final_status=if outcome.is_ok(){ModuleStatus::Installed}else if path.exists(){ModuleStatus::Invalid}else{ModuleStatus::Failed};
            if let Ok(mut s)=writer.lock(){*s=final_status;}
        });
        if result.is_err(){self.download=None;self.status(ModuleStatus::Failed)}
    }
    fn start(&mut self)->bool{
        if self.paused{
            self.paused_active=true;self.status(ModuleStatus::Active);return true
        }
        let Some(expected)=self.expected.as_deref() else{return false};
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
    fn stop(&mut self){self.running=None;self.paused_active=false;self.status(ModuleStatus::Installed)}
    fn set_paused(&mut self,paused:bool){
        if self.paused==paused{return}
        self.paused=paused;
        if paused{
            self.paused_active=self.running.is_some();
            self.running=None; // drops only our own module, keeping the last displayed rate
        }else if self.paused_active{
            self.paused_active=false;self.start();
        }
    }
    fn active(&self)->bool{self.paused_active||self.running.is_some()}
    fn remove(&mut self)->Option<bool>{
        if self.download.is_some(){return None}
        let dir=self.path.parent()?;
        if !ordinary_dir(dir){return None}
        let descriptor=catalog_path(self.kind,dir);
        for path in [&self.path,&descriptor] {
            if fs::symlink_metadata(path).is_ok()&&!ordinary_file(path){return None}
        }
        self.running=None;self.paused_active=false;
        for path in [self.path.clone(),descriptor]{
            if let Err(e)=fs::remove_file(path){if e.kind()!=std::io::ErrorKind::NotFound{self.installed=false;self.status(ModuleStatus::Invalid);return Some(false)}}
        }
        self.expected=None;self.installed=false;self.status(ModuleStatus::Available);Some(false)
    }
    fn request(&mut self)->Option<bool>{
        if self.download.is_some(){return None}
        if self.active(){self.stop();return Some(false)}
        if self.installed{return Some(self.start())}
        if matches!(self.state.status,ModuleStatus::Available|ModuleStatus::Failed){self.download();}
        None
    }
    fn poll(&mut self,now:Instant)->bool{
        if let Some(job)=self.download.as_ref(){
            let next=job.try_lock().ok().map(|s|*s);
            if let Some(next)=next { if matches!(next,ModuleStatus::Installed|ModuleStatus::Failed|ModuleStatus::Invalid){self.installed=next==ModuleStatus::Installed; if self.installed {self.expected=self.path.parent().and_then(|dir|expected_for(self.kind,dir));if self.expected.is_none(){self.installed=false;self.status(ModuleStatus::Invalid);self.download=None;return false}}self.download=None;}self.status(next);if next==ModuleStatus::Installed&&self.installed{self.start();} }
        }
        let Some(run)=self.running.as_mut()else{return false};
        let reading=run.reading.try_lock().ok().map(|r|*r);
        let ended=run.child.try_wait().is_ok_and(|s|s.is_some())||matches!(reading,Some(Reading::Bad|Reading::Ended))||matches!(reading,Some(Reading::Waiting))&&now.saturating_duration_since(run.started)>Duration::from_secs(8);
        if ended {self.running=None;self.status(ModuleStatus::Failed);return true}
        self.state.rate=match reading{Some(Reading::Sample(v,t)) if now.saturating_duration_since(t)<=Duration::from_secs(3)=>v,Some(_)=>None,None=>self.state.rate};false
    }
}
pub struct Host { slots:[Slot;2],next_poll:Instant,catalog:CatalogView,catalog_job:Option<Arc<Mutex<Option<Result<catalog_refresh::RefreshResult,String>>>>> }
impl Host {
    pub fn new(settings:&Settings)->Self{
        let dir=std::env::current_exe().ok().and_then(|p|p.parent().map(|p|p.join("modules"))).unwrap_or_else(||PathBuf::from("invalid-module-root"));
        let mut slots=ModuleKind::ALL.map(|kind|Slot::new(kind,&dir));
        for slot in &mut slots{if slot.installed&&settings.module_active(slot.kind){slot.start();}}
        Self{slots,next_poll:Instant::now(),catalog:CatalogView::Idle,catalog_job:None}
    }
    pub fn views(&self)->[ModuleView;2]{[self.slots[0].state,self.slots[1].state]}
    pub fn active(&self,kind:ModuleKind)->bool{self.slots[kind.index()].active()}
    pub fn set_paused(&mut self,paused:bool){for slot in &mut self.slots{slot.set_paused(paused);}}
    pub fn request(&mut self,kind:ModuleKind)->Option<bool>{self.slots[kind.index()].request()}
    pub fn remove(&mut self,kind:ModuleKind)->Option<bool>{self.slots[kind.index()].remove()}
    pub fn catalog_view(&self)->CatalogView{self.catalog.clone()}
    pub fn refresh_catalog(&mut self){
        if self.catalog_job.is_some(){return}
        let installed=std::array::from_fn(|i|if self.slots[i].installed{self.slots[i].expected.clone()}else{None});
        let job=Arc::new(Mutex::new(None));let writer=job.clone();self.catalog=CatalogView::Checking;
        if thread::Builder::new().name("catalog-refresh".into()).spawn(move||{
            let result=catalog_refresh::refresh(installed);
            if let Ok(mut slot)=writer.lock(){*slot=Some(result);}
        }).is_ok(){self.catalog_job=Some(job)}else{self.catalog=CatalogView::Failed}
    }
    pub fn poll(&mut self,now:Instant)->[bool;2]{
        if now<self.next_poll{return [false;2]}self.next_poll=now+POLL;
        let result=self.catalog_job.as_ref().and_then(|job|job.try_lock().ok()?.take());
        if let Some(result)=result{
            self.catalog_job=None;
            self.catalog=match result{
                Ok(r)=>CatalogView::Ready{verified:r.verified,updates:r.updates,new_kinds:r.new_kinds},
                Err(_)=>CatalogView::Failed
            };
        }
        [self.slots[0].poll(now),self.slots[1].poll(now)]
    }
}
#[cfg(test)] mod tests{use super::*;
#[test] fn strict_protocol(){assert_eq!(parse(ModuleKind::Disk,"disk 12 34"),Ok(Some((12,34))));assert_eq!(parse(ModuleKind::Network,"network unavailable"),Ok(None));assert!(parse(ModuleKind::Disk,"network 1 2").is_err());assert!(parse(ModuleKind::Disk,"disk 1 2 extra").is_err());assert!(parse(ModuleKind::Disk,"disk -1 2").is_err());}
#[test] fn child_output_bounded(){let s=Arc::new(Mutex::new(Reading::Waiting));reader(ModuleKind::Disk,&b"wrong\ndisk 1 2\n"[..],s.clone());assert_eq!(*s.lock().unwrap(),Reading::Bad);let data=vec![b'x';MAX_LINE+1];reader(ModuleKind::Disk,&data[..],s.clone());assert_eq!(*s.lock().unwrap(),Reading::Bad);}
}
