//! Signed, independently versioned module catalog. Protocol 1 only.
use crate::module_download::{asset_url,hash_bytes,valid_version,valid_catalog_id};
use std::ffi::c_void;
use std::ptr::{null_mut,null};
type Handle=*mut c_void;
const PUBLIC_KEY:&[u8;72]=include_bytes!("module-catalog-public.bin");
#[link(name="bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(algorithm:*mut Handle,id:*const u16,implementation:*const u16,flags:u32)->i32;
    fn BCryptImportKeyPair(algorithm:Handle,import_key:Handle,blob_type:*const u16,key:*mut Handle,input:*const u8,input_size:u32,flags:u32)->i32;
    fn BCryptVerifySignature(key:Handle,padding:*const c_void,hash:*const u8,hash_len:u32,signature:*const u8,signature_len:u32,flags:u32)->i32;
    fn BCryptDestroyKey(key:Handle)->i32;
    fn BCryptCloseAlgorithmProvider(algorithm:Handle,flags:u32)->i32;
}
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
fn hex(s:&str,n:usize)->Option<Vec<u8>>{
    if s.len()!=n*2 || !s.bytes().all(|b|b.is_ascii_hexdigit()){return None}
    (0..n).map(|i|u8::from_str_radix(&s[i*2..i*2+2],16).ok()).collect()
}
fn verify(line:&[u8],signature:&[u8])->Result<(),String>{
    let hash=hash_bytes(&mut line.to_vec())?;let hash=hex(&hash,32).ok_or("Hash encoding")?;
    let mut algorithm=null_mut();let mut key=null_mut();
    // SAFETY: valid output and a null-terminated algorithm name, alive during the call.
    let opened=unsafe{BCryptOpenAlgorithmProvider(&mut algorithm,wide("ECDSA_P256").as_ptr(),null(),0)};
    if opened<0{return Err("Cannot open ECDSA".into())}
    // SAFETY: open provider, valid output, and the embedded key with its exact size.
    let imported=unsafe{BCryptImportKeyPair(algorithm,null_mut(),wide("ECCPUBLICBLOB").as_ptr(),&mut key,PUBLIC_KEY.as_ptr(),PUBLIC_KEY.len() as u32,0)};
    // SAFETY: imported key and both buffers with their exact sizes; the key is destroyed once, after its only use.
    let valid=if imported>=0 {let rc=unsafe{BCryptVerifySignature(key,null(),hash.as_ptr(),hash.len() as u32,signature.as_ptr(),signature.len() as u32,0)};unsafe{BCryptDestroyKey(key)};rc>=0}else{false};
    // SAFETY: closes once the provider opened above; its key no longer exists.
    unsafe{BCryptCloseAlgorithmProvider(algorithm,0)};
    if !valid{return Err("Invalid catalog signature".into())}Ok(())
}
#[derive(Debug)]
pub struct Catalog{pub hash:String,pub url:String}
/// Only implemented modules can produce installation URLs.
pub fn parse(kind:&str,bytes:&[u8])->Result<Catalog,String>{
    if !matches!(kind,"disk"|"network"){return Err("Unknown module".into())}
    let (version,hash)=parse_descriptor(kind,bytes)?;
    Ok(Catalog{hash,url:asset_url(kind,&version)})
}
/// Discovery verifies the full descriptor but never produces an executable URL.
pub fn parse_descriptor(kind:&str,bytes:&[u8])->Result<(String,String),String>{
    if bytes.len()>512|| !valid_catalog_id(kind){return Err("Invalid catalog".into())}
    let text=std::str::from_utf8(bytes).map_err(|_|"Invalid catalog encoding")?;
    let mut lines=text.lines();let line=lines.next().ok_or("Missing catalog header")?;
    let sig=hex(lines.next().ok_or("Missing signature")?,64).ok_or("Invalid signature encoding")?;
    if lines.next().is_some(){return Err("Invalid catalog lines".into())}
    verify(line.as_bytes(),&sig)?;
    let fields:Vec<_>=line.split(' ').collect();
    if fields.len()!=4||fields[0]!="TASKMON-CATALOG/1"||fields[1]!=kind||!valid_version(fields[2])||hex(fields[3],32).is_none(){return Err("Incompatible module catalog".into())}
    Ok((fields[2].into(),fields[3].into()))
}
#[cfg(test)]mod tests{use super::*;
#[test]fn authentic_and_tampered(){
 let bytes=include_bytes!("../modules-src/catalog/disk.txt");
 assert!(parse("disk",bytes).is_ok());assert!(parse("network",bytes).is_err());
 let mut bad=bytes.to_vec();bad[15]^=1;assert!(parse("disk",&bad).is_err());
}
}
