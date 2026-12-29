#[cfg(windows)] mod font;
#[cfg(windows)] mod gpu;
#[cfg(windows)] mod cpu_detail;
#[cfg(any(windows, test))] mod module_api;
#[cfg(windows)] mod module_download;
#[cfg(windows)] mod module_catalog;
#[cfg(windows)] mod catalog_refresh;
#[cfg(windows)] mod module_host;
mod model;
#[cfg(windows)] mod console;
#[cfg(any(windows, test))] mod settings;
#[cfg(any(windows, test))] mod tui;
#[cfg(windows)] mod windows;

#[cfg(windows)]
fn main(){ if let Err(e)=run(){eprintln!("{e}");std::process::exit(1)} }
#[cfg(not(windows))]
fn main(){eprintln!("This monitor only runs on Windows. To see the interface with made-up data: cargo run --example demo");}

#[cfg(windows)]
fn run()->Result<(),String>{
    use model::{GpuSample,Sampler,Snapshot};
    use settings::{Drawing,Item,Lang,Settings};
    use std::{sync::{Arc,Mutex,atomic::{AtomicBool,AtomicU64,Ordering}},thread,time::{Duration,Instant},io::{self,Write}};
    let mut args=std::env::args().skip(1);
    let mut limit=None;
    let mut plain=false;let mut idle_fps=15u64;let mut whole=false;let mut local=None::<std::path::PathBuf>;let mut symbols=false;
    // Options apply to this run only: they win over the file and are not saved.
    let (mut given,mut options)=(Vec::new(),Settings::default());
    while let Some(a)=args.next(){
        match a.as_str(){
            "--once"=>limit=Some(1u64),
            "--samples" => {let n=args.next().ok_or("Missing number of samples")?.parse::<u64>().map_err(|_|"Invalid number")?;
                if !(1..=300).contains(&n){return Err("Use 1..300 samples".into())}limit=Some(n);},
            "--interval-ms"=>{options.interval=args.next().ok_or("Missing interval")?.parse().map_err(|_|"Invalid interval")?;given.push(Item::Interval);
                if !(500..=5000).contains(&options.interval){return Err("Interval: 500..5000 ms".into())}},
            "--plain"=>plain=true,
            // Only to compare costs: sends graphs and list together, as up to 0.6.0.
            "--whole-frames"=>whole=true,
            "--idle-fps"=>{idle_fps=args.next().ok_or("Missing idle FPS")?.parse().map_err(|_|"Invalid idle FPS")?;if !(5..=30).contains(&idle_fps){return Err("Idle FPS: 5..30".into())}},
            // Unsigned modules of a folder, to try them before publishing. Only for this run.
            "--local-modules"=>{let folder=std::path::PathBuf::from(args.next().ok_or("Missing folder of local modules")?);
                if !folder.is_dir(){return Err("The folder of local modules does not exist".into())}local=std::path::absolute(folder).ok();},
            // Written by --setup-terminal in its profile: that window has our symbols.
            "--symbols"=>symbols=true,
            "--setup-terminal"|"--remove-terminal"=>{println!("{}",if a=="--setup-terminal"{font::prepare()}else{font::remove()}?);return Ok(())},
            "--ascii"=>{options.drawing=Drawing::Ascii;given.push(Item::Drawing);},
            "--smooth"=>{options.smooth=true;given.push(Item::Smooth);},
            "--lang"=>{options.lang=match args.next().as_deref(){Some("en")=>Lang::En,Some("es")=>Lang::Es,_=>return Err("--lang: use en or es".into())};given.push(Item::Lang);},
            "--help"|"-h"=>{println!("dotop [--ascii] [--lang en|es] [--smooth] [--plain | --once | --samples 1..300] [--interval-ms 500..5000] [--local-modules FOLDER]\ndotop --setup-terminal | --remove-terminal\nNo arguments: animated panel. Q, Esc or Ctrl+C to quit.\n--ascii: draw with ASCII characters only.\n--smooth: always 30 frames per second. Uses about twice the CPU.\n--lang: panel language. Change it in Settings (S).\n--local-modules: try unsigned modules of your own. Only use a folder you trust.\n--plain: continuous text, no panel. Also used when the output is redirected.\n--setup-terminal: installs a small font of symbols for your user and a profile in Windows Terminal, for the icons.\n--remove-terminal: undoes it.\n\nPress S in the panel for the settings. They are saved in dotop.ini, next to the program;\nthese options win over that file and are not saved.\n\nCopyright (C) 2026 Exequiel Gualtieri. License AGPL-3.0-only. No warranty.");return Ok(())},
            _=>return Err(format!("Unknown option: {}",model::clean_name(&a))),
        }
    }

    let mut screen=if limit.is_none()&&!plain{console::Console::open()}else{None};
    // Text mode ignores the file and does not create it.
    let mut store=if screen.is_some(){Some(Store::open())}else{None};
    let mut start=store.as_ref().map_or(options,|s|s.settings);
    for item in given{start.copy(item,&options);}
    let live=Arc::new(Live{interval:AtomicU64::new(start.interval),gpu:AtomicBool::new(start.gpu),paused:AtomicBool::new(false),mhz:AtomicU64::new(0)});

    // One overwriteable snapshot; no unbounded channel or history.
    let latest=Arc::new(Mutex::new(None::<Snapshot>));
    let stop=Arc::new(AtomicBool::new(false));
    let (writer,halt,now)=(Arc::clone(&latest),Arc::clone(&stop),Arc::clone(&live));
    let worker=thread::Builder::new().name("read-only-sampler".into()).spawn(move||{
        let mut sampler=Sampler::default();
        let mut speed=None;
        while !halt.load(Ordering::Acquire){
            if now.paused.load(Ordering::Acquire){
                sampler=Sampler::default();
                if let Ok(mut slot)=writer.try_lock(){*slot=None;}
                thread::park_timeout(Duration::from_millis(250));continue
            }
            let t=Instant::now();
            let raw=windows::collect();
            let snapshot=sampler.reconcile(raw,t.elapsed().as_secs_f64()*1000.0);
            if !now.paused.load(Ordering::Acquire){if let Ok(mut slot)=writer.try_lock(){*slot=Some(snapshot);}}
            // After the list, because opening the counter the first time can take a moment.
            let mhz=speed.get_or_insert_with(cpu_detail::CpuSpeed::open).as_mut().and_then(cpu_detail::CpuSpeed::read);
            now.mhz.store(mhz.unwrap_or(0),Ordering::Relaxed);
            // Never catch up with back-to-back samples after a slow sweep.
            let wait=Duration::from_millis(now.interval.load(Ordering::Relaxed)).saturating_sub(t.elapsed()).max(Duration::from_millis(100));
            thread::park_timeout(wait);
        }
    }).map_err(|e|format!("Could not start the sampler: {e}"))?;

    // Separate thread: the first graphics card reading can take long and must not delay the rest.
    // It is not joined on exit for the same reason. The outer None means there is nothing new.
    const GPU_PERIOD:Duration=Duration::from_millis(500);
    let card=Arc::new(Mutex::new(None::<Option<GpuSample>>));
    let (writer,halt,now)=(Arc::clone(&card),Arc::clone(&stop),Arc::clone(&live));
    let _=thread::Builder::new().name("gpu-sampler".into()).spawn(move||{
        let mut source=None;
        while !halt.load(Ordering::Acquire){
            let t=Instant::now();
            // Hidden: nothing is read, and the counters are closed.
            if now.paused.load(Ordering::Acquire)||!now.gpu.load(Ordering::Acquire){source=None;if let Ok(mut slot)=writer.lock(){*slot=None;}thread::sleep(Duration::from_millis(200));continue}
            if source.is_none(){source=gpu::Gpu::open();}
            let sample=source.as_mut().and_then(gpu::Gpu::read);
            if now.gpu.load(Ordering::Acquire)&&!now.paused.load(Ordering::Acquire){if let Ok(mut slot)=writer.lock(){*slot=Some(sample);}}
            if source.is_none(){return}
            thread::sleep(GPU_PERIOD.saturating_sub(t.elapsed()).max(Duration::from_millis(100)));
        }
    });

    if let (Some(view),Some(store))=(&mut screen,&mut store){
        let app=tui::App::new(start,view.has_braille());
        let done=panel(view,app,&latest,&card,&worker,&live,store,idle_fps,whole,local.as_deref(),symbols);
        stop.store(true,Ordering::Release);worker.thread().unpark();
        store.save();
        let _=worker.join();
        return done;
    }
    drop(screen);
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

/// Settings that the sampling threads follow while running.
#[cfg(windows)]
struct Live{interval:std::sync::atomic::AtomicU64,gpu:std::sync::atomic::AtomicBool,paused:std::sync::atomic::AtomicBool,mhz:std::sync::atomic::AtomicU64}

/// dotop.ini, next to the program. Apart from the modules the user downloads, it is the only file written.
#[cfg(windows)]
struct Store{path:Option<std::path::PathBuf>,settings:settings::Settings,extras:settings::Extras,pending:Option<std::time::Instant>,state:tui::Storage}
#[cfg(windows)]
impl Store{
    /// Reads the file, or creates it with the default values.
    fn open()->Self{
        let path=std::env::current_exe().ok().map(|p|p.with_file_name("dotop.ini"));
        // Until 0.9.0 the program was called taskmon: its settings are copied once, and that file is left as it was.
        if let Some(new)=path.as_ref().filter(|p|!p.exists()){
            if let Ok(old)=std::fs::read(new.with_file_name("taskmon.ini")){let _=std::fs::write(new,old);}
        }
        let mut store=Self{path,settings:settings::Settings::default(),extras:settings::Extras::default(),pending:None,state:tui::Storage::Saved};
        match store.path.as_ref().map(std::fs::read){
            Some(Ok(bytes))=>{let text=String::from_utf8_lossy(&bytes);store.settings=settings::Settings::parse(&text);store.extras=settings::Extras::parse(&text);}
            Some(Err(e)) if e.kind()==std::io::ErrorKind::NotFound=>store.write(),
            // It exists but cannot be read: better not to write over it.
            _=>{store.path=None;store.state=tui::Storage::Failed;}
        }
        store
    }
    fn write(&mut self){
        self.pending=None;
        let done=self.path.as_ref().is_some_and(|p|std::fs::write(p,self.settings.text(&self.extras)).is_ok());
        self.state=if done{tui::Storage::Saved}else{tui::Storage::Failed};
    }
    fn save(&mut self){if self.pending.is_some(){self.write();}}
}

/// Panel loop. The main cost is each repaint of the console, not its size:
/// 15 frames per second at rest and 30 while in use. Only what changes is written.
/// At rest, graphs and list go in different frames, so the console repaints less.
#[cfg(windows)]
fn panel(screen:&mut console::Console,mut app:tui::App,latest:&std::sync::Mutex<Option<model::Snapshot>>,card:&std::sync::Mutex<Option<Option<model::GpuSample>>>,worker:&std::thread::JoinHandle<()>,live:&Live,store:&mut Store,idle_fps:u64,whole:bool,local:Option<&std::path::Path>,symbols:bool)->Result<(),String>{
    use std::{sync::atomic::Ordering,time::{Duration,Instant}};
    const FAST:Duration=Duration::from_millis(33);
    let calm=Duration::from_secs_f64(1.0/idle_fps as f64);
    const ACTIVE:Duration=Duration::from_millis(1500);
    let mut last_input=None::<Instant>;
    // Before measuring the window, as the font can change its size.
    let mut own=if app.settings.font{font::Loaded::new()}else{None};
    let look=|app:&mut tui::App,screen:&mut console::Console,own:&Option<font::Loaded>|{
        let look=if own.is_some(){tui::Look::Own}else if app.settings.font{font::look(symbols)}else{tui::Look::Plain};
        if look==tui::Look::Memory{screen.write(tui::DRAWINGS);}
        // The classic console of Windows 11 also keeps drawings, for the modules. It is asked, as that of Windows 10 does not.
        app.set_look(look,look==tui::Look::Symbols||look==tui::Look::Own&&screen.keeps_drawings());
    };
    look(&mut app,screen,&own);
    if own.is_some(){app.set_fine(screen.has_braille());}
    // Windows Terminal may take a moment to adopt a window that Windows opens in it: it is asked once more.
    let mut again=app.look==tui::Look::Plain;
    let (w,h)=screen.size();
    let mut canvas=tui::Canvas::new(w,h);
    let (mut events,mut text)=(Vec::new(),String::new());
    let mut next=Instant::now();let mut next_size_check=next;let mut next_font_check=next;let mut frame=0u64;
    let (mut ticks,mut next_graph)=(None,next);
    let mut modules=module_host::Host::new(&store.extras,app.settings.lang,app.settings.units,local);
    app.theme.clone_from(&store.extras.theme);
    app.enable_cpu_detail();let mut cpu_detail=None::<cpu_detail::CpuDetailSampler>;let mut next_cpu_detail=Instant::now();
    loop{
        let now=Instant::now();
        if let Some(s)=latest.lock().ok().and_then(|mut slot|slot.take()){app.ingest(s,now);}
        if let Some(s)=card.lock().ok().and_then(|mut slot|slot.take()){app.ingest_gpu(s,now);}
        if !app.is_paused()&&now>=next_graph{
            let (current,memory)=windows::system();
            let cpu=ticks.zip(current).and_then(|(a,b)|model::system_delta(a,b)).map(|d|d.1);
            ticks=current;
            app.sample(cpu,memory,now);
            next_graph=(next_graph+tui::GRAPH_PERIOD).max(now);
        }
        app.stopped=worker.is_finished();
        let resized=screen.read(&mut events);
        if !events.is_empty(){last_input=Some(now);}
        for e in events.drain(..){if !app.handle(e,now){return Ok(())}}
        let paused=app.is_paused();
        if live.paused.swap(paused,Ordering::AcqRel)!=paused{
            worker.thread().unpark();ticks=None;
            if let Ok(mut s)=latest.lock(){*s=None;}
            if let Ok(mut s)=card.lock(){*s=None;}
            modules.set_paused(paused);
        }
        for request in app.take_requests(){
            modules.request(request);
            let (on,options)=(modules.on(),modules.options());
            if (&on,&options)!=(&store.extras.on,&store.extras.options){(store.extras.on,store.extras.options)=(on,options);store.pending=Some(now);}
        }
        modules.set_context(app.settings.lang,app.settings.units);
        app.cpu_mhz=match live.mhz.load(Ordering::Relaxed){0=>None,n=>Some(n)};
        modules.poll(now);
        if app.cpu_detail_open()&&!paused{
            if cpu_detail.is_none(){cpu_detail=Some(cpu_detail::CpuDetailSampler::new());next_cpu_detail=now;}
            if now>=next_cpu_detail{
                let d=cpu_detail.as_mut().unwrap().sample();
                app.ingest_cpu_detail(tui::CpuDetailView{name:d.name,logical:d.logical,physical:d.physical,sockets:d.sockets,base_mhz:d.base_mhz,current_mhz:d.current_mhz,uptime_secs:d.uptime_secs,usages:d.usages,threads:d.threads,handles:d.handles,l1_kb:d.l1_kb,l2_kb:d.l2_kb,l3_kb:d.l3_kb},now);
                next_cpu_detail=(next_cpu_detail+tui::GRAPH_PERIOD).max(now);
            }
        }else{cpu_detail=None;}
        if let Some(views)=modules.views(){app.set_modules(views,now);app.set_listing(modules.listing);}
        let changes=app.take_changes();
        if !changes.is_empty(){
            let own_font=changes.contains(&settings::Item::Font);
            for item in changes{store.settings.copy(item,&app.settings);}
            store.extras.theme.clone_from(&app.theme);
            store.pending=Some(now);
            if own_font{
                own=if app.settings.font{font::Loaded::new()}else{None};
                look(&mut app,screen,&own);app.set_fine(screen.has_braille());
            }
            if live.gpu.swap(app.settings.gpu,Ordering::AcqRel)!=app.settings.gpu {if let Ok(mut slot)=card.lock(){*slot=None;}}
            if live.interval.swap(app.settings.interval,Ordering::Relaxed)!=app.settings.interval{worker.thread().unpark();}
        }
        // Waits a moment, so going through several values writes the file once.
        if store.pending.is_some_and(|t|now-t>Duration::from_secs(1)){store.write();}
        app.storage=store.state;
        if resized||now>=next_size_check{
            let (w,h)=screen.size();next_size_check=now+Duration::from_millis(250);
            if (w,h)!=(canvas.width,canvas.height){canvas=tui::Canvas::new(w,h);screen.write("\x1b[0m\x1b[2J");}
        }
        if now>=next_font_check{
            if frame>0&&std::mem::take(&mut again){look(&mut app,screen,&own);}
            app.set_fine(screen.has_braille());next_font_check=now+Duration::from_secs(2);}
        app.draw(&mut canvas,now);
        let lively=app.settings.smooth||last_input.is_some_and(|t|t.elapsed()<ACTIVE);
        canvas.flush_part(&mut text,if whole||lively{tui::Part::All}else{app.part(frame,canvas.height)});
        frame+=1;
        if !screen.write(&text){return Err("Output not available".into())}
        next+=if lively{FAST}else{calm};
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
