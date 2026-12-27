#[cfg(windows)] mod gpu;
mod model;
#[cfg(windows)] mod console;
#[cfg(any(windows, test))] mod tui;
#[cfg(windows)] mod windows;

#[cfg(windows)]
fn main(){ if let Err(e)=run(){eprintln!("{e}");std::process::exit(1)} }
#[cfg(not(windows))]
fn main(){eprintln!("This monitor only runs on Windows. To see the interface with made-up data: cargo run --example demo");}

#[cfg(windows)]
fn run()->Result<(),String>{
    use model::{GpuSample,Sampler,Snapshot};
    use std::{sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}},thread,time::{Duration,Instant},io::{self,Write}};
    let mut args=std::env::args().skip(1);
    let mut limit=None;
    let mut interval=1000u64;
    let (mut plain,mut ascii,mut smooth,mut lang)=(false,false,false,tui::Lang::En);
    while let Some(a)=args.next(){
        match a.as_str(){
            "--once"=>limit=Some(1u64),
            "--samples" => {let n=args.next().ok_or("Missing number of samples")?.parse::<u64>().map_err(|_|"Invalid number")?;
                if !(1..=300).contains(&n){return Err("Use 1..300 samples".into())}limit=Some(n);},
            "--interval-ms"=>{interval=args.next().ok_or("Missing interval")?.parse().map_err(|_|"Invalid interval")?;
                if !(500..=5000).contains(&interval){return Err("Interval: 500..5000 ms".into())}},
            "--plain"=>plain=true,
            "--ascii"=>ascii=true,
            "--smooth"=>smooth=true,
            "--lang"=>lang=match args.next().as_deref(){Some("en")=>tui::Lang::En,Some("es")=>tui::Lang::Es,_=>return Err("--lang: use en or es".into())},
            "--help"|"-h"=>{println!("taskmon [--ascii] [--lang en|es] [--smooth] [--plain | --once | --samples 1..300] [--interval-ms 500..5000]\nNo arguments: animated panel. Q, Esc or Ctrl+C to quit.\n--ascii: draw with ASCII characters only.\n--smooth: always 30 frames per second. Uses about twice the CPU.\n--lang: panel language. Press L to switch it.\n--plain: continuous text, no panel. Also used when the output is redirected.\n\nCopyright (C) 2026 Exequiel Gualtieri. License AGPL-3.0-only. No warranty.");return Ok(())},
            _=>return Err(format!("Unknown option: {}",model::clean_name(&a))),
        }
    }

    // One overwriteable snapshot; no unbounded channel or history.
    let latest=Arc::new(Mutex::new(None::<Snapshot>));
    let stop=Arc::new(AtomicBool::new(false));
    let (writer,halt)=(Arc::clone(&latest),Arc::clone(&stop));
    let worker=thread::Builder::new().name("read-only-sampler".into()).spawn(move||{
        let mut sampler=Sampler::default();
        while !halt.load(Ordering::Acquire){
            let t=Instant::now();
            let raw=windows::collect();
            let snapshot=sampler.reconcile(raw,t.elapsed().as_secs_f64()*1000.0);
            if let Ok(mut slot)=writer.try_lock(){*slot=Some(snapshot);}
            // Never catch up with back-to-back samples after a slow sweep.
            let wait=Duration::from_millis(interval).saturating_sub(t.elapsed()).max(Duration::from_millis(100));
            thread::park_timeout(wait);
        }
    }).map_err(|e|format!("Could not start the sampler: {e}"))?;

    // Separate thread: the first graphics card reading can take long and must not delay the rest.
    // It is not joined on exit for the same reason. The outer None means there is nothing new.
    const GPU_PERIOD:Duration=Duration::from_millis(500);
    let card=Arc::new(Mutex::new(None::<Option<GpuSample>>));
    let (writer,halt)=(Arc::clone(&card),Arc::clone(&stop));
    let _=thread::Builder::new().name("gpu-sampler".into()).spawn(move||{
        let mut source=gpu::Gpu::open();
        while !halt.load(Ordering::Acquire){
            let t=Instant::now();
            let sample=source.as_mut().and_then(gpu::Gpu::read);
            if let Ok(mut slot)=writer.lock(){*slot=Some(sample);}
            if source.is_none(){return}
            thread::sleep(GPU_PERIOD.saturating_sub(t.elapsed()).max(Duration::from_millis(100)));
        }
    });

    if limit.is_none()&&!plain{
        if let Some(mut screen)=console::Console::open(){
            let result=panel(&mut screen,&latest,&card,&worker,ascii,lang,smooth);
            stop.store(true,Ordering::Release);worker.thread().unpark();
            drop(screen);
            let _=worker.join();
            return result;
        }
    }
    let mut output=io::BufWriter::new(io::stdout().lock());
    let mut shown=0u64;
    let mut graphics=None;
    loop{
        let item=latest.try_lock().ok().and_then(|mut slot|slot.take());
        if let Some(s)=card.lock().ok().and_then(|mut slot|slot.take()){graphics=s;}
        if let Some(s)=item{
            if let Err(e)=render(&s,graphics.as_ref(),&mut output){stop.store(true,Ordering::Release);worker.thread().unpark();let _=worker.join();return Err(format!("Output not available: {e}"))}
            if let Err(e)=output.flush(){stop.store(true,Ordering::Release);worker.thread().unpark();let _=worker.join();return Err(format!("Output not available: {e}"))}
            shown+=1;
            if limit.is_some_and(|x|shown>=x){break}
        }
        if worker.is_finished(){return Err("The sampler ended unexpectedly".into())}
        thread::sleep(Duration::from_millis(50));
    }
    stop.store(true,Ordering::Release);worker.thread().unpark();
    worker.join().map_err(|_|"The sampler failed".to_owned())?;
    Ok(())
}

