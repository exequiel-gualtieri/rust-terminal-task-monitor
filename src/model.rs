use std::collections::BTreeMap;

pub const MAX_PROCESSES: usize = 2048;

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemTicks {
    pub idle: u64,
    pub kernel: u64,
    pub user: u64,
}

pub fn system_delta(old: SystemTicks, new: SystemTicks) -> Option<(u64, f64)> {
    let idle = new.idle.checked_sub(old.idle)?;
    let total = new.kernel.checked_sub(old.kernel)?
        .checked_add(new.user.checked_sub(old.user)?)?;
    if total == 0 || idle > total { return None; }
    Some((total, 100.0 * (total - idle) as f64 / total as f64))
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ProcessKey { pub pid: u32, pub created: u64 }

pub fn cpu_delta(old: u64, new: u64, total: u64) -> Option<f64> {
    let used = new.checked_sub(old)?;
    if total == 0 { return None; }
    // A snapshot spans several calls, so small alignment errors can occur.
    Some((100.0 * used as f64 / total as f64).clamp(0.0, 100.0))
}

#[derive(Clone, Debug)]
pub struct ProcessSample {
    pub pid: u32,
    pub name: String,
    pub working_set: Option<u64>,
    pub read_cpu: Option<(ProcessKey, u64)>,
}

#[derive(Clone, Debug)]
pub struct RawSample {
    pub ticks: Option<SystemTicks>,
    pub memory: Option<(u64, u64)>, // used, total physical bytes
    pub processes: Vec<ProcessSample>,
    pub truncated: bool,
    pub enumeration_ok: bool,
}

#[derive(Clone, Debug)]
pub struct ProcessRow {
    pub pid: u32,
    pub name: String,
    pub ram: Option<u64>,
    pub cpu: Option<f64>,
    pub cpu_readable: bool,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub sequence: u64,
    pub sample_ms: f64,
    pub cpu: Option<f64>,
    pub memory: Option<(u64, u64)>,
    pub rows: Vec<ProcessRow>,
    pub truncated: bool,
    pub enumeration_ok: bool,
}

#[derive(Default)]
pub struct Sampler {
    last_ticks: Option<SystemTicks>,
    previous: BTreeMap<ProcessKey, u64>,
    sequence: u64,
}
impl Sampler {
    pub fn reconcile(&mut self, raw: RawSample, elapsed_ms: f64) -> Snapshot {
        let d = self.last_ticks.zip(raw.ticks).and_then(|(a,b)|system_delta(a,b));
        let mut next = BTreeMap::new();
        let mut rows = Vec::with_capacity(raw.processes.len().min(MAX_PROCESSES));
        for p in raw.processes.into_iter().take(MAX_PROCESSES) {
            let cpu = p.read_cpu.and_then(|(key,ticks)|{
                next.insert(key,ticks);
                let old = *self.previous.get(&key)?;
                cpu_delta(old,ticks,d?.0)
            });
            rows.push(ProcessRow{pid:p.pid,name:p.name,ram:p.working_set,
                cpu,cpu_readable:p.read_cpu.is_some()});
        }
        // Never accumulate a history of disappeared PIDs; PID reuse uses creation time.
        self.previous = next;
        self.last_ticks = raw.ticks;
        self.sequence = self.sequence.saturating_add(1);
        rows.sort_by(|a,b| b.ram.cmp(&a.ram).then_with(|| a.pid.cmp(&b.pid)));
        Snapshot{sequence:self.sequence,sample_ms:elapsed_ms,cpu:d.map(|x|x.1),
            memory:raw.memory,rows,truncated:raw.truncated,enumeration_ok:raw.enumeration_ok}
    }
}
pub fn clean_name(s: &str) -> String {
    // OS-supplied names are displayed as inert text, never commands/control sequences.
    s.chars().take(48).map(|c| if c.is_control() {'?'} else {c}).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn includes_kernel_idle() {
        let a=SystemTicks { idle:10,kernel:50,user:40 };
        let b=SystemTicks { idle:70,kernel:120,user:70 };
        assert_eq!(system_delta(a,b),Some((100,40.0)));
    }
    #[test] fn rejects_invalid_delta() {
        let a=SystemTicks{idle:5,kernel:10,user:0};
        assert_eq!(system_delta(a,a),None);
        assert_eq!(system_delta(a,SystemTicks::default()),None);
        assert_eq!(cpu_delta(5,2,100),None);
        assert_eq!(cpu_delta(1,2,0),None);
    }
    #[test] fn sanitizes_escape_and_caps_name() {
        assert_eq!(clean_name("abc\u{1b}"),"abc?");
        assert_eq!(clean_name(&"a".repeat(90)).len(),48);
    }
    fn sample(created:u64, ticks:u64,total:u64) -> RawSample {
        RawSample{ticks:Some(SystemTicks{idle:0,kernel:total,user:0}),memory:None,
            processes:vec![ProcessSample{pid:42,name:"test".into(),working_set:Some(1024),
                read_cpu:Some((ProcessKey{pid:42,created},ticks))}],
            truncated:false,enumeration_ok:true}
    }
    #[test] fn never_attributes_old_pid_to_new_process() {
        let mut s=Sampler::default();
        assert_eq!(s.reconcile(sample(1,100,1000),1.0).rows[0].cpu,None);
        assert_eq!(s.reconcile(sample(1,125,1100),1.0).rows[0].cpu,Some(25.0));
        assert_eq!(s.reconcile(sample(2,200,1200),1.0).rows[0].cpu,None);
    }
}
