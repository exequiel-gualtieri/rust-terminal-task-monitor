//! Explicit, metadata-only catalog refresh. Never downloads or executes a module.
use crate::module_catalog::parse_descriptor;
use crate::module_download::{fetch_catalog_descriptor,fetch_catalog_listing,valid_catalog_id};
const MAX_LIST_BYTES:usize=256*1024;
const MAX_LIST_ENTRIES:usize=64;
const MAX_DESCRIPTORS:usize=24;
#[derive(Debug)]
pub struct RefreshResult {pub verified:usize,pub updates:[bool;2],pub new_kinds:Vec<String>}
/// The caller invokes this on demand, off the UI thread; no startup side effects.
pub fn refresh(installed_hashes:[Option<String>;2])->Result<RefreshResult,String>{
    let bytes=fetch_catalog_listing()?;
    refresh_from(&bytes,installed_hashes,fetch_catalog_descriptor)
}
fn refresh_from(bytes:&[u8],installed:[Option<String>;2],mut fetch:impl FnMut(&str)->Result<Vec<u8>,String>)->Result<RefreshResult,String>{
    let ids=parse_listing(bytes)?;
    // Known modules must be present. The unsigned listing cannot hide either.
    if !ids.iter().any(|id|id=="disk")||!ids.iter().any(|id|id=="network"){return Err("Incomplete official module listing".into())}
    let mut result=RefreshResult{verified:0,updates:[false;2],new_kinds:Vec::new()};
    for id in ids {
        let (_,hash)=parse_descriptor(&id,&fetch(&id)?)?;
        result.verified+=1;
        match id.as_str(){
            "disk"=>result.updates[0]=installed[0].as_ref().is_some_and(|h|!h.eq_ignore_ascii_case(&hash)),
            "network"=>result.updates[1]=installed[1].as_ref().is_some_and(|h|!h.eq_ignore_ascii_case(&hash)),
            _=>result.new_kinds.push(id), // informational only; no URL or executable is produced.
        }
    }
    Ok(result)
}
/// Small bounded JSON reader for GitHub Contents. Only plain ASCII name/type
/// strings are used, and only validated names are passed to fixed-origin fetch.
/// Other JSON fields are skipped structurally, never interpreted as URLs.
struct Json<'a>{bytes:&'a [u8],pos:usize}
impl<'a> Json<'a>{
    fn ws(&mut self){while self.bytes.get(self.pos).is_some_and(|b|matches!(*b,b' '|b'\t'|b'\n'|b'\r')){self.pos+=1}}
    fn eat(&mut self,b:u8)->bool{self.ws();if self.bytes.get(self.pos)==Some(&b){self.pos+=1;true}else{false}}
    fn req(&mut self,b:u8)->Result<(),String>{if self.eat(b){Ok(())}else{Err("Invalid GitHub catalog JSON".into())}}
    fn string(&mut self)->Result<&'a str,String>{
        self.req(b'"')?;let start=self.pos;
        while let Some(&b)=self.bytes.get(self.pos){self.pos+=1;match b{
            b'"'=>return std::str::from_utf8(&self.bytes[start..self.pos-1]).map_err(|_|"Invalid catalog UTF-8".into()),
            0..=31=>return Err("Invalid JSON string".into()),
            b'\\'=>{let esc=*self.bytes.get(self.pos).ok_or("Invalid JSON escape")?;self.pos+=1;
                match esc{b'"'|b'\\'|b'/'|b'b'|b'f'|b'n'|b'r'|b't'=>{},b'u'=>{for _ in 0..4{if !self.bytes.get(self.pos).is_some_and(u8::is_ascii_hexdigit){return Err("Invalid JSON unicode escape".into())}self.pos+=1}},_=>return Err("Invalid JSON escape".into())}},
            _=>{}
        }} Err("Unterminated JSON string".into())
    }
    fn value(&mut self,depth:usize)->Result<(),String>{
        if depth>16{return Err("Catalog JSON nesting limit".into())}self.ws();
        match self.bytes.get(self.pos).copied(){
            Some(b'"')=>{self.string()?;Ok(())},
            Some(b'{')=>{self.pos+=1;if self.eat(b'}'){return Ok(())}loop{self.string()?;self.req(b':')?;self.value(depth+1)?;if self.eat(b'}'){return Ok(())}self.req(b',')?}},
            Some(b'[')=>{self.pos+=1;if self.eat(b']'){return Ok(())}loop{self.value(depth+1)?;if self.eat(b']'){return Ok(())}self.req(b',')?}},
            Some(b't')=>self.literal(b"true"),Some(b'f')=>self.literal(b"false"),Some(b'n')=>self.literal(b"null"),
            Some(b'-'|b'0'..=b'9')=>self.number(),_=>Err("Invalid catalog JSON value".into())
        }
    }
    fn literal(&mut self,lit:&[u8])->Result<(),String>{if self.bytes[self.pos..].starts_with(lit){self.pos+=lit.len();Ok(())}else{Err("Invalid catalog JSON literal".into())}}
    fn digits(&mut self)->usize{let start=self.pos;while self.bytes.get(self.pos).is_some_and(u8::is_ascii_digit){self.pos+=1}self.pos-start}
    fn number(&mut self)->Result<(),String>{
        if self.bytes.get(self.pos)==Some(&b'-'){self.pos+=1}
        if self.bytes.get(self.pos)==Some(&b'0'){self.pos+=1}else if self.digits()==0{return Err("Invalid catalog JSON number".into())}
        if self.bytes.get(self.pos)==Some(&b'.'){self.pos+=1;if self.digits()==0{return Err("Invalid catalog JSON decimal".into())}}
        if self.bytes.get(self.pos).is_some_and(|b|matches!(b,b'e'|b'E')){self.pos+=1;if self.bytes.get(self.pos).is_some_and(|b|matches!(b,b'+'|b'-')){self.pos+=1}if self.digits()==0{return Err("Invalid catalog JSON exponent".into())}}
        Ok(())
    }
    fn entry(&mut self)->Result<Option<&'a str>,String>{
        self.req(b'{')?;let mut name=None;let mut kind=None;
        if self.eat(b'}'){return Ok(None)}
        loop{
            let key=self.string()?;self.req(b':')?;
            if key=="name"{if name.is_some(){return Err("Duplicate GitHub entry name".into())}name=Some(self.string()?)}
            else if key=="type"{if kind.is_some(){return Err("Duplicate GitHub entry type".into())}kind=Some(self.string()?)}
            else{self.value(0)?}
            if self.eat(b'}'){break}self.req(b',')?;
        }
        if kind!=Some("file"){return Ok(None)}
        Ok(name.and_then(|n|n.strip_suffix(".txt")).filter(|id|valid_catalog_id(id)))
    }
}
fn parse_listing(bytes:&[u8])->Result<Vec<String>,String>{
    if bytes.is_empty()||bytes.len()>MAX_LIST_BYTES||std::str::from_utf8(bytes).is_err(){return Err("Invalid GitHub listing size or encoding".into())}
    let mut json=Json{bytes,pos:0};json.req(b'[')?;let mut ids=Vec::new();let mut entries=0;
    if !json.eat(b']'){loop{
        entries+=1;if entries>MAX_LIST_ENTRIES{return Err("Catalog entry limit reached".into())}
        if let Some(id)=json.entry()?{
            if ids.iter().any(|s|s==id){return Err("Duplicate module ID".into())}
            if ids.len()>=MAX_DESCRIPTORS{return Err("Catalog descriptor limit reached".into())}
            ids.push(id.to_string());
        }
        if json.eat(b']'){break}json.req(b',')?;
    }}
    json.ws();if json.pos!=bytes.len(){return Err("Unexpected trailing catalog JSON".into())}
    ids.sort_unstable();Ok(ids)
}
#[cfg(test)]
mod tests{
    use super::*;
    const DISK:&[u8]=include_bytes!("../modules-src/catalog/disk.txt");
    const NETWORK:&[u8]=include_bytes!("../modules-src/catalog/network.txt");
    const LIST:&[u8]=br#"[{"type":"file","name":"network.txt","_links":{"html":"ignore [this]"}},{"name":"disk.txt","type":"file","size":225},{"name":"public-key.bin","type":"file"},{"name":"../unsafe.txt","type":"file"},{"name":"folder.txt","type":"dir"}]"#;
    fn fetch(id:&str)->Result<Vec<u8>,String>{match id{"disk"=>Ok(DISK.to_vec()),"network"=>Ok(NETWORK.to_vec()),_=>Err("unexpected id".into())}}
    #[test]fn listing_is_only_hint(){assert_eq!(parse_listing(LIST).unwrap(),vec!["disk","network"]);let (_,hash)=parse_descriptor("disk",DISK).unwrap();let r=refresh_from(LIST,[Some(hash),Some("0".repeat(64))],fetch).unwrap();assert_eq!(r.verified,2);assert_eq!(r.updates,[false,true]);assert!(r.new_kinds.is_empty());}
    #[test]fn not_installed_is_not_update(){let r=refresh_from(LIST,[None,None],fetch).unwrap();assert_eq!(r.updates,[false,false]);}
    #[test]fn signatures_required_including_unknown(){assert!(refresh_from(LIST,[None,None],|id|{let mut b=fetch(id)?;b[15]^=1;Ok(b)}).is_err());let list=br#"[{"name":"disk.txt","type":"file"},{"name":"network.txt","type":"file"},{"name":"sensors.txt","type":"file"}]"#;assert!(refresh_from(list,[None,None],|id|if id=="sensors"{Ok(DISK.to_vec())}else{fetch(id)}).is_err());}
    #[test]fn malformed_lists_fail(){assert!(parse_listing(b"[] extra").is_err());assert!(parse_listing(br#"[{"name":"disk.txt","name":"network.txt","type":"file"}]"#).is_err());assert!(parse_listing(br#"[{"name":"disk.txt","type":"file"},{"name":"disk.txt","type":"file"}]"#).is_err());assert!(refresh_from(b"[]",[None,None],fetch).is_err());assert!(parse_listing(&vec![0;MAX_LIST_BYTES+1]).is_err());}
}
