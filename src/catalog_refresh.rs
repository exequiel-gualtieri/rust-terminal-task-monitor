//! List of available modules. It only reads cards: nothing is downloaded or run here.
use crate::module_api::valid_id;
use crate::module_catalog::{parse, Entry};
use crate::module_download::{fetch_card, fetch_listing};
const MAX_LIST_BYTES:usize=256*1024;
const MAX_LIST_ENTRIES:usize=200;
const MAX_CARDS:usize=64;

/// Verified cards, and how many were left out for not being valid.
pub struct Found { pub entries: Vec<Entry>, pub rejected: usize }

/// Only called when the user asks for it, outside the thread that draws.
pub fn refresh() -> Result<Found, String> { refresh_from(&fetch_listing()?, |id| parse(id, &fetch_card(id)?)) }
/// A wrong card does not hide the rest.
fn refresh_from(listing: &[u8], mut card: impl FnMut(&str) -> Result<Entry, String>) -> Result<Found, String> {
    let mut found = Found { entries: Vec::new(), rejected: 0 };
    for id in parse_listing(listing)? {
        match card(&id) { Ok(entry) => found.entries.push(entry), Err(_) => found.rejected += 1 }
    }
    Ok(found)
}
/// Small bounded JSON reader for the GitHub list. Only names and types are used; everything else is skipped.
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
        Ok(name.and_then(|n|n.strip_suffix(".txt")).filter(|id|valid_id(id)))
    }
}
fn parse_listing(bytes:&[u8])->Result<Vec<String>,String>{
    if bytes.is_empty()||bytes.len()>MAX_LIST_BYTES||std::str::from_utf8(bytes).is_err(){return Err("Invalid GitHub listing size or encoding".into())}
    let mut json=Json{bytes,pos:0};json.req(b'[')?;let mut ids=Vec::new();let mut entries=0;
    if !json.eat(b']'){loop{
        entries+=1;if entries>MAX_LIST_ENTRIES{return Err("Catalog entry limit reached".into())}
        if let Some(id)=json.entry()?{
            if ids.iter().any(|s|s==id){return Err("Duplicate module ID".into())}
            if ids.len()>=MAX_CARDS{return Err("Catalog card limit reached".into())}
            ids.push(id.to_string());
        }
        if json.eat(b']'){break}json.req(b',')?;
    }}
    json.ws();if json.pos!=bytes.len(){return Err("Unexpected trailing catalog JSON".into())}
    ids.sort_unstable();Ok(ids)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::module_catalog::tests::{parse_test, CLOCK};
    const LIST: &[u8] = br#"[{"type":"file","name":"clock.txt","_links":{"html":"ignore [this]"}},{"name":"broken.txt","type":"file","size":225},{"name":"public-key.bin","type":"file"},{"name":"../unsafe.txt","type":"file"},{"name":"folder.txt","type":"dir"}]"#;
    #[test] fn any_module_in_the_list_appears_and_a_bad_one_does_not_hide_it() {
        assert_eq!(parse_listing(LIST).unwrap(), ["broken", "clock"]);
        let found = refresh_from(LIST, |id| parse_test(id, CLOCK)).unwrap();
        assert_eq!((found.entries.len(), found.rejected, found.entries[0].card.id.as_str()), (1, 1, "clock"));
        assert!(refresh_from(b"[]", |id| parse_test(id, CLOCK)).unwrap().entries.is_empty());
    }
    #[test] fn malformed_lists_fail() {
        for bad in [&b"[] extra"[..], b"{}", b"", br#"[{"name":"a.txt","name":"b.txt","type":"file"}]"#, br#"[{"name":"a.txt","type":"file"},{"name":"a.txt","type":"file"}]"#, br#"[{"name":"a.txt","type":"file"}"#] {
            assert!(parse_listing(bad).is_err());
        }
    }
}
