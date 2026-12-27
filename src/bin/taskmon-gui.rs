#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)] #[allow(dead_code)] #[path="../model.rs"] mod model; // the graphics card is only for the terminal
#[cfg(windows)] #[path="../windows.rs"] mod windows;

#[cfg(not(windows))]
fn main() { eprintln!("Windows required."); }
#[cfg(windows)]
fn main(){ if native::run().is_err(){native::show_error();} }

#[cfg(windows)]
mod native {
use super::{model::{Sampler,Snapshot,ProcessRow},windows};
use std::{cell::RefCell,ffi::c_void,mem::size_of,ptr::null_mut,cmp::Ordering,collections::HashMap,
    sync::{Arc,Mutex,atomic::{AtomicBool,Ordering as AtomicOrdering}},thread,time::{Instant,Duration}};

type H= *mut c_void;
const WM_DESTROY:u32=0x0002; const WM_SIZE:u32=0x0005; const WM_SETFONT:u32=0x0030;
const WM_NOTIFY:u32=0x004e; const WM_SETFOCUS:u32=0x0007; const WM_CTLCOLORSTATIC:u32=0x0138; const WM_DPICHANGED:u32=0x02e0;
// Posted by the sampler thread: a snapshot is ready / the sampler has ended.
const WM_SNAPSHOT:u32=0x8001; const WM_SAMPLER_ENDED:u32=0x8002;
const LVM_FIRST:u32=0x1000; const LVM_SETITEMCOUNT:u32=LVM_FIRST+47;
const LVM_REDRAWITEMS:u32=LVM_FIRST+21; const LVM_INSERTCOLUMNW:u32=LVM_FIRST+97; const LVM_GETTOPINDEX:u32=LVM_FIRST+39; const LVM_GETCOUNTPERPAGE:u32=LVM_FIRST+40;
const LVM_SETEXTENDEDLISTVIEWSTYLE:u32=LVM_FIRST+54;
const LVM_GETNEXTITEM:u32=LVM_FIRST+12; const LVM_GETCOLUMNWIDTH:u32=LVM_FIRST+29; const LVM_SETCOLUMNWIDTH:u32=LVM_FIRST+30;
const LVM_SETITEMSTATE:u32=LVM_FIRST+43; const LVNI_SELECTED:isize=2; const LVIS_FOCUSED:u32=1; const LVIS_SELECTED:u32=2;
const LVN_BEGINSCROLL:i32=-180; const LVN_ENDSCROLL:i32=-181; const LVN_GETDISPINFOW:i32=-177; const LVN_COLUMNCLICK:i32=-108;
const WS_CHILD:u32=0x40000000; const WS_VISIBLE:u32=0x10000000;
const WS_TABSTOP:u32=0x00010000; const WS_OVERLAPPEDWINDOW:u32=0x00cf0000;
const WS_CLIPCHILDREN:u32=0x02000000; const WS_EX_CLIENTEDGE:u32=0x00000200; const SWP_NOZORDER:u32=4; const SWP_NOACTIVATE:u32=0x10;
const LVS_REPORT:u32=1; const LVS_SINGLESEL:u32=4; const LVS_SHOWSELALWAYS:u32=8; const LVS_OWNERDATA:u32=0x1000;
const LVS_EX_FULLROWSELECT:usize=0x20; const LVS_EX_DOUBLEBUFFER:usize=0x10000;
const LVIF_TEXT:u32=1; const LVCF_FMT:u32=1; const LVCF_WIDTH:u32=2; const LVCF_TEXT:u32=4;
const COLOR_WINDOW:i32=5;
const SAMPLE_PERIOD:Duration=Duration::from_secs(1);
// Rows keep their place for this long after the last scroll step.
const SCROLL_HOLD:Duration=Duration::from_millis(1500);
#[repr(C)] struct Point{x:i32,y:i32}
#[repr(C)] #[derive(Clone,Copy,Default)] struct Rect{left:i32,top:i32,right:i32,bottom:i32}
#[repr(C)] struct Msg{hwnd:H,message:u32,wparam:usize,lparam:isize,time:u32,pt:Point,private:u32}
type Proc=unsafe extern "system" fn(H,u32,usize,isize)->isize;
#[repr(C)] struct MonitorInfo{size:u32,monitor:Rect,work:Rect,flags:u32}
#[repr(C)] struct WndClass{style:u32,proc:Option<Proc>,cls_extra:i32,wnd_extra:i32,
    instance:H,icon:H,cursor:H,background:H,menu:*const u16,class:*const u16}