/// Panel loop. The main cost is each repaint of the console, not its size:
/// 15 frames per second at rest and 30 while in use. Only what changes is written.
#[cfg(windows)]
fn panel(screen:&mut console::Console,latest:&std::sync::Mutex<Option<model::Snapshot>>,card:&std::sync::Mutex<Option<Option<model::GpuSample>>>,worker:&std::thread::JoinHandle<()>,ascii:bool,lang:tui::Lang,smooth:bool)->Result<(),String>{
    use std::time::{Duration,Instant};
    const FAST:Duration=Duration::from_millis(33);
    const CALM:Duration=Duration::from_millis(66);
    const ACTIVE:Duration=Duration::from_millis(1500);
    let mut last_input=None::<Instant>;
    let mut app=tui::App::new(ascii,screen.has_braille(),lang);
    let (w,h)=screen.size();
    let mut canvas=tui::Canvas::new(w,h);
    let (mut events,mut text)=(Vec::new(),String::new());
    let mut next=Instant::now();
    let (mut ticks,mut next_graph)=(None,next);
    loop{
        let now=Instant::now();
        if let Some(s)=latest.lock().ok().and_then(|mut slot|slot.take()){app.ingest(s,now);}
        if let Some(s)=card.lock().ok().and_then(|mut slot|slot.take()){app.ingest_gpu(s,now);}
        if now>=next_graph{
            let (current,memory)=windows::system();
            let cpu=ticks.zip(current).and_then(|(a,b)|model::system_delta(a,b)).map(|d|d.1);
            ticks=current;
            app.sample(cpu,memory,now);
            next_graph=(next_graph+tui::GRAPH_PERIOD).max(now);
        }
        app.stopped=worker.is_finished();
        screen.read(&mut events);
        if !events.is_empty(){last_input=Some(now);}
        for e in events.drain(..){if !app.handle(e,now){return Ok(())}}
        let (w,h)=screen.size();
        if (w,h)!=(canvas.width,canvas.height){canvas=tui::Canvas::new(w,h);screen.write("\x1b[0m\x1b[2J");}
        app.draw(&mut canvas,now);
        canvas.flush(&mut text);
        if !screen.write(&text){return Err("Output not available".into())}
        next+=if smooth||last_input.is_some_and(|t|t.elapsed()<ACTIVE){FAST}else{CALM};
        let now=Instant::now();
        if next<now{next=now;} // no bursts to catch up on frames
        std::thread::sleep(next-now);
    }
}

#[cfg(windows)]
fn render(s:&model::Snapshot,gpu:Option<&model::GpuSample>,out:&mut impl std::io::Write)->std::io::Result<()>{
    let percent=|v:Option<f64>| v.map(|x|format!("{x:.1}%")).unwrap_or_else(||"N/A".into());
    let mem=s.memory.map(|(used,total)|format!("{:.1}/{:.1} GiB",used as f64/1073741824.0,total as f64/1073741824.0)).unwrap_or_else(||"N/A".into());
    let missing=s.rows.iter().filter(|x|x.ram.is_none()||!x.cpu_readable).count();
    writeln!(out,"\n=== Rust Terminal Task Monitor | LOCAL | READ-ONLY ===")?;
    writeln!(out,"Sample {}  CPU: {} | GPU: {} | RAM: {} | Capture: {:.1} ms",s.sequence,percent(s.cpu),percent(gpu.and_then(|g|g.total)),mem,s.sample_ms)?;
    writeln!(out,"Processes: {}{} | Unavailable metrics: {}{}",
        s.rows.len(),if s.truncated{" (limit reached)"}else{""},missing,
        if s.enumeration_ok{""}else{" | Incomplete enumeration"})?;
    writeln!(out,"{:>8}  {:>8}  {:>8}  {:>12}   PROCESS","PID","CPU","GPU","RAM MiB")?;
    for p in s.rows.iter().take(18){
        let ram=p.ram.map(|x|format!("{:.1}",x as f64/1048576.0)).unwrap_or_else(||"N/A".into());
        let cpu=if p.cpu_readable&&p.cpu.is_none(){ "wait".to_owned() }else{percent(p.cpu)};
        writeln!(out,"{:>8}  {:>8}  {:>8}  {:>12}   {}",p.pid,cpu,percent(gpu.filter(|g|g.total.is_some()).map(|g|g.processes.get(&p.pid).copied().unwrap_or(0.0))),ram,p.name)?;
    }
    writeln!(out,"Top 18 rows by RAM. No process is closed or changed. Ctrl+C to quit.")
}
