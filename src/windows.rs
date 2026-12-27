//! Narrow local read-only Win32 FFI. No process memory reads or writes.
//! Processes come from one NtQuerySystemInformation call, which needs no process handles.
//! Toolhelp + OpenProcess remains as a fallback if that call is unavailable.
//! The sole OpenProcess access mask is PROCESS_QUERY_LIMITED_INFORMATION.
use std::{ffi::c_void, mem::{size_of, zeroed}, ptr::null_mut};
use crate::model::{clean_name, ProcessKey, ProcessSample, RawSample, SystemTicks, MAX_PROCESSES};

type Handle = *mut c_void;
const TH32CS_SNAPPROCESS:u32=0x00000002;
const PROCESS_QUERY_LIMITED_INFORMATION:u32=0x1000;
const ERROR_NO_MORE_FILES:u32=18;
#[repr(C)] #[derive(Clone, Copy, Default)]
struct FileTime{low:u32, high:u32}
impl FileTime{fn ticks(self)->u64{(u64::from(self.high)<<32)|u64::from(self.low)}}
#[repr(C)]
struct ProcessEntry32W{
    size:u32, usage:u32, pid:u32, default_heap:usize, module_id:u32,
    threads:u32, parent_pid:u32, priority:i32, flags:u32, exe:[u16;260],
}
#[repr(C)] #[derive(Default)]
struct MemoryStatusEx{
    length:u32, load:u32, total_phys:u64, avail_phys:u64, total_page:u64,
    avail_page:u64, total_virtual:u64, avail_virtual:u64, avail_extended_virtual:u64,
}
#[repr(C)] #[derive(Default)]
struct ProcessMemoryCounters{
    cb:u32, page_faults:u32, peak_ws:usize, ws:usize, quota_peak_paged:usize,
    quota_paged:usize, quota_peak_nonpaged:usize, quota_nonpaged:usize,
    pagefile:usize, peak_pagefile:usize,
}

#[link(name="kernel32")]
extern "system"{
    fn GetSystemTimes(idle:*mut FileTime,kernel:*mut FileTime,user:*mut FileTime)->i32;
    fn GlobalMemoryStatusEx(status:*mut MemoryStatusEx)->i32;
    fn CreateToolhelp32Snapshot(flags:u32,pid:u32)->Handle;
    fn Process32FirstW(snapshot:Handle,entry:*mut ProcessEntry32W)->i32;
    fn Process32NextW(snapshot:Handle,entry:*mut ProcessEntry32W)->i32;
    fn OpenProcess(access:u32,inherit:i32,pid:u32)->Handle;
    fn GetProcessTimes(handle:Handle,creation:*mut FileTime,exit:*mut FileTime,
        kernel:*mut FileTime,user:*mut FileTime)->i32;
    fn K32GetProcessMemoryInfo(handle:Handle,info:*mut ProcessMemoryCounters,cb:u32)->i32;
    fn CloseHandle(handle:Handle)->i32;
    fn GetLastError()->u32;
}
/// SYSTEM_PROCESS_INFORMATION, up to the last field used here.
#[repr(C)]
struct ProcessInfo{
    next:u32, threads:u32, private_ws:i64, hard_faults:u32, threads_peak:u32, cycles:u64,
    created:i64, user:i64, kernel:i64,
    name_bytes:u16, name_max:u16, name:*const u16,
    priority:i32, pid:usize, parent:usize, handles:u32, session:u32, key:usize,
    peak_virtual:usize, virtual_size:usize, page_faults:u32, peak_ws:usize, ws:usize,
}
#[cfg(target_pointer_width="64")]
const _:()=assert!(std::mem::offset_of!(ProcessInfo,name)==64 && std::mem::offset_of!(ProcessInfo,pid)==80
    && std::mem::offset_of!(ProcessInfo,ws)==144);