#[repr(C)] struct InitCommonControls{size:u32,classes:u32}
#[repr(C)] struct NmHdr{from:H,id:usize,code:u32}
#[repr(C)] struct LvItem{mask:u32,item:i32,subitem:i32,state:u32,state_mask:u32,text:*mut u16,
    text_max:i32,image:i32,param:isize,indent:i32,group_id:i32,columns:u32,column_ptr:*mut u32,column_fmt:*mut i32,group:i32}
#[repr(C)] struct DisplayInfo{hdr:NmHdr,item:LvItem}
#[repr(C)] struct ListViewNotify{hdr:NmHdr,item:i32,subitem:i32,new_state:u32,old_state:u32,
    changed:u32,action:Point,param:isize}
#[repr(C)] struct LvColumn{mask:u32,fmt:i32,width:i32,text:*mut u16,text_max:i32,
    subitem:i32,image:i32,order:i32,min_width:i32,default_width:i32,ideal_width:i32}

#[link(name="user32")]
extern "system"{
    fn RegisterClassW(class:*const WndClass)->u16;
    fn CreateWindowExW(ex:u32,class:*const u16,title:*const u16,style:u32,x:i32,y:i32,w:i32,h:i32,
        parent:H,menu:H,instance:H,param:H)->H;
    fn DefWindowProcW(hwnd:H,msg:u32,w:usize,l:isize)->isize;
    fn ShowWindow(hwnd:H,how:i32)->i32;
    fn UpdateWindow(hwnd:H)->i32;
    fn GetMessageW(msg:*mut Msg,hwnd:H,low:u32,high:u32)->i32;
    fn TranslateMessage(msg:*const Msg)->i32;
    fn DispatchMessageW(msg:*const Msg)->isize;
    fn PostMessageW(hwnd:H,msg:u32,w:usize,l:isize)->i32;
    fn GetDpiForWindow(hwnd:H)->u32;
    fn SetWindowPos(hwnd:H,after:H,x:i32,y:i32,w:i32,h:i32,flags:u32)->i32;
    fn MonitorFromWindow(hwnd:H,flags:u32)->H;
    fn GetMonitorInfoW(monitor:H,info:*mut MonitorInfo)->i32;
    fn GetSysColor(index:i32)->u32;
    fn GetSysColorBrush(index:i32)->H;
    fn PostQuitMessage(code:i32);
    fn SendMessageW(hwnd:H,msg:u32,w:usize,l:isize)->isize;
    fn GetClientRect(hwnd:H,rect:*mut Rect)->i32;
    fn MoveWindow(hwnd:H,x:i32,y:i32,w:i32,h:i32,repaint:i32)->i32;
    fn BeginDeferWindowPos(count:i32)->H;
    fn DeferWindowPos(batch:H,hwnd:H,after:H,x:i32,y:i32,w:i32,h:i32,flags:u32)->H;
    fn EndDeferWindowPos(batch:H)->i32;
    fn SetWindowTextW(hwnd:H,text:*const u16)->i32;
    fn InvalidateRect(hwnd:H,rect:*const Rect,erase:i32)->i32;
    fn LoadCursorW(inst:H,name:*const u16)->H;
    fn LoadIconW(inst:H,name:*const u16)->H;
    fn SetFocus(hwnd:H)->H;
    fn DestroyWindow(hwnd:H)->i32;
    fn MessageBoxW(hwnd:H,text:*const u16,caption:*const u16,flags:u32)->i32;
}
#[link(name="kernel32")]
extern "system"{fn GetModuleHandleW(name:*const u16)->H;}
#[link(name="gdi32")]
extern "system"{
    fn SetBkColor(dc:H,color:u32)->u32;
    fn DeleteObject(object:H)->i32;
    fn CreateFontW(h:i32,w:i32,escapement:i32,orientation:i32,weight:i32,italic:u32,underline:u32,strike:u32,
        charset:u32,out_precision:u32,clip_precision:u32,quality:u32,pitch:u32,face:*const u16)->H;
}
#[link(name="comctl32")]
extern "system"{fn InitCommonControlsEx(info:*const InitCommonControls)->i32;}

