//! Windows-only dependency-free downloader for signed protocol-1 module releases.
//! Caller owns the module directory and validates the expected release hashes.
use std::{ffi::c_void, fs::{self, OpenOptions}, io::{self, Read, Write}, os::windows::{ffi::OsStrExt, fs::{MetadataExt, OpenOptionsExt}}, path::{Path, PathBuf}, ptr::{null, null_mut}, sync::atomic::{AtomicU64, Ordering}};
pub const MAX_MODULE_BYTES: u64 = 4 * 1024 * 1024;
const AGENT: &str = concat!("Taskmon/", env!("CARGO_PKG_VERSION"));
const BASE: &str = "https://github.com/exequiel-gualtieri/rust-terminal-task-monitor-modules/releases/download/";
#[cfg(feature="module-preview")]
const DISK: &str = "taskmon-module-disk-v0.5.0-windows-x64.exe";
#[cfg(feature="module-preview")]
const NETWORK: &str = "taskmon-module-network-v0.5.0-windows-x64.exe";
const ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const WINHTTP_FLAG_SECURE: u32 = 0x00800000;
const WINHTTP_OPTION_URL: u32 = 34;
const WINHTTP_OPTION_DISABLE_FEATURE: u32 = 63;
const WINHTTP_OPTION_AUTOLOGON_POLICY: u32 = 77;
const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
const WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS: u32 = 89;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x20000000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;
const ERROR_WINHTTP_HEADER_NOT_FOUND: i32 = 12150;
type Handle = *mut c_void;
#[link(name="winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(agent:*const u16, access:u32, proxy:*const u16, bypass:*const u16, flags:u32)->Handle;
    fn WinHttpConnect(session:Handle, server:*const u16, port:u16, reserved:u32)->Handle;
    fn WinHttpOpenRequest(connect:Handle, verb:*const u16, object:*const u16, version:*const u16, referer:*const u16, accept:*const *const u16, flags:u32)->Handle;
    fn WinHttpSetTimeouts(handle:Handle, resolve:i32, connect:i32, send:i32, receive:i32)->i32;
    fn WinHttpSetOption(handle:Handle, option:u32, buffer:*mut c_void, len:u32)->i32;
    fn WinHttpQueryOption(handle:Handle, option:u32, buffer:*mut c_void, len:*mut u32)->i32;
    fn WinHttpSendRequest(request:Handle, headers:*const u16, headers_len:u32, optional:*mut c_void, optional_len:u32, total_len:u32, context:usize)->i32;
    fn WinHttpReceiveResponse(request:Handle, reserved:*mut c_void)->i32;
    fn WinHttpQueryHeaders(request:Handle, level:u32, name:*const u16, buffer:*mut c_void, buflen:*mut u32, index:*mut u32)->i32;
    fn WinHttpReadData(request:Handle, buffer:*mut c_void, size:u32, read:*mut u32)->i32;
    fn WinHttpCloseHandle(handle:Handle)->i32;
}
#[link(name="bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(algorithm:*mut Handle, id:*const u16, implementation:*const u16, flags:u32)->i32;
    fn BCryptHash(algorithm:Handle, secret:*mut u8, secret_size:u32, input:*mut u8, input_size:u32, output:*mut u8, output_size:u32)->i32;
    fn BCryptCloseAlgorithmProvider(algorithm:Handle, flags:u32)->i32;
}
#[link(name="kernel32")]
unsafe extern "system" { fn MoveFileExW(existing:*const u16,new_path:*const u16,flags:u32)->i32; }
fn wide(value:&str)->Vec<u16> { value.encode_utf16().chain(Some(0)).collect() }
fn path_wide(value:&Path)->Result<Vec<u16>,String> {
    let mut out: Vec<u16> = value.as_os_str().encode_wide().collect();
    if out.contains(&0) { return Err("Invalid path".into()); }
    out.push(0); Ok(out)
}
fn last_error(context:&str)->String { format!("{context}: {}", io::Error::last_os_error()) }
struct Http(Handle);
impl Http {
    fn new(raw:Handle, context:&str)->Result<Self,String> { if raw.is_null() { Err(last_error(context)) } else { Ok(Self(raw)) } }
    fn option(&self,key:u32,mut val:u32)->Result<(),String> {
        // SAFETY: valid request handle and pointer to a DWORD of exactly four bytes.
        if unsafe { WinHttpSetOption(self.0,key,(&mut val as *mut u32).cast(),4) }==0 { Err(last_error("WinHTTP request option")) } else { Ok(()) }
    }
    fn number_header(&self,key:u32)->Result<Option<u32>,String> {
        let mut data=0u32; let mut len=4u32;
        // SAFETY: valid request handle; the numeric flag specifies a DWORD output.
        if unsafe { WinHttpQueryHeaders(self.0,key|WINHTTP_QUERY_FLAG_NUMBER,null(),(&mut data as *mut u32).cast(),&mut len,null_mut()) }!=0 { return Ok(Some(data)); }
        let err=io::Error::last_os_error();
        if err.raw_os_error()==Some(ERROR_WINHTTP_HEADER_NOT_FOUND) { Ok(None) } else { Err(format!("HTTP header: {err}")) }
    }
    fn current_url(&self)->Result<String,String> {
        // The signed CDN redirect can be long; bound the URL buffer and never log it.
        let mut data=vec![0u16; 8192]; let mut len=(data.len()*2) as u32;
        // SAFETY: valid request handle, buffer and byte count; WinHTTP writes at most len bytes.
        if unsafe { WinHttpQueryOption(self.0,WINHTTP_OPTION_URL,data.as_mut_ptr().cast(),&mut len) }==0 { return Err(last_error("Final HTTP URL")); }
        let n=data.iter().position(|v|*v==0).ok_or("Invalid final URL")?;
        String::from_utf16(&data[..n]).map_err(|_|"Invalid final URL".into())
    }
}
impl Drop for Http { fn drop(&mut self) { /* SAFETY: uniquely owned non-null WinHTTP handle. */ unsafe { WinHttpCloseHandle(self.0); } } }
impl Read for Http {
    fn read(&mut self,buffer:&mut [u8])->io::Result<usize>{
        let mut n=0u32; let size=buffer.len().min(u32::MAX as usize) as u32;
        // SAFETY: buffer is writable for size bytes; out count is a valid DWORD.
        if unsafe { WinHttpReadData(self.0,buffer.as_mut_ptr().cast(),size,&mut n) }==0 { Err(io::Error::last_os_error()) } else if n>size { Err(io::Error::other("Invalid WinHTTP read size")) } else { Ok(n as usize) }
    }
}
pub fn valid_version(v:&str)->bool {
    let parts:Vec<_>=v.split('.').collect();
    parts.len()==3 && parts.iter().all(|p| !p.is_empty() && p.len()<=5 && p.bytes().all(|b|b.is_ascii_digit()) && (p.len()==1 || !p.starts_with('0')))
}
pub fn asset_url(kind:&str,v:&str)->String{format!("{BASE}{kind}-v{v}/taskmon-module-{kind}-v{v}-windows-x64.exe")}
fn allowed_asset(url:&str)->Option<&str> {
    let (tag,name)=url.strip_prefix(BASE)?.split_once('/')?;
    for kind in ["disk","network"] { if let Some(v)=tag.strip_prefix(&format!("{kind}-v")) {
        if valid_version(v) && name==format!("taskmon-module-{kind}-v{v}-windows-x64.exe"){return Some(name)}
    }} None
}
#[cfg(feature="module-preview")]
fn preview_asset(url:&str)->Option<&str> { let name=url.strip_prefix("http://127.0.0.1:4399/")?; match name { DISK|NETWORK=>Some(name), _=>None } }
#[cfg(not(feature="module-preview"))]
fn preview_asset(_url:&str)->Option<&str> { None }
fn allowed_final(url:&str)->bool { allowed_asset(url).is_some() || url.starts_with("https://release-assets.githubusercontent.com/") || url.starts_with("https://objects.githubusercontent.com/") }
pub fn hash_bytes(bytes:&mut [u8])->Result<String,String>{
    let mut h=null_mut(); let mut output=[0u8;32];
    if bytes.len() as u64>MAX_MODULE_BYTES { return Err("Module exceeds size limit".into()); }
    // SAFETY: all pointers are valid; SHA256 names the Windows CNG algorithm. Provider is closed below.
    let open=unsafe { BCryptOpenAlgorithmProvider(&mut h,wide("SHA256").as_ptr(),null(),0) };
    if open<0 { return Err(format!("Open SHA-256 provider: {open:#x}")); }
    // SAFETY: provider is open; input and output buffers are valid for their explicit lengths.
    let status=unsafe { BCryptHash(h,null_mut(),0,bytes.as_mut_ptr(),bytes.len() as u32,output.as_mut_ptr(),32) };
    // SAFETY: provider uniquely owned, closed exactly once.
    unsafe { BCryptCloseAlgorithmProvider(h,0); }
    if status<0 { return Err(format!("SHA-256: {status:#x}")); }
    Ok(output.iter().map(|b|format!("{b:02x}")).collect())
}
pub fn sha256_file(path:&Path)->Result<String,String>{
    let metadata=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if !metadata.is_file() || metadata.file_attributes()&ATTRIBUTE_REPARSE_POINT!=0 || metadata.len()>MAX_MODULE_BYTES { return Err("Invalid or oversized module file".into()); }
    let file=OpenOptions::new().read(true).share_mode(1).open(path).map_err(|e|e.to_string())?;
    let mut bytes=Vec::new(); file.take(MAX_MODULE_BYTES+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    hash_bytes(&mut bytes)
}
fn valid_hash(value:&str)->bool { value.len()==64 && value.bytes().all(|b|b.is_ascii_hexdigit()) }
fn check_dest(dest:&Path)->Result<(),String>{
    if dest.file_name().is_none() { return Err("Invalid module destination".into()); }
    let parent=dest.parent().filter(|p|!p.as_os_str().is_empty()).ok_or("Missing module directory")?;
    let meta=fs::symlink_metadata(parent).map_err(|e|e.to_string())?;
    if !meta.is_dir() || meta.file_attributes()&ATTRIBUTE_REPARSE_POINT!=0 { return Err("Invalid module directory".into()); }
    match fs::symlink_metadata(dest) { Ok(_)=>Err("Module already exists; refusing to overwrite".into()), Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(()), Err(e)=>Err(e.to_string()) }
}
static TEMP_ID:AtomicU64=AtomicU64::new(0);
struct Temp { path:PathBuf, owned:bool }
impl Drop for Temp { fn drop(&mut self){ if self.owned { let _=fs::remove_file(&self.path); } } }
fn install_reader(mut reader:impl Read,dest:&Path,expected:&str,total:Option<u64>,mut progress:impl FnMut(u64,Option<u64>))->Result<(),String>{
    if !valid_hash(expected) { return Err("Invalid pinned SHA-256".into()); }
    if total.is_some_and(|n|n==0 || n>MAX_MODULE_BYTES) { return Err("Invalid or oversized module length".into()); }
    check_dest(dest)?;
    let parent=dest.parent().ok_or("Missing module directory")?;
    let mut last=None;
    let (mut temp,mut file)=loop {
        let i=TEMP_ID.fetch_add(1,Ordering::Relaxed);
        let path=parent.join(format!(".taskmon-module-{}-{i}.part",std::process::id()));
        match OpenOptions::new().write(true).create_new(true).share_mode(0).open(&path) {
            Ok(f)=>break (Temp{path,owned:true},f),
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists=> { if last.is_some_and(|n:u64|i.wrapping_sub(n)>=32) { return Err("Could not allocate temporary module file".into()); } last.get_or_insert(i); },
            Err(e)=>return Err(e.to_string())
        }
    };
    let mut bytes=Vec::new(); let mut chunk=[0u8;16*1024];
    progress(0,total);
    loop {
        let count=reader.read(&mut chunk).map_err(|e|e.to_string())?;
        if count==0 { break; }
        if bytes.len().saturating_add(count) as u64>MAX_MODULE_BYTES || total.is_some_and(|n|bytes.len().saturating_add(count) as u64>n) { return Err("Invalid or oversized module response".into()); }
        file.write_all(&chunk[..count]).map_err(|e|e.to_string())?;
        bytes.extend_from_slice(&chunk[..count]); progress(bytes.len() as u64,total);
    }
    if bytes.is_empty() || total.is_some_and(|n|bytes.len() as u64!=n) { return Err("Incomplete or empty module response".into()); }
    if !hash_bytes(&mut bytes)?.eq_ignore_ascii_case(expected) { return Err("Module SHA-256 mismatch; not installed".into()); }
    file.sync_all().map_err(|e|e.to_string())?; drop(file);
    let from=path_wide(&temp.path)?; let to=path_wide(dest)?;
    // SAFETY: NUL-terminated paths in the same directory; flags=0 forbids replacement.
    if unsafe { MoveFileExW(from.as_ptr(),to.as_ptr(),0) }==0 { return Err(last_error("Atomic module installation")); }
    temp.owned=false; Ok(())
}
pub fn download(url:&str,dest:&Path,expected_sha256:&str,progress:impl FnMut(u64,Option<u64>))->Result<(),String>{
    let preview=preview_asset(url).is_some();
    if !preview && allowed_asset(url).is_none() { return Err("Module URL is not an allowed release asset".into()); }
    if !valid_hash(expected_sha256) { return Err("Invalid pinned SHA-256".into()); }
    check_dest(dest)?;
    let (host,port,origin,flags,access)=if preview { ("127.0.0.1",4399,"http://127.0.0.1:4399",0,1) } else { ("github.com",443,"https://github.com",WINHTTP_FLAG_SECURE,4) };
    let path=url.strip_prefix(origin).ok_or("Invalid module origin")?;
    // SAFETY: temporary UTF-16 strings remain alive over synchronous calls; null selects no explicit proxy/bypass.
    let session=Http::new(unsafe { WinHttpOpen(wide(AGENT).as_ptr(),access,null(),null(),0) },"WinHTTP session")?;
    // SAFETY: valid session, fixed timeout values in milliseconds.
    if unsafe { WinHttpSetTimeouts(session.0,10000,10000,15000,15000) }==0 { return Err(last_error("WinHTTP timeouts")); }
    // SAFETY: fixed host and TLS port; lifetimes of handles extend through request completion.
    let connect=Http::new(unsafe { WinHttpConnect(session.0,wide(host).as_ptr(),port,0) },"WinHTTP connect")?;
    let mut request=Http::new(unsafe { WinHttpOpenRequest(connect.0,wide("GET").as_ptr(),wide(path).as_ptr(),null(),null(),null(),flags) },"WinHTTP request")?;
    request.option(WINHTTP_OPTION_DISABLE_FEATURE,1|4)?; // cookies and authentication
    request.option(WINHTTP_OPTION_AUTOLOGON_POLICY,2)?; // no default credentials
    request.option(WINHTTP_OPTION_REDIRECT_POLICY,if preview {0} else {1})?; // HTTPS-to-HTTP forbidden
    request.option(WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS,5)?;
    // SAFETY: synchronous GET, no custom headers, body, credentials or application context.
    if unsafe { WinHttpSendRequest(request.0,null(),0,null_mut(),0,0,0) }==0 { return Err(last_error("HTTP send")); }
    // SAFETY: synchronous receive on valid request; reserved argument must be NULL.
    if unsafe { WinHttpReceiveResponse(request.0,null_mut()) }==0 { return Err(last_error("HTTP response")); }
    if if preview {request.current_url()?!=url} else {!allowed_final(&request.current_url()?)} { return Err("Unexpected final module download origin".into()); }
    if request.number_header(WINHTTP_QUERY_STATUS_CODE)?!=Some(200) { return Err("Module download returned non-200 HTTP status".into()); }
    let total=request.number_header(WINHTTP_QUERY_CONTENT_LENGTH)?.map(u64::from);
    install_reader(&mut request,dest,expected_sha256,total,progress)
}
/// Valid descriptors remain bounded and ASCII; this never extends executable allowlists.
pub fn valid_catalog_id(kind:&str)->bool {
    !kind.is_empty() && kind.len()<=32 && kind.as_bytes()[0].is_ascii_lowercase() && kind.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-') && !kind.ends_with('-')
}
/// Installation API remains limited to the two implemented types.
pub fn fetch_catalog(kind:&str)->Result<Vec<u8>,String>{
    if !matches!(kind,"disk"|"network"){return Err("Unknown module".into())}
    fetch_catalog_descriptor(kind)
}
/// Discovery only: fetch descriptors from the official raw repository, not executables.
pub fn fetch_catalog_descriptor(kind:&str)->Result<Vec<u8>,String>{
    if !valid_catalog_id(kind){return Err("Invalid module ID".into())}
    let path=format!("/exequiel-gualtieri/rust-terminal-task-monitor-modules/main/catalog/{kind}.txt");
    catalog_get("raw.githubusercontent.com",&path,512)
}
/// GitHub Contents API is only a list of hints: its contents are not trusted as signatures.
pub fn fetch_catalog_listing()->Result<Vec<u8>,String>{
    catalog_get("api.github.com","/repos/exequiel-gualtieri/rust-terminal-task-monitor-modules/contents/catalog?ref=main",256*1024)
}
fn catalog_get(host:&str,path:&str,max:u64)->Result<Vec<u8>,String>{
    // SAFETY: synchronous WinHTTP with UTF-16 strings valid during each call; handles owned by Http.
    let session=Http::new(unsafe {WinHttpOpen(wide(AGENT).as_ptr(),4,null(),null(),0)},"Catalog session")?;
    // SAFETY: valid session and timeout values in milliseconds.
    if unsafe {WinHttpSetTimeouts(session.0,10000,10000,15000,15000)}==0{return Err(last_error("Catalog timeouts"))}
    // SAFETY: caller supplies only the two fixed GitHub hosts; TLS port 443.
    let connect=Http::new(unsafe {WinHttpConnect(session.0,wide(host).as_ptr(),443,0)},"Catalog connect")?;
    // SAFETY: valid connection, synchronous HTTPS GET, no custom credentials.
    let request=Http::new(unsafe {WinHttpOpenRequest(connect.0,wide("GET").as_ptr(),wide(path).as_ptr(),null(),null(),null(),WINHTTP_FLAG_SECURE)},"Catalog request")?;
    request.option(WINHTTP_OPTION_DISABLE_FEATURE,1|4)?;
    request.option(WINHTTP_OPTION_AUTOLOGON_POLICY,2)?;
    request.option(WINHTTP_OPTION_REDIRECT_POLICY,0)?;
    // SAFETY: synchronous send/receive, null optional headers/body and reserved parameter.
    if unsafe {WinHttpSendRequest(request.0,null(),0,null_mut(),0,0,0)}==0 || unsafe {WinHttpReceiveResponse(request.0,null_mut())}==0 {return Err(last_error("Catalog HTTP"))}
    if request.number_header(WINHTTP_QUERY_STATUS_CODE)?!=Some(200) || request.current_url()?!=format!("https://{host}{path}") {return Err("Unexpected catalog response".into())}
    let total=request.number_header(WINHTTP_QUERY_CONTENT_LENGTH)?.map(u64::from);
    if total.is_some_and(|n|n==0||n>max){return Err("Invalid catalog size".into())}
    let mut bytes=Vec::new();request.take(max+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.is_empty()||bytes.len() as u64>max||total.is_some_and(|n|n!=bytes.len() as u64){return Err("Invalid catalog size".into())}Ok(bytes)
}
#[cfg(test)]
pub fn install_fixture(bytes:&[u8],dest:&Path,expected_sha256:&str,progress:impl FnMut(u64,Option<u64>))->Result<(),String> {
    install_reader(bytes,dest,expected_sha256,Some(bytes.len() as u64),progress)
}
#[cfg(test)]
mod tests {
    use super::*;
    const ABC:&str="ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    fn fixture()->PathBuf { let dir=std::env::temp_dir().join(format!("taskmon-downloader-test-{}-{}",std::process::id(),TEMP_ID.fetch_add(1,Ordering::Relaxed))); fs::create_dir(&dir).unwrap(); dir }
    #[test] fn fixture_success_and_progress(){ let d=fixture();let p=d.join("mod.exe"); let mut progress=Vec::new(); install_fixture(b"abc",&p,ABC,|a,b|progress.push((a,b))).unwrap(); assert_eq!(sha256_file(&p).unwrap(),ABC); assert_eq!(progress,vec![(0,Some(3)),(3,Some(3))]); fs::remove_file(p).unwrap();fs::remove_dir(d).unwrap(); }
    #[test] fn bad_hash_no_install(){let d=fixture();let p=d.join("mod.exe");assert!(install_fixture(b"xyz",&p,ABC,|_,_|{}).is_err());assert!(fs::read_dir(&d).unwrap().next().is_none());fs::remove_dir(d).unwrap();}
    #[test] fn refuses_existing_and_oversize(){let d=fixture();let p=d.join("mod.exe");fs::write(&p,b"keep").unwrap();assert!(install_fixture(b"abc",&p,ABC,|_,_|{}).is_err());assert_eq!(fs::read(&p).unwrap(),b"keep");fs::remove_file(&p).unwrap();assert!(install_reader(&b"abc"[..],&p,ABC,Some(MAX_MODULE_BYTES+1),|_,_|{}).is_err());assert!(fs::read_dir(&d).unwrap().next().is_none());fs::remove_dir(d).unwrap();}
    #[test] fn reject_bad_urls(){let valid=asset_url("disk","1.0.0");assert!(allowed_asset(&valid).is_some());assert!(allowed_asset(&format!("{valid}?x=1")).is_none());assert!(!allowed_final("https://release-assets.githubusercontent.com.evil.example/a"));assert!(!allowed_final("http://release-assets.githubusercontent.com/a"));}
}