const SYSTEM_PROCESS_INFORMATION:i32=5;
const STATUS_INFO_LENGTH_MISMATCH:i32=0xC0000004u32 as i32;
#[link(name="ntdll")]
extern "system"{
    fn NtQuerySystemInformation(class:i32,info:*mut c_void,length:u32,needed:*mut u32)->i32;
}
thread_local!{static BUFFER:std::cell::RefCell<Vec<u64>>=const{std::cell::RefCell::new(Vec::new())};}

/// One call for every process. None if Windows rejects it, so the caller can fall back.
fn enumerate_fast()->Option<(Vec<ProcessSample>,bool,bool)>{
    BUFFER.with(|b|{
        let mut buffer=b.try_borrow_mut().ok()?;
        if buffer.is_empty(){buffer.resize(128*1024,0);} // 1 MiB, reused between samples
        let mut filled=false;
        for _ in 0..6{
            let bytes=buffer.len()*8; let mut needed=0u32;
            // SAFETY: writable, 8-byte aligned buffer of exactly `bytes` bytes.
            let status=unsafe{NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION,buffer.as_mut_ptr().cast(),bytes as u32,&mut needed)};
            if status>=0{filled=true;break}
            if status!=STATUS_INFO_LENGTH_MISMATCH||bytes>=64*1024*1024{return None}
            // Leave room for processes started between both calls.
            let want=(needed as usize+128*1024).max(bytes*2).min(64*1024*1024);
            buffer.resize(want/8,0);
        }
        if !filled{return None}
        let base=buffer.as_ptr().cast::<u8>(); let bytes=buffer.len()*8;
        let(mut out,mut offset,mut truncated)=(Vec::with_capacity(512),0usize,false);
        loop{
            if offset.checked_add(size_of::<ProcessInfo>())?>bytes{return None}
            if out.len()>=MAX_PROCESSES{truncated=true;break}
            // SAFETY: the whole record lies inside the initialized buffer; the copy needs no alignment.
            let p=unsafe{base.add(offset).cast::<ProcessInfo>().read_unaligned()};
            let pid=p.pid as u32;
            let(start,len)=(p.name as usize,usize::from(p.name_bytes));
            let inside=len>0&&start%2==0&&start>=base as usize&&start.checked_add(len).is_some_and(|e|e<=base as usize+bytes);
            let name=if inside{
                // SAFETY: just checked to be aligned and inside the buffer.
                clean_name(&String::from_utf16_lossy(unsafe{std::slice::from_raw_parts(p.name,len/2)}))
            }else if pid==0{"System Idle Process".into()}else{"(no name)".into()};
            let ticks=(p.user.max(0) as u64).saturating_add(p.kernel.max(0) as u64);
            out.push(ProcessSample{pid,name,working_set:Some(p.ws as u64),
                read_cpu:Some((ProcessKey{pid,created:p.created.max(0) as u64},ticks))});
            if p.next==0{break}
            offset=offset.checked_add(p.next as usize)?;
        }
        Some((out,truncated,true))
    })
}
struct OwnedHandle(Handle);
impl OwnedHandle{
    fn new(raw:Handle)->Option<Self>{
        if raw==null_mut()||raw as isize == -1 {None}else{Some(Self(raw))}
    }
}
impl Drop for OwnedHandle{
    fn drop(&mut self){
        // SAFETY: sole owner of a non-null, non-invalid HANDLE returned by Win32.
        unsafe{CloseHandle(self.0);}
    }
}
fn system_ticks()->Option<SystemTicks>{
    let(mut idle,mut kernel,mut user)=(FileTime::default(),FileTime::default(),FileTime::default());
    // SAFETY: all three pointers are valid writable FILETIME values for this call.
    if unsafe{GetSystemTimes(&mut idle,&mut kernel,&mut user)}==0{return None}
    Some(SystemTicks{idle:idle.ticks(),kernel:kernel.ticks(),user:user.ticks()})
}
fn physical_memory()->Option<(u64,u64)>{
    let mut m=MemoryStatusEx{length:size_of::<MemoryStatusEx>() as u32,..Default::default()};
    // SAFETY: correctly sized initialized MEMORYSTATUSEX, exclusively borrowed.
    if unsafe{GlobalMemoryStatusEx(&mut m)}==0{return None}
    let used=m.total_phys.checked_sub(m.avail_phys)?;
    if m.total_phys==0{return None}
    Some((used,m.total_phys))
}
fn per_process(pid:u32)->(Option<(ProcessKey,u64)>, Option<u64>){
    // SAFETY: no inheritable handle, no privilege escalation or VM access.
    let Some(h)=OwnedHandle::new(unsafe{OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,0,pid)})else{
        return (None,None)
    };
    let(mut creation,mut exit,mut kernel,mut user)=(FileTime::default(),FileTime::default(),
        FileTime::default(),FileTime::default());
    // SAFETY: the live owned handle and four valid exclusive FILETIME outputs.
    let cpu=if unsafe{GetProcessTimes(h.0,&mut creation,&mut exit,&mut kernel,&mut user)}!=0{
        kernel.ticks().checked_add(user.ticks()).map(|ticks|(ProcessKey{pid,created:creation.ticks()},ticks))
    }else{None};
    let mut m=ProcessMemoryCounters{cb:size_of::<ProcessMemoryCounters>() as u32,..Default::default()};
    let cb=m.cb;
    // SAFETY: documented query-limited access on Windows 7+; initialized buffer with exact size.
    let ram=if unsafe{K32GetProcessMemoryInfo(h.0,&mut m,cb)}!=0{Some(m.ws as u64)}else{None};
    (cpu,ram)
}
fn enumerate()->(Vec<ProcessSample>,bool,bool){
    // SAFETY: flags request only the process identity snapshot; no module/heap inspection.
    let Some(snapshot)=OwnedHandle::new(unsafe{CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0)})else{
        return (Vec::new(),false,false)
    };
    // SAFETY: representation contains only primitive integers/array, for which zero is valid.
    let mut entry:ProcessEntry32W=unsafe{zeroed()};
    entry.size=size_of::<ProcessEntry32W>() as u32;
    // SAFETY: writable entry with expected size, valid live snapshot handle.
    let mut result=unsafe{Process32FirstW(snapshot.0,&mut entry)};
    let mut out=Vec::new(); let mut truncated=false;
    while result!=0{
        if out.len()>=MAX_PROCESSES{truncated=true;break;}
        let n=entry.exe.iter().position(|&x|x==0).unwrap_or(entry.exe.len());
        let name=clean_name(&String::from_utf16_lossy(&entry.exe[..n]));
        let (read_cpu,working_set)=per_process(entry.pid);
        out.push(ProcessSample{pid:entry.pid,name,working_set,read_cpu});
        // SAFETY: reuse the same writable entry and owned snapshot handle.
        result=unsafe{Process32NextW(snapshot.0,&mut entry)};
    }
    // SAFETY: thread-local read of the error immediately after enumeration ended.
    let ok=truncated||unsafe{GetLastError()}==ERROR_NO_MORE_FILES;
    (out,truncated,ok)
}
/// Overall times and memory only, without listing processes. For the panel graphs.
#[allow(dead_code)] // the GUI shares this module and does not use it
pub fn system()->(Option<SystemTicks>,Option<(u64,u64)>){(system_ticks(),physical_memory())}
pub fn collect()->RawSample{
    let ticks=system_ticks(); let memory=physical_memory();
    let (processes,truncated,enumeration_ok)=enumerate_fast().unwrap_or_else(enumerate);
    RawSample{ticks,memory,processes,truncated,enumeration_ok}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn finds_itself_in_both_enumerations(){
        let me=std::process::id();
        for (list,_,ok) in [enumerate_fast().expect("NtQuerySystemInformation"),enumerate()]{
            assert!(ok);
            let p=list.iter().find(|p|p.pid==me).expect("own process");
            assert!(p.working_set.unwrap()>100_000);
            assert!(p.name.to_lowercase().ends_with(".exe"),"{}",p.name);
            let key=p.read_cpu.unwrap().0;
            assert_eq!(key,per_process(me).0.unwrap().0);
        }
    }
}