#[derive(Clone,Copy)] struct Controls { summary:H,status:H,list:H,footer:H,dpi:i32 }
struct State{
    controls:Controls,
    font:H,
    rows:Vec<ProcessRow>,
    sort_col:usize,
    descending:bool,
    last_scroll:Option<Instant>,
    latest:Arc<Mutex<Option<Snapshot>>>,
}
thread_local!{static STATE:RefCell<Option<State>>=const{RefCell::new(None)};}
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(std::iter::once(0)).collect()}
fn controls()->Option<Controls>{STATE.with(|v|v.try_borrow().ok().and_then(|b|b.as_ref().map(|s|s.controls)))}
fn sort_rows(rows:&mut [ProcessRow],c:usize,descending:bool){
    rows.sort_by(|a,b|{
        let o=match c{
            0=>a.name.cmp(&b.name),
            1=>a.pid.cmp(&b.pid),
            2=>match(a.cpu,b.cpu){(Some(x),Some(y))=>x.total_cmp(&y),(Some(_),None)=>Ordering::Less,(None,Some(_))=>Ordering::Greater,_=>Ordering::Equal},
            3=>match(a.ram,b.ram){(Some(x),Some(y))=>x.cmp(&y),(Some(_),None)=>Ordering::Less,(None,Some(_))=>Ordering::Greater,_=>Ordering::Equal},
            _=>Ordering::Equal,
        };
        // Missing data remains at the bottom in both directions.
        let unavailable=match c {2=>a.cpu.is_none()!=b.cpu.is_none(),3=>a.ram.is_none()!=b.ram.is_none(),_=>false};
        let o=if descending&&!unavailable{o.reverse()}else{o};
        o.then_with(||a.pid.cmp(&b.pid))
    });
}
/// Keeps surviving processes where they were; new ones go last. Values still update.
fn hold_order(old:&[ProcessRow],rows:&mut [ProcessRow]){
    let place:HashMap<u32,usize>=old.iter().enumerate().map(|(i,r)|(r.pid,i)).collect();
    rows.sort_by_key(|r|place.get(&r.pid).copied().unwrap_or(usize::MAX));
}
fn row_at(rows:&[ProcessRow],index:isize)->Option<(u32,String)>{
    usize::try_from(index).ok().and_then(|i|rows.get(i)).map(|r|(r.pid,r.name.clone()))
}
fn index_of(rows:&[ProcessRow],key:Option<(u32,String)>)->isize{
    key.and_then(|(pid,name)|rows.iter().position(|r|r.pid==pid&&r.name==name)).map_or(-1,|i|i as isize)
}
fn selected(c:Controls)->isize{
    // SAFETY: owned native ListView; synchronous query without pointers.
    unsafe{SendMessageW(c.list,LVM_GETNEXTITEM,usize::MAX,LVNI_SELECTED)}
}
fn cell(r:&ProcessRow,col:i32)->String{
    match col{
        0=>r.name.clone(),1=>r.pid.to_string(),
        2=>r.cpu.map(|x|format!("{x:.1}%")).unwrap_or_else(||if r.cpu_readable{"Waiting".into()}else{"N/A".into()}),
        3=>r.ram.map(|x|format!("{:.1}",x as f64/1048576.0)).unwrap_or_else(||"N/A".into()),
        _=>String::new()
    }
}
fn set_text(hwnd:H,text:&str){
    // SAFETY: hwnd is a live native static control; buffer is terminated and valid during the synchronous call.
    let text=wide(text); unsafe{SetWindowTextW(hwnd,text.as_ptr());}
}
fn set_item_state(c:Controls,index:isize,state:u32,mask:u32){
    // SAFETY: LVITEMW is plain data, valid when zeroed; the message only reads it during the call.
    unsafe{
        let mut item:LvItem=std::mem::zeroed();
        item.state=state;item.state_mask=mask;
        SendMessageW(c.list,LVM_SETITEMSTATE,index as usize,&item as *const LvItem as isize);
    }
}
fn redraw(c:Controls,n:usize,previous:usize,was:isize,now:isize){
    // SAFETY: owned native ListView; update the virtual item count only when changed
    // and invalidate only visible rows, not every item in the process snapshot.
    unsafe{
        if n!=previous {SendMessageW(c.list,LVM_SETITEMCOUNT,n,3);}
        // The control tracks the selection by index; move it with its process.
        if was!=now{
            if was>=0{set_item_state(c,-1,0,LVIS_SELECTED);}
            if now>=0{set_item_state(c,now,LVIS_SELECTED|LVIS_FOCUSED,LVIS_SELECTED|LVIS_FOCUSED);}
        }
        if n>0 {
            let top=SendMessageW(c.list,LVM_GETTOPINDEX,0,0).max(0).min(n as isize-1);
            let page=SendMessageW(c.list,LVM_GETCOUNTPERPAGE,0,0).max(1);
            SendMessageW(c.list,LVM_REDRAWITEMS,top as usize,(top+page+1).min(n as isize-1));
        }else{InvalidateRect(c.list,std::ptr::null(),0);}
    }
}
fn refresh(){
    // Release the state borrow before sending native messages, which can re-enter wndproc.
    let Some(c)=controls() else{return};
    let was=selected(c);
    let update=STATE.with(|v|{
        let mut b=v.try_borrow_mut().ok()?;
        let state=b.as_mut()?;
        let snapshot=state.latest.lock().ok()?.take()?;
        let cpu=snapshot.cpu.map(|x|format!("{x:.1}%")).unwrap_or_else(||"measuring".into());
        let ram=snapshot.memory.map(|(used,total)|format!("{:.1} of {:.1} GiB",used as f64/1073741824.0,total as f64/1073741824.0)).unwrap_or_else(||"N/A".into());
        let missing=snapshot.rows.iter().filter(|x|x.ram.is_none()||!x.cpu_readable).count();
        let summary=format!("CPU: {cpu}       Physical RAM: {ram}       Processes: {}{}",snapshot.rows.len(),if snapshot.truncated{"+"}else{""});
        let status=format!("Sample {}  |  Capture {:.1} ms  |  {missing} processes with partial metrics{}",
            snapshot.sequence,snapshot.sample_ms,
            if !snapshot.enumeration_ok{"  |  Incomplete enumeration"}else{""});
        let key=row_at(&state.rows,was);
        let old=std::mem::replace(&mut state.rows,snapshot.rows);
        if state.last_scroll.is_some_and(|t|t.elapsed()<SCROLL_HOLD){hold_order(&old,&mut state.rows)}
        else{sort_rows(&mut state.rows,state.sort_col,state.descending)}
        Some((state.rows.len(),old.len(),index_of(&state.rows,key),summary,status))
    });
    if let Some((n,previous,now,summary,status))=update{
        set_text(c.summary,&summary);set_text(c.status,&status);redraw(c,n,previous,was,now);
    }
}
fn scale(v:i32,dpi:i32)->i32{(v*dpi+48)/96}
/// Segoe UI 9 pt for this DPI. The caller owns the font.
fn make_font(dpi:i32)->H{
    let face=wide("Segoe UI");
    // SAFETY: terminated face name, valid for the call; remaining arguments are plain values.
    unsafe{CreateFontW(-scale(12,dpi),0,0,0,400,0,0,0,1,0,0,5,0,face.as_ptr())}
}
fn apply_font(c:Controls,font:H){
    // SAFETY: live child controls on the GUI thread; the font outlives its use by them.
    unsafe{for h in [c.summary,c.status,c.list,c.footer]{SendMessageW(h,WM_SETFONT,font as usize,1);}}
}
fn change_dpi(hwnd:H,dpi:i32,rect:Rect){
    let font=make_font(dpi);
    let change=STATE.with(|v|{
        let mut b=v.try_borrow_mut().ok()?;
        let s=b.as_mut()?;
        let old_dpi=std::mem::replace(&mut s.controls.dpi,dpi);
        Some((s.controls,old_dpi,std::mem::replace(&mut s.font,font)))
    });
    // SAFETY: live window and controls; the previous font is deleted only after being replaced.
    unsafe{
        let Some((c,old_dpi,old_font))=change else{DeleteObject(font);return};
        apply_font(c,font);DeleteObject(old_font);
        for i in 0..4{
            let width=SendMessageW(c.list,LVM_GETCOLUMNWIDTH,i,0) as i32;
            SendMessageW(c.list,LVM_SETCOLUMNWIDTH,i,(width*dpi/old_dpi.max(1)) as isize);
        }
        SetWindowPos(hwnd,null_mut(),rect.left,rect.top,rect.right-rect.left,rect.bottom-rect.top,SWP_NOZORDER|SWP_NOACTIVATE);
    }
    layout(hwnd);
}
/// Sizes the new window for its monitor's DPI and centres it in the work area.
fn place_window(hwnd:H,dpi:i32){
    // SAFETY: correctly sized MONITORINFO; the window belongs to this thread.
    unsafe{
        let mut m=MonitorInfo{size:size_of::<MonitorInfo>() as u32,monitor:Rect::default(),work:Rect::default(),flags:0};
        if GetMonitorInfoW(MonitorFromWindow(hwnd,2),&mut m)==0{return}
        let (aw,ah)=(m.work.right-m.work.left,m.work.bottom-m.work.top);
        let (w,h)=(scale(980,dpi).min(aw),scale(660,dpi).min(ah));
        SetWindowPos(hwnd,null_mut(),m.work.left+(aw-w)/2,m.work.top+(ah-h)/2,w,h,SWP_NOZORDER|SWP_NOACTIVATE);
    }
}
fn layout(hwnd:H){
    let Some(c)=controls() else{return};
    let mut r=Rect::default();
    // SAFETY: valid output RECT and known HWND controls on the GUI thread.
    unsafe{
        if GetClientRect(hwnd,&mut r)==0{return}
        let px=|v:i32|scale(v,c.dpi);
        let w=(r.right-px(36)).max(0);
        // Batch all child moves into one native update instead of asking four
        // controls to repaint synchronously during each resize message.
        let moves=[(c.summary,px(18),px(14),w,px(26)),(c.status,px(18),px(46),w,px(23)),
            (c.list,px(18),px(78),w,(r.bottom-px(119)).max(0)),
            (c.footer,px(18),(r.bottom-px(32)).max(0),w,px(24))];
        let mut batch=BeginDeferWindowPos(moves.len() as i32);
        if !batch.is_null(){
            for (child,x,y,width,height) in moves {
                batch=DeferWindowPos(batch,child,null_mut(),x,y,width,height,SWP_NOZORDER|SWP_NOACTIVATE);
                if batch.is_null(){break}
            }
        }
        let done=!batch.is_null() && EndDeferWindowPos(batch)!=0;
        if !done{
            for (child,x,y,width,height) in moves{MoveWindow(child,x,y,width,height,1);}
        }
    }
}
unsafe extern "system" fn wndproc(hwnd:H,msg:u32,w:usize,l:isize)->isize{
    match msg {
        WM_SIZE=>{layout(hwnd);0}
        WM_SNAPSHOT=>{refresh();0}
        WM_SAMPLER_ENDED=>{
            if let Some(c)=controls(){set_text(c.status,"Sampling has stopped: the data is no longer updated. Restart the monitor.");}
            0
        }
        // Without this, focus stays on the frame after Alt+Tab and the keyboard stops working.
        WM_SETFOCUS=>{if let Some(c)=controls(){unsafe{SetFocus(c.list);}}0}
        WM_CTLCOLORSTATIC=>unsafe{SetBkColor(w as H,GetSysColor(COLOR_WINDOW));GetSysColorBrush(COLOR_WINDOW) as isize},
        WM_DPICHANGED if l!=0=>{
            // SAFETY: WM_DPICHANGED supplies a valid suggested RECT.
            let rect=unsafe{*(l as *const Rect)};
            change_dpi(hwnd,(w&0xffff) as i32,rect);0
        }
        WM_DESTROY=>{unsafe{PostQuitMessage(0)};0}
        WM_NOTIFY if l!=0=>{
            // SAFETY: WM_NOTIFY provides a valid NMHDR; inspect only this window's own ListView notifications.
            let hdr=unsafe{&*(l as *const NmHdr)};
            if controls().is_some_and(|c|c.list==hdr.from){
                match hdr.code as i32{
                    LVN_GETDISPINFOW=>{
                        // SAFETY: this notification supplies NMLVDISPINFOW. Respect cchTextMax and do not retain pointers.
                        let info=unsafe{&mut *(l as *mut DisplayInfo)};
                        if (info.item.mask&LVIF_TEXT)!=0&&!info.item.text.is_null()&&info.item.text_max>0{
                            let text=STATE.with(|v|v.try_borrow().ok().and_then(|b|{
                                if info.item.item<0{return None}
                                b.as_ref()?.rows.get(info.item.item as usize).map(|r|cell(r,info.item.subitem))
                            })).unwrap_or_default();
                            let data=wide(&text);
                            let cap=(info.item.text_max as usize).min(1_048_576);
                            let len=data.len().saturating_sub(1).min(cap-1);
                            unsafe{std::ptr::copy_nonoverlapping(data.as_ptr(),info.item.text,len);*info.item.text.add(len)=0;}
                        }
                        return 0
                    }
                    LVN_BEGINSCROLL|LVN_ENDSCROLL=>{
                        STATE.with(|v|{if let Ok(mut b)=v.try_borrow_mut(){if let Some(s)=b.as_mut(){s.last_scroll=Some(Instant::now());}}});
                        return 0
                    }
                    LVN_COLUMNCLICK=>{
                        // SAFETY: LVN_COLUMNCLICK has NMLISTVIEW layout.
                        let col=unsafe{(*(l as *const ListViewNotify)).subitem};
                        if (0..=3).contains(&col){
                            let was=controls().map_or(-1,selected);
                            let update=STATE.with(|v|{
                                let mut b=v.try_borrow_mut().ok()?;
                                let state=b.as_mut()?;
                                let col=col as usize;
                                if state.sort_col==col{state.descending=!state.descending}else{state.sort_col=col;state.descending=col>=2;}
                                let key=row_at(&state.rows,was);
                                sort_rows(&mut state.rows,state.sort_col,state.descending);
                                state.last_scroll=None;
                                Some((state.controls,state.rows.len(),state.sort_col,state.descending,index_of(&state.rows,key)))
                            });
                            if let Some((c,n,sort,d,now))=update{
                                let name=["Name","PID","CPU","RAM MiB"][sort];
                                set_text(c.footer,&format!("Sorted by {name}, {}  |  Read-only, no network or administrator rights.",if d{"descending"}else{"ascending"}));
                                redraw(c,n,n,was,now);
                            }
                        }
                        return 0
                    }
                    _=>{}
                }
            }
            unsafe{DefWindowProcW(hwnd,msg,w,l)}
        }
        _=>unsafe{DefWindowProcW(hwnd,msg,w,l)}
    }
}
fn child(hwnd:H,instance:H,class:&str,name:&str,id:usize,style:u32,ex:u32)->Result<H,()>{
    let (a,b)=(wide(class),wide(name));
    // SAFETY: terminated buffers remain live for call, parent is current window, IDs only identify child controls.
    let h=unsafe{CreateWindowExW(ex,a.as_ptr(),b.as_ptr(),WS_CHILD|WS_VISIBLE|style,0,0,0,0,hwnd,id as H,instance,null_mut())};
    if h.is_null(){Err(())}else{Ok(h)}
}
fn create_controls(hwnd:H,instance:H,dpi:i32,font:H)->Result<Controls,()>{
    let c=Controls{
        summary:child(hwnd,instance,"STATIC","Measuring CPU, RAM and processes...",101,0,0)?,
        status:child(hwnd,instance,"STATIC","Reading metrics...",102,0,0)?,
        list:child(hwnd,instance,"SysListView32","",103,WS_TABSTOP|LVS_REPORT|LVS_SINGLESEL|LVS_SHOWSELALWAYS|LVS_OWNERDATA,WS_EX_CLIENTEDGE)?,
        footer:child(hwnd,instance,"STATIC","Sorted by RAM MiB, descending  |  Read-only, no network or administrator rights.",104,0,0)?,
        dpi
    };
    apply_font(c,font);
    // SAFETY: native controls owned by this window; buffers stay valid during each call.
    unsafe{
        SendMessageW(c.list,0x2005,1,0); // CCM_SETUNICODEFORMAT
        SendMessageW(c.list,LVM_SETEXTENDEDLISTVIEWSTYLE,0,(LVS_EX_FULLROWSELECT|LVS_EX_DOUBLEBUFFER) as isize);
        for (i,(title,width)) in [("Process name",390),("PID",105),("CPU",118),("RAM MiB",140)].iter().enumerate(){
            let mut text=wide(title);
            let col=LvColumn{mask:LVCF_FMT|LVCF_WIDTH|LVCF_TEXT,fmt:if i==0{0}else{1},width:scale(*width,dpi),
                text:text.as_mut_ptr(),text_max:text.len() as i32,subitem:i as i32,image:0,order:i as i32,min_width:0,default_width:0,ideal_width:0};
            if SendMessageW(c.list,LVM_INSERTCOLUMNW,i,&col as *const LvColumn as isize)==-1{return Err(())}
        }
    }
    Ok(c)
}
pub fn show_error(){
    let (text,title)=(wide("The monitor could not start. No process was changed."),wide("Rust Terminal Task Monitor"));
    // SAFETY: simple modal message with live terminated strings; no private data.
    unsafe{MessageBoxW(null_mut(),text.as_ptr(),title.as_ptr(),0x10);}
}
struct EndNotice(isize);
impl Drop for EndNotice{
    // SAFETY: posting to a window that no longer exists only returns an error.
    fn drop(&mut self){unsafe{PostMessageW(self.0 as H,WM_SAMPLER_ENDED,0,0);}}
}
pub fn run()->Result<(),()>{
    let (name,title)=(wide("TaskmonWindow"),wide("Rust Terminal Task Monitor · Read-only"));
    // SAFETY: documented common controls initialization, self-module instance, system cursor/brush.
    let instance=unsafe{GetModuleHandleW(std::ptr::null())};
    if instance.is_null(){return Err(())}
    let icc=InitCommonControls{size:size_of::<InitCommonControls>() as u32,classes:1};
    if unsafe{InitCommonControlsEx(&icc)}==0{return Err(())}
    let cls=WndClass{style:0,proc:Some(wndproc),cls_extra:0,wnd_extra:0,instance,icon:unsafe{LoadIconW(instance,1usize as *const u16)},
        cursor:unsafe{LoadCursorW(null_mut(),32512usize as *const u16)},background:6usize as H,
        menu:std::ptr::null(),class:name.as_ptr()};
    if unsafe{RegisterClassW(&cls)}==0{return Err(())}
    let hwnd=unsafe{CreateWindowExW(0,name.as_ptr(),title.as_ptr(),WS_OVERLAPPEDWINDOW|WS_CLIPCHILDREN,
        i32::MIN,i32::MIN,980,660,null_mut(),null_mut(),instance,null_mut())};
    if hwnd.is_null(){return Err(())}
    let dpi=match unsafe{GetDpiForWindow(hwnd)}{0=>96,d=>d as i32};
    place_window(hwnd,dpi);
    let font=make_font(dpi);
    let c=match create_controls(hwnd,instance,dpi,font){Ok(c)=>c,Err(())=>{unsafe{DestroyWindow(hwnd)};return Err(())}};

    let latest=Arc::new(Mutex::new(None::<Snapshot>));
    let stop=Arc::new(AtomicBool::new(false));
    let (out,halt)=(Arc::clone(&latest),Arc::clone(&stop));
    // HWND travels as an integer; PostMessageW is safe to call from any thread.
    let target=hwnd as isize;
    let worker=thread::Builder::new().name("gui-read-only-sampler".into()).spawn(move||{
        let _ended=EndNotice(target); // also runs if the sampler panics
        let mut sampler=Sampler::default();
        let mut next=Instant::now();
        while !halt.load(AtomicOrdering::Acquire){
            let t=Instant::now();let raw=windows::collect();
            let snap=sampler.reconcile(raw,t.elapsed().as_secs_f64()*1000.0);
            if let Ok(mut slot)=out.lock(){*slot=Some(snap);}
            // Tell the window at once instead of making it poll with a timer (up to 125 ms late).
            unsafe{PostMessageW(target as H,WM_SNAPSHOT,0,0);}
            // Fixed cadence; after a slow sweep, restart from now instead of catching up.
            next+=SAMPLE_PERIOD;
            let now=Instant::now();
            if next<now+Duration::from_millis(100){next=now+Duration::from_millis(100);}
            while !halt.load(AtomicOrdering::Acquire){
                let left=next.saturating_duration_since(Instant::now());
                if left.is_zero(){break}
                thread::park_timeout(left);
            }
        }
    }).map_err(|_|())?;
    STATE.with(|s|*s.borrow_mut()=Some(State{controls:c,font,rows:Vec::new(),sort_col:3,descending:true,last_scroll:None,latest}));
    layout(hwnd);
    unsafe{ShowWindow(hwnd,5);UpdateWindow(hwnd);SetFocus(c.list);}
    // SAFETY: MSG is zero-initializable; GetMessageW fills it before use.
    let mut msg:Msg=unsafe{std::mem::zeroed()};
    let result=loop{
        let n=unsafe{GetMessageW(&mut msg,null_mut(),0,0)};
        if n<=0{break n}
        unsafe{TranslateMessage(&msg);DispatchMessageW(&msg);}
    };
    stop.store(true,AtomicOrdering::Release);worker.thread().unpark();let _=worker.join();
    if let Some(s)=STATE.with(|s|s.borrow_mut().take()){unsafe{DeleteObject(s.font);}}
    if result<0{Err(())}else{Ok(())}
}

#[cfg(test)]
mod tests{
    use super::*;
    fn row(pid:u32,cpu:Option<f64>,ram:Option<u64>)->ProcessRow{
        ProcessRow{pid,name:format!("p{pid}"),ram,cpu,cpu_readable:cpu.is_some()}
    }
    #[test] fn sorts_cpu_and_ram_and_keeps_unavailable_last(){
        let mut rows=vec![row(2,Some(12.5),Some(8)),row(7,None,None),row(1,Some(0.5),Some(50))];
        sort_rows(&mut rows,2,true);
        assert_eq!(rows.iter().map(|r|r.pid).collect::<Vec<_>>(),vec![2,1,7]);
        sort_rows(&mut rows,3,false);
        assert_eq!(rows.iter().map(|r|r.pid).collect::<Vec<_>>(),vec![2,1,7]);
        sort_rows(&mut rows,3,true);
        assert_eq!(rows.iter().map(|r|r.pid).collect::<Vec<_>>(),vec![1,2,7]);
        sort_rows(&mut rows,1,false);
        assert_eq!(rows.iter().map(|r|r.pid).collect::<Vec<_>>(),vec![1,2,7]);
    }
    #[test] fn holds_order_while_scrolling(){
        let old=vec![row(5,None,None),row(1,None,None),row(9,None,None)];
        let mut rows=vec![row(1,None,Some(9)),row(3,None,None),row(5,None,Some(1))];
        hold_order(&old,&mut rows);
        assert_eq!(rows.iter().map(|r|r.pid).collect::<Vec<_>>(),vec![5,1,3]);
    }
    #[test] fn selection_follows_its_process(){
        let mut rows=vec![row(2,None,Some(8)),row(7,None,Some(90))];
        let key=row_at(&rows,0);
        sort_rows(&mut rows,3,true);
        assert_eq!(index_of(&rows,key),1);
        assert_eq!(index_of(&rows,row_at(&rows,-1)),-1);
        assert_eq!(index_of(&rows,Some((2,"other".into()))),-1);
    }
}
}
