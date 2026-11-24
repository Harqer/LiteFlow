use anyhow::{anyhow, bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rtrb::{Consumer, Producer, RingBuffer};
use serde_json::{json, Value};
#[cfg(not(feature="moonshine"))]
use sherpa_onnx::{OnlineRecognizer, OnlineRecognizerConfig, OnlineStream, Wave};
#[cfg(feature="moonshine")]
use moonshine_rs::{Transcriber as OnlineRecognizer, TranscriberStream, ModelArch};
#[cfg(feature="moonshine")]
struct Wave { samples: Vec<f32> }
#[cfg(feature="moonshine")]
impl Wave {
    fn read(path: &str) -> Option<Self> {
        moonshine_rs::audio::load_audio_for_transcription(path).ok().map(|samples|Self{samples})
    }
    fn sample_rate(&self)->i32 {16000}
    fn samples(&self)->&[f32] {&self.samples}
}
fn engine_name()-> &'static str {
    if cfg!(feature="moonshine") {"moonshine-tiny-streaming"} else {"zipformer-20m"}
}
use std::{env, fs, io::{Read, Write}, os::unix::{fs::PermissionsExt, net::{UnixListener, UnixStream}}, path::PathBuf, process::{Command, Stdio}, sync::{Arc, atomic::{AtomicBool, Ordering}}, thread, time::{Duration, Instant}};

fn ms(d: Duration) -> f64 { d.as_secs_f64() * 1000.0 }
fn cpu_ms() -> f64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    if unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) } != 0 { return 0.0; }
    t.tv_sec as f64 * 1000.0 + t.tv_nsec as f64 / 1e6
}
fn mem(key: &str) -> Option<u64> {
    fs::read_to_string("/proc/self/status").ok()?.lines().find_map(|l| {
        l.strip_prefix(key)?.split_whitespace().next()?.parse().ok()
    })
}
fn data_dir() -> Result<PathBuf> {
    Ok(env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or(PathBuf::from(env::var("HOME")?).join(".local/share")).join("liteflow-rust"))
}
fn model_dir() -> Result<PathBuf> { Ok(env::var_os("LITEFLOW_MODEL").map(PathBuf::from).unwrap_or(data_dir()?.join("model"))) }
fn socket_path() -> Result<PathBuf> {
    let dir = PathBuf::from(env::var("XDG_RUNTIME_DIR").context("Run in your desktop login session (XDG_RUNTIME_DIR missing)")?).join("liteflow-rust");
    fs::create_dir_all(&dir)?; fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    Ok(dir.join("control.sock"))
}
#[cfg(not(feature="moonshine"))]
fn recognizer(threads: i32) -> Result<OnlineRecognizer> {
    if !(1..=8).contains(&threads) { bail!("threads must be 1..8"); }
    let dir = model_dir()?;
    let file = |name: &str| -> Result<Option<String>> {
        let p = dir.join(name); if !p.is_file() { bail!("Missing model file: {}", p.display()); }
        Ok(Some(p.to_str().context("non-UTF8 path")?.to_owned()))
    };
    let mut c = OnlineRecognizerConfig::default();
    c.model_config.transducer.encoder = file("encoder-epoch-99-avg-1.int8.onnx")?;
    let decoder = match env::var("LITEFLOW_DECODER").as_deref() {
        Ok("int8") => "decoder-epoch-99-avg-1.int8.onnx",
        Ok("fp32") | Err(_) => "decoder-epoch-99-avg-1.onnx",
        Ok(other) => bail!("Unsupported decoder: {other}"),
    };
    c.model_config.transducer.decoder = file(decoder)?;
    c.model_config.transducer.joiner = file("joiner-epoch-99-avg-1.int8.onnx")?;
    c.model_config.tokens = file("tokens.txt")?;
    c.model_config.provider = Some("cpu".into());
    c.model_config.num_threads = threads;
    c.enable_endpoint = false; // Explicit hotkey stop, not a silence timeout.
    let method = env::var("LITEFLOW_DECODING").unwrap_or_else(|_| "greedy_search".into());
    if !matches!(method.as_str(), "greedy_search" | "modified_beam_search") { bail!("Unsupported decoding method: {method}"); }
    c.decoding_method = Some(method);
    OnlineRecognizer::create(&c).context("Could not initialize Sherpa-ONNX")
}
#[cfg(feature="moonshine")]
fn recognizer(_threads: i32) -> Result<OnlineRecognizer> {
    let path=env::var_os("LITEFLOW_MOONSHINE_MODEL").map(PathBuf::from)
        .context("Set LITEFLOW_MOONSHINE_MODEL to the installed Tiny Streaming model directory")?;
    let r=OnlineRecognizer::from_files(&path,ModelArch::TinyStreaming,None)
        .map_err(|e|anyhow!("Moonshine model initialization: {e}"))?;
    if let Ok(terms)=env::var("LITEFLOW_KEYTERMS") {
        if !terms.trim().is_empty(){r.set_keyterms(&terms).map_err(|e|anyhow!("Moonshine keyterms: {e}"))?;}
    }
    Ok(r)
}
struct Decode<'a> {
    r: &'a OnlineRecognizer,
    #[cfg(not(feature="moonshine"))] stream: OnlineStream,
    #[cfg(feature="moonshine")] stream: Option<TranscriberStream<'a>>,
    #[cfg(feature="moonshine")] last_poll_samples: usize,
    rate:i32, started:Instant, first:Option<f64>, first_audio_ms:Option<f64>, samples:usize, text:String, compute:f64, steps:usize
}
impl<'a> Decode<'a> {
    fn new(r:&'a OnlineRecognizer,rate:i32,started:Instant)->Result<Self>{
        if rate<=0 {bail!("Invalid audio sample rate");}
        Ok(Self{
            r,
            #[cfg(not(feature="moonshine"))] stream:r.create_stream(),
            #[cfg(feature="moonshine")] stream:Some(r.create_stream().map_err(|e|anyhow!("Moonshine stream start: {e}"))?),
            #[cfg(feature="moonshine")] last_poll_samples:0,
            rate,started,first:None,first_audio_ms:None,samples:0,text:String::new(),compute:0.0,steps:0
        })
    }
    fn set_text(&mut self,text:String){
        self.text=text.trim().to_owned();
        if self.first.is_none() && !self.text.is_empty(){
            self.first=Some(ms(self.started.elapsed()));
            self.first_audio_ms=Some(self.samples as f64*1000.0/self.rate as f64);
        }
    }
    fn feed(&mut self,samples:&[f32])->Result<()> {
        if samples.is_empty(){return Ok(());}
        self.samples+=samples.len();
        let t=Instant::now();
        #[cfg(not(feature="moonshine"))] {
            self.stream.accept_waveform(self.rate,samples);self.decode();
        }
        #[cfg(feature="moonshine")] {
            let stream=self.stream.as_mut().context("Moonshine stream already finalized")?;
            stream.add_audio(samples,self.rate as u32).map_err(|e|anyhow!("Moonshine audio ingestion: {e}"))?;
            // Poll only every 320ms, not every 20ms audio callback.
            if self.samples-self.last_poll_samples >= (self.rate as usize*32/100).max(1) {
                let result=stream.poll(false).map_err(|e|anyhow!("Moonshine streaming inference: {e}"))?;
                self.steps+=1;self.last_poll_samples=self.samples;
                self.set_text(result.text());
            }
        }
        self.compute+=ms(t.elapsed());Ok(())
    }
    #[cfg(not(feature="moonshine"))]
    fn decode(&mut self){
        while self.r.is_ready(&self.stream){
            self.r.decode(&self.stream);self.steps+=1;
            if let Some(result)=self.r.get_result(&self.stream){self.set_text(result.text);}
        }
    }
    fn finish(&mut self)->Result<()> {
        let t=Instant::now();
        #[cfg(not(feature="moonshine"))] {
            self.stream.accept_waveform(self.rate,&vec![0.0;(self.rate as usize*3)/10]);
            self.stream.input_finished();self.decode();
            if let Some(result)=self.r.get_result(&self.stream){self.set_text(result.text);}
        }
        #[cfg(feature="moonshine")] {
            // finalize stops the stream and forces inference on all remaining audio.
            let result=self.stream.take().context("Moonshine stream already finalized")?
                .finalize().map_err(|e|anyhow!("Moonshine stream finalization: {e}"))?;
            self.steps+=1;self.set_text(result.text());
        }
        self.compute+=ms(t.elapsed());Ok(())
    }
    fn metrics(&self)->Value{
        let audio=self.samples as f64*1000.0/self.rate as f64;
        json!({"engine":engine_name(),"audio_ms":audio,"first_partial_ms":self.first,"first_partial_audio_fed_ms":self.first_audio_ms,"asr_compute_ms":self.compute,"decode_steps":self.steps,"rtf_compute":if audio>0.0{Some(self.compute/audio)}else{None},"rss_kib":mem("VmRSS:"),"peak_rss_kib":mem("VmHWM:")})
    }
}
// Preserve the strongest channel instead of mixing possibly out-of-phase mics.
fn channel_index<T: Copy>(data: &[T], channels: usize, convert: &impl Fn(T)->f32, selected: Option<usize>) -> usize {
    if let Some(ch) = selected { return ch; }
    if channels == 1 { return 0; }
    let mut best = (0, -1.0f64);
    for ch in 0..channels {
        let energy = data.chunks_exact(channels).map(|f| { let x=convert(f[ch]) as f64; x*x }).sum::<f64>();
        if energy > best.1 { best=(ch,energy); }
    }
    best.0
}
fn write_audio<T: Copy>(data: &[T], channels: usize, selected: Option<usize>, p: &mut Producer<f32>, fault: &AtomicBool, convert: impl Fn(T)->f32) {
    let ch=channel_index(data,channels,&convert,selected);
    for frame in data.chunks_exact(channels) {
        let v=convert(frame[ch]);
        if !v.is_finite() || p.push(v).is_err() { fault.store(true, Ordering::Relaxed); break; }
    }
}
#[derive(Default)]
struct Signal { count: usize, sum_sq: f64, sum: f64, peak: f32, raw_saturated: usize, clipped: usize, limited_samples: usize }
impl Signal {
    fn apply(&mut self, buf: &mut [f32], gain: f32) {
        // Never apply extra software boost to an already loud PCM block.
        // Preserve unity gain for loud inputs instead of clipping them further.
        // Capture-side saturation is separately reported; it cannot be undone.
        let peak=buf.iter().fold(0.0_f32,|p,v|p.max(v.abs()));
        let effective=if gain>1.0 && peak>0.0 { gain.min((0.95/peak).max(1.0)) } else { gain };
        if effective<gain {self.limited_samples+=buf.len();}
        for v in buf {
            self.count+=1; self.sum_sq+=(*v as f64).powi(2); self.sum+=*v as f64; self.peak=self.peak.max(v.abs());
            if v.abs()>=0.999 {self.raw_saturated+=1;}
            let amplified=*v*effective;
            if amplified.abs()>1.0 { self.clipped+=1; }
            *v=amplified.clamp(-1.0,1.0);
        }
    }
    fn metrics(&self, gain: f32) -> Value {
        let n=self.count.max(1) as f64;
        json!({"raw_rms_percent":100.0*(self.sum_sq/n).sqrt(),"raw_peak_percent":100.0*self.peak,"raw_mean_percent":100.0*self.sum/n,"raw_saturated_percent":100.0*self.raw_saturated as f64/n,"gain":gain,"gain_limited_percent":100.0*self.limited_samples as f64/n,"clipped_percent":100.0*self.clipped as f64/n})
    }
}
fn read_gain(key: &str, default: f32) -> Result<f32> {
    let gain=match env::var(key) { Ok(v)=>v.parse::<f32>().context("Invalid gain")?, Err(env::VarError::NotPresent)=>default, Err(e)=>return Err(e.into()) };
    if !gain.is_finite() || !(0.1..=16.0).contains(&gain) { bail!("{key} must be between 0.1 and 16"); }
    Ok(gain)
}
// PipeWire/PulseAudio capture uses the desktop's selected source, not an ALSA guess.
// Keep a bounded second channel in memory until the utterance is finalized.
// Never persist microphone audio to disk.
#[derive(Default)]
struct AlternateAudio { samples: Vec<f32>, truncated: bool }
impl AlternateAudio {
    fn append(&mut self, samples: &[f32]) {
        const MAX_SAMPLES: usize = 16000 * 120;
        if self.truncated { return; }
        if self.samples.len() + samples.len() > MAX_SAMPLES {
            self.samples.clear(); self.truncated = true;
        } else { self.samples.extend_from_slice(samples); }
    }
}
// Raw PulseAudio reads may end mid-sample or mid-stereo frame.
#[derive(Default)]
struct Pcm16Reader { low: Option<u8>, channel: usize }
impl Pcm16Reader {
    fn read(&mut self, bytes: &[u8], channels: usize, mut sample: impl FnMut(usize,f32)) {
        for &byte in bytes {
            if let Some(lo)=self.low.take() {
                sample(self.channel,i16::from_le_bytes([lo,byte]) as f32/32768.0);
                self.channel=(self.channel+1)%channels;
            } else {self.low=Some(byte);}
        }
    }
}
fn pulse_channel_count(name: &str) -> usize {
    if let Ok(o)=Command::new("pactl").args(["--format=json","list","sources"]).output() {
        if o.status.success() {
            if let Ok(Value::Array(sources))=serde_json::from_slice::<Value>(&o.stdout) {
                if let Some(src)=sources.iter().find(|s|s["name"].as_str()==Some(name)) {
                    let map=&src["channel_map"];
                    let n=map.as_array().map(|m|m.len()).or_else(||map.as_str().map(|m|m.split(',').filter(|v|!v.trim().is_empty()).count()));
                    if let Some(n)=n {return if n==2{2}else{1};}
                }
            }
        }
    }
    // ALSA's standard analog-stereo profile explicitly identifies two channels.
    if name.ends_with(".analog-stereo"){2}else{1}
}
struct PulseCapture {
    child: std::process::Child,
    reader: Option<thread::JoinHandle<()>>,
    stopping: Arc<AtomicBool>,
}
impl Drop for PulseCapture {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() { let _ = reader.join(); }
    }
}
enum Capture { Cpal { _stream: cpal::Stream }, Pulse { _capture: PulseCapture } }
struct Mic { capture: Option<Capture>, rx: Consumer<f32>, fault: Arc<AtomicBool>, rate: i32, name: String, channels: usize, initial: Vec<f32>, alternate: Option<Arc<std::sync::Mutex<AlternateAudio>>> }
impl Mic {
    fn open() -> Result<Self> {
        let backend = env::var("LITEFLOW_AUDIO_BACKEND").unwrap_or_else(|_|"auto".into());
        match backend.as_str() {
            "pulse" => return Self::open_pulse()?.wait_ready(),
            "cpal" => return Self::open_cpal()?.wait_ready(),
            "auto" => {
                if env::var_os("LITEFLOW_PULSE_SOURCE").is_some() { return Self::open_pulse()?.wait_ready(); }
                if env::var_os("LITEFLOW_INPUT_DEVICE").is_none() && env::var_os("LITEFLOW_INPUT_CHANNEL").is_none() {
                    match Self::open_pulse().and_then(Self::wait_ready) {
                        Ok(m) => return Ok(m),
                        Err(e) => eprintln!("Desktop audio unavailable, falling back to CPAL: {e:#}"),
                    }
                }
                Self::open_cpal()?.wait_ready()
            }
            other => bail!("Unknown audio backend: {other}"),
        }
    }
    fn wait_ready(mut self) -> Result<Self> {
        let start=Instant::now();
        while start.elapsed()<Duration::from_millis(1500) {
            if self.fault.load(Ordering::Acquire) { bail!("Microphone stream failed before producing audio"); }
            if let Ok(v)=self.rx.pop() { self.initial.push(v); return Ok(self); }
            thread::sleep(Duration::from_millis(2));
        }
        bail!("Microphone did not produce audio within 1.5 seconds")
    }
    fn open_pulse() -> Result<Self> {
        let name=match env::var("LITEFLOW_PULSE_SOURCE") {
            Ok(s)=>s,
            Err(env::VarError::NotPresent)=>{
                let o=Command::new("pactl").arg("get-default-source").output().context("pactl unavailable")?;
                if !o.status.success(){bail!("Cannot resolve desktop microphone");}
                String::from_utf8(o.stdout)?.trim().to_owned()
            },
            Err(e)=>return Err(e.into()),
        };
        if name.is_empty() || name.ends_with(".monitor") {bail!("Select a real microphone, not a playback monitor: {name}");}
        let channels=pulse_channel_count(&name);
        let primary=match env::var("LITEFLOW_PULSE_CHANNEL") {
            Ok(s)=>s.parse::<usize>().context("Invalid PulseAudio channel index")?,
            Err(env::VarError::NotPresent)=>0,
            Err(e)=>return Err(e.into()),
        };
        if primary>=channels {bail!("PulseAudio channel {primary} unavailable in {channels}-channel source");}
        let mut cmd=Command::new("parec");
        cmd.args(["--raw","--format=s16le","--rate=16000","--latency-msec=30"])
            .arg(format!("--channels={channels}")).arg(format!("--device={name}"));
        if channels==2 {cmd.args(["--no-remix","--no-remap","--channel-map=front-left,front-right"]);}
        let mut child=cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
            .spawn().context("Cannot start desktop microphone capture (parec)")?;
        let mut out=match child.stdout.take(){Some(out)=>out,None=>{let _=child.kill();let _=child.wait();bail!("Missing microphone audio pipe");}};
        let (mut tx,rx)=RingBuffer::<f32>::new(16000*4);
        let fault=Arc::new(AtomicBool::new(false)); let f=fault.clone();
        let stopping=Arc::new(AtomicBool::new(false)); let stop=stopping.clone();
        let alternate=if channels==2 {Some(Arc::new(std::sync::Mutex::new(AlternateAudio::default())))}else{None};
        let alt=alternate.clone();
        let reader=thread::spawn(move || {
            let mut bytes=[0u8;1280]; let mut pcm=Pcm16Reader::default(); let mut other=Vec::with_capacity(640);
            loop {
                let n=match out.read(&mut bytes){Ok(0)=>break,Ok(n)=>n,Err(e) if e.kind()==std::io::ErrorKind::Interrupted=>continue,Err(_)=>break};
                other.clear();
                pcm.read(&bytes[..n],channels,|ch,v|{
                    if ch==primary {
                        if tx.push(v).is_err(){f.store(true,Ordering::Release);}
                    } else {other.push(v);}
                });
                if f.load(Ordering::Acquire){return;}
                if let Some(a)=&alt {
                    match a.lock(){Ok(mut a)=>a.append(&other),Err(_)=>{f.store(true,Ordering::Release);return;}}
                }
            }
            if !stop.load(Ordering::Acquire){f.store(true,Ordering::Release);}
        });
        Ok(Self{capture:Some(Capture::Pulse{_capture:PulseCapture{child,reader:Some(reader),stopping}}),rx,fault,rate:16000,name:format!("pulse:{name}:channel-{primary}"),channels,initial:Vec::new(),alternate})
    }
    fn open_cpal() -> Result<Self> {
        let host=cpal::default_host();
        let dev=match env::var("LITEFLOW_INPUT_DEVICE") {
            Ok(name) => host.input_devices()?.find(|d|d.name().ok().as_deref()==Some(name.as_str())).with_context(||format!("Input device not found: {name}"))?,
            Err(env::VarError::NotPresent) => host.default_input_device().context("No default microphone")?,
            Err(e) => return Err(e.into()),
        };
        let default=dev.default_input_config()?;
        // Prefer the device-native channel layout; Sherpa accepts the actual sample rate.
        if let Ok(m)=Self::open_config(&dev,default.clone()) { return Ok(m); }
        if let Ok(configs)=dev.supported_input_configs() {
            for c in configs {
                if c.channels()==1 && c.min_sample_rate().0<=16000 && c.max_sample_rate().0>=16000 && matches!(c.sample_format(),cpal::SampleFormat::F32|cpal::SampleFormat::I16|cpal::SampleFormat::U16) {
                    if let Ok(m)=Self::open_config(&dev,c.with_sample_rate(cpal::SampleRate(16000))) { return Ok(m); }
                }
            }
        }
        Self::open_config(&dev,default)
    }
    fn open_config(dev: &cpal::Device, supported: cpal::SupportedStreamConfig) -> Result<Self> {
        let mut config=supported.config();
        config.buffer_size=cpal::BufferSize::Default;
        let rate=config.sample_rate.0 as i32; let channels=config.channels as usize;
        if rate<=0 || channels==0 { bail!("Invalid microphone configuration"); }
        let selected=match env::var("LITEFLOW_INPUT_CHANNEL") {
            Ok(s)=>{let ch=s.parse::<usize>().context("Invalid channel index")?; if ch>=channels {bail!("Input channel {ch} unavailable in {channels}-channel config");} Some(ch)},
            Err(env::VarError::NotPresent)=>None, Err(e)=>return Err(e.into()),
        };
        let (mut tx,rx)=RingBuffer::<f32>::new(rate as usize*4);
        let fault=Arc::new(AtomicBool::new(false)); let f=fault.clone(); let e=fault.clone();
        let error=move |_err:cpal::StreamError| { e.store(true,Ordering::Relaxed); };
        let stream=match supported.sample_format() {
            cpal::SampleFormat::F32=>dev.build_input_stream(&config,move |d:&[f32],_|write_audio(d,channels,selected,&mut tx,&f,|x|x),error,None)?,
            cpal::SampleFormat::I16=>dev.build_input_stream(&config,move |d:&[i16],_|write_audio(d,channels,selected,&mut tx,&f,|x|x as f32/32768.0),error,None)?,
            cpal::SampleFormat::U16=>dev.build_input_stream(&config,move |d:&[u16],_|write_audio(d,channels,selected,&mut tx,&f,|x|(x as f32-32768.0)/32768.0),error,None)?,
            fmt=>bail!("Unsupported microphone format: {:?}",fmt),
        };
        let name=dev.name().unwrap_or_else(|_|"unknown".into());
        stream.play()?; Ok(Self{capture:Some(Capture::Cpal{_stream:stream}),rx,fault,rate,name,channels,initial:Vec::new(),alternate:None})
    }
}
fn drain(rx: &mut Consumer<f32>, d: &mut Decode<'_>, buf: &mut Vec<f32>, all: bool, signal: &mut Signal, gain: f32) -> Result<()> {
    let limit=(d.rate as usize/50).max(1);
    let mut batches=0;
    loop {
        while buf.len()<limit {match rx.pop(){Ok(v)=>buf.push(v),Err(_)=>break}}
        if buf.len()==limit || (all&&!buf.is_empty()) {signal.apply(buf,gain);d.feed(buf)?;buf.clear();batches+=1;} else {break;}
        if !all&&batches>=4 {break;}
    }
    Ok(())
}
fn format_text(raw: &str) -> String {
    let mut s = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    // The selected English model emits uppercase text. Do not lowercase mixed-case results.
    if !s.chars().any(char::is_lowercase) { s = s.to_lowercase(); }
    for (a,b) in [("insert question mark","?"),("insert exclamation mark","!"),("insert period","."),("insert comma",","),("insert colon",":"),("insert new line","\n")] {
        s = s.replace(a,b);
    }
    for p in [".",",","?","!",":","\n"] { s = s.replace(&format!(" {p}"),p); }
    s = s.replace("\n ","\n");
    let mut cap = true; let mut out = String::new();
    for c in s.chars() { if cap && c.is_alphabetic() { out.extend(c.to_uppercase()); cap=false; } else { out.push(c); } if matches!(c,'.'|'?'|'!'|'\n') { cap=true; } }
    out
}
// Moonshine already returns cased and punctuated natural language. Do
// not run the uppercase Zipformer post-processing over its native text.
fn format_recognition(raw:&str)->String {
    #[cfg(feature="moonshine")] {raw.trim().to_owned()}
    #[cfg(not(feature="moonshine"))] {format_text(raw)}
}
fn window() -> Option<String> {
    let o = Command::new("xdotool").arg("getactivewindow").output().ok()?;
    if !o.status.success() { return None; } let s=String::from_utf8_lossy(&o.stdout).trim().to_owned(); if s.is_empty(){None}else{Some(s)}
}
fn notify(title: &str, detail: &str) {
    if matches!(env::var("LITEFLOW_NOTIFY").as_deref(), Ok("0")){return;}
    let title=title.to_owned(); let detail=detail.to_owned();
    thread::spawn(move || {
        let _=Command::new("notify-send").args(["-a","LiteFlow","-t","1600",&title,&detail])
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    });
}
fn terminal_target(target: &Option<String>) -> bool {
    let Some(id)=target else{return false;};
    let Ok(o)=Command::new("xprop").args(["-id",id.as_str(),"WM_CLASS"]).output() else{return false;};
    let class=String::from_utf8_lossy(&o.stdout).to_lowercase();
    ["xfce4-terminal","gnome-terminal","konsole","alacritty","kitty","tilix","terminator","wezterm","mate-terminal","lxterminal"].iter().any(|&name|class.contains(name))
}
fn paste(text: &str, target: &Option<String>) -> Result<&'static str> {
    // Terminal paste must never implicitly execute multiline shell input.
    let terminal=terminal_target(target);
    let flattened;
    let text=if terminal {flattened=text.replace(['\r','\n']," ");flattened.as_str()} else {text};
    let mut child = Command::new("xclip").args(["-selection","clipboard","-in","-silent"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    child.stdin.take().context("xclip stdin")?.write_all(text.as_bytes())?;
    if !child.wait()?.success() { bail!("Clipboard write failed"); }
    if target.is_none() || *target != window() { return Ok("clipboard_only_focus_changed"); }
    let key = env::var("LITEFLOW_PASTE_KEY").unwrap_or_else(|_| if terminal {"ctrl+shift+v".into()} else {"ctrl+v".into()});
    let status = Command::new("xdotool").args(["key","--clearmodifiers","--delay","0",&key]).status()?;
    Ok(if status.success() {"paste_dispatched"} else {"clipboard_only_paste_failed"})
}
struct Session<'a> { mic: Mic, d: Decode<'a>, buf: Vec<f32>, target: Option<String>, cpu: f64, mic_open_ms: f64, signal: Signal, gain: f32 }
impl<'a> Session<'a> {
    fn start(r: &'a OnlineRecognizer, t: Instant) -> Result<Self> {
        let gain=read_gain("LITEFLOW_GAIN",1.0)?; let cpu=cpu_ms(); let target=window(); let mut mic=Mic::open()?; let mic_open_ms=ms(t.elapsed());
        let d=Decode::new(r,mic.rate,t)?;
        let mut buf=Vec::with_capacity(8192); buf.append(&mut mic.initial);
        notify("Listening — speak now", "Release F9 to insert your text.");
        Ok(Self { mic,d,buf,target,cpu,mic_open_ms,signal:Signal::default(),gain })
    }
    fn stop(mut self, t: Instant) -> Result<Value> {
        // Drop capture before draining queued samples, so no new audio can arrive.
        drop(self.mic.capture.take());
        drain(&mut self.mic.rx,&mut self.d,&mut self.buf,true,&mut self.signal,self.gain)?;
        if self.mic.fault.load(Ordering::Relaxed) { bail!("Audio overflow or capture error; transcript not pasted"); }
        let first_before_stop=self.d.first.is_some(); self.d.finish()?;
        let mut fallback_metrics=Value::Null;
        let mut selected="primary";
        // If the primary physical channel yields no words, try the other
        // independently, with the exact same recognizer and no stereo downmix.
        if self.d.text.trim().is_empty() {
            if let Some(alt)=self.mic.alternate.take() {
                if let Ok(mut alt)=alt.lock() {
                    if !alt.truncated && !alt.samples.is_empty() {
                        let mut other=Decode::new(self.d.r,self.mic.rate,Instant::now())?;
                        let mut signal=Signal::default();
                        for chunk in alt.samples.chunks_mut((self.mic.rate as usize/50).max(1)) {
                            signal.apply(chunk,self.gain);other.feed(chunk)?;
                        }
                        other.finish()?;
                        fallback_metrics=json!({"signal":signal.metrics(self.gain),"asr_compute_ms":other.compute,"decode_steps":other.steps,"recognized":!other.text.trim().is_empty()});
                        if !other.text.trim().is_empty() {
                            self.d.text=std::mem::take(&mut other.text);
                            selected="alternate";
                        }
                    }
                }
            }
        }
        let raw_final_ms=ms(t.elapsed()); let text=format_recognition(&self.d.text); let formatted_ms=ms(t.elapsed());
        let status=if text.trim().is_empty(){"empty"}else{paste(&text,&self.target)?};
        let dispatch_ms=ms(t.elapsed()); let mut m=self.d.metrics();
        m["recognition_channel"]=json!(selected);m["alternate_channel"]=fallback_metrics;
        m["signal"]=self.signal.metrics(self.gain); m["input_device"]=json!(self.mic.name); m["input_rate"]=json!(self.mic.rate); m["input_channels"]=json!(self.mic.channels);
        m["first_text_before_finalize"]=json!(first_before_stop); m["event"]=json!("dictation"); m["status"]=json!(status); m["mic_open_ms"]=json!(self.mic_open_ms);
        m["stop_to_raw_final_ms"]=json!(raw_final_ms); m["stop_to_formatted_ms"]=json!(formatted_ms); m["stop_to_dispatch_ms"]=json!(dispatch_ms);
        m["process_cpu_ms"]=json!(cpu_ms()-self.cpu); m["session_wall_ms"]=json!(ms(self.d.started.elapsed()));
        // No transcript persisted in daemon telemetry.
        Ok(m)
    }
}
fn log(v: &Value) { eprintln!("{v}"); }
struct SocketGuard(PathBuf);
impl Drop for SocketGuard { fn drop(&mut self){let _=fs::remove_file(&self.0);} }
fn daemon(threads: i32) -> Result<()> {
    if env::var_os("DISPLAY").is_none() { bail!("X11 DISPLAY required"); }
    let p=socket_path()?;
    if p.exists() { if UnixStream::connect(&p).is_ok(){bail!("LiteFlow already running");} fs::remove_file(&p)?; }
    let listener=UnixListener::bind(&p)?; let _guard=SocketGuard(p.clone()); fs::set_permissions(&p,fs::Permissions::from_mode(0o600))?; listener.set_nonblocking(true)?;
    let t=Instant::now(); let r=recognizer(threads)?;
    // Warm the inference path without activating the microphone.
    let mut warm=Decode::new(&r,16000,Instant::now())?; warm.feed(&vec![0.0;16000])?; warm.finish()?; drop(warm);
    log(&json!({"event":"ready","startup_and_warmup_ms":ms(t.elapsed()),"threads":threads,"rss_kib":mem("VmRSS:")}));
    let mut active: Option<Session<'_>>=None;
    loop {
        if let Ok((mut c,_))=listener.accept() {
            let at=Instant::now(); c.set_read_timeout(Some(Duration::from_millis(100)))?;
            c.set_write_timeout(Some(Duration::from_millis(100)))?;
            let mut b=[0u8;64]; let n=c.read(&mut b).unwrap_or(0); let cmd=String::from_utf8_lossy(&b[..n]);
            let reply=match cmd.trim() {
                "quit" => {let _=c.write_all(b"{\"status\":\"stopping\"}\n"); break;},
                "status"=>json!({"status":if active.is_some(){"recording"}else{"idle"},"engine":engine_name(),"rss_kib":mem("VmRSS:")}),
                "cancel"=>{active=None;json!({"status":"cancelled"})},
                "toggle"|"start"|"stop"=>{
                    let start=cmd.trim()=="start" || (cmd.trim()=="toggle" && active.is_none());
                    if start { if active.is_some(){json!({"status":"already_recording"})} else { match Session::start(&r,at){Ok(s)=>{active=Some(s);json!({"status":"recording","start_ms":ms(at.elapsed())})},Err(e)=>json!({"status":"error","error":e.to_string()})} } }
                    else {match active.take(){Some(s)=>match s.stop(at){Ok(m)=>{log(&m);m},Err(e)=>json!({"status":"error","error":e.to_string()})},None=>json!({"status":"idle"})}}
                },
                _=>json!({"status":"error","error":"unknown command"}),
            };
            if reply["status"]=="error" {log(&reply); notify("Dictation failed","Check the selected microphone or LiteFlow log.");}
            if reply["status"]=="empty" {
                let raw_saturated=reply["signal"]["raw_saturated_percent"].as_f64().unwrap_or(0.0);
                let rms=reply["signal"]["raw_rms_percent"].as_f64().unwrap_or(0.0);
                if raw_saturated>=0.1 || rms>35.0 {notify("No speech recognized — input overloaded or noisy","Reduce the microphone input level or select another source. No text inserted.");}
                else {notify("No speech recognized","No text was inserted. Check your microphone source.");}
            }
            if matches!(reply["status"].as_str(),Some("clipboard_only_focus_changed"|"clipboard_only_paste_failed")){notify("Transcript copied","Paste manually into the intended text field.");}
            let _=writeln!(c,"{reply}");
        }
        let capture_error=active.as_mut().and_then(|s|drain(&mut s.mic.rx,&mut s.d,&mut s.buf,false,&mut s.signal,s.gain).err());
        if let Some(e)=capture_error {
            active=None;log(&json!({"status":"error","error":e.to_string(),"engine":engine_name()}));
            notify("Dictation failed","Audio inference failed; no text inserted.");
        }
        thread::sleep(Duration::from_millis(if active.is_some(){4}else{15}));
    }
    Ok(())
}
fn client(cmd: &str) -> Result<()> {
    let t=Instant::now(); let mut c=UnixStream::connect(socket_path()?).context("Daemon is not running; start liteflow-rust daemon")?;
    c.set_read_timeout(Some(Duration::from_secs(15)))?; c.write_all(cmd.as_bytes())?; c.shutdown(std::net::Shutdown::Write)?;
    let mut response=String::new(); c.read_to_string(&mut response)?; let mut v: Value=serde_json::from_str(&response)?; v["client_roundtrip_ms"]=json!(ms(t.elapsed())); println!("{v}");
    if v["status"]=="error"{bail!("{}",v["error"]);}
    if v["status"]=="empty"{bail!("No speech recognized; no text pasted");}
    if cmd=="stop" && v["status"]=="idle"{bail!("No recording was active");}
    if matches!(v["status"].as_str(),Some("clipboard_only_focus_changed"|"clipboard_only_paste_failed")){bail!("Text is on the clipboard, but paste was not dispatched");}
    Ok(())
}
fn bench(files: &[String], threads: i32, paced: bool, repeats: usize) -> Result<()> {
    let t=Instant::now(); let r=recognizer(threads)?; let startup=ms(t.elapsed());
    let mut warm=Decode::new(&r,16000,Instant::now())?; warm.feed(&vec![0.0;16000])?; warm.finish()?; drop(warm);
    for rep in 0..repeats { for path in files {
        let w=Wave::read(path).ok_or_else(||anyhow!("Cannot read WAV: {path}"))?;
        let rate=w.sample_rate(); if rate<=0 || w.samples().is_empty(){bail!("Empty or invalid WAV: {path}");}
        let t=Instant::now(); let cpu=cpu_ms(); let mut d=Decode::new(&r,rate,t)?; let mut fed=0usize;
        let chunk_ms = env::var("LITEFLOW_BENCH_CHUNK_MS").unwrap_or_else(|_|"20".into()).parse::<usize>()?;
        if chunk_ms == 0 || chunk_ms > 120000 { bail!("Invalid benchmark chunk size"); }
        for chunk in w.samples().chunks((rate as usize * chunk_ms / 1000).max(1)) {
            fed+=chunk.len(); if paced { let due=Duration::from_secs_f64(fed as f64/rate as f64); if let Some(wait)=due.checked_sub(t.elapsed()){thread::sleep(wait);} }
            d.feed(chunk)?;
        }
        // Actual end of replay's audio timeline, including any decoder backlog.
        let stop=if paced{t+Duration::from_secs_f64(fed as f64/rate as f64)}else{Instant::now()};
        let first_before_stop=d.first.is_some(); d.finish()?; let final_ms=ms(stop.elapsed()); let mut m=d.metrics();
        m["first_text_before_finalize"]=json!(first_before_stop); m["event"]=json!("benchmark"); m["file"]=json!(path); m["repeat"]=json!(rep+1); m["threads"]=json!(threads); m["paced"]=json!(paced); m["model_load_ms"]=json!(startup); m["stop_to_raw_final_ms"]=json!(final_ms); m["process_cpu_ms"]=json!(cpu_ms()-cpu); m["session_wall_ms"]=json!(ms(t.elapsed())); m["text"]=json!(d.text); println!("{m}");
    }} Ok(())
}
fn probe(threads: i32, seconds: u64) -> Result<()> {
    if !(2..=30).contains(&seconds) {bail!("probe duration must be 2..30 seconds");}
    let r=recognizer(threads)?;
    let mut warm=Decode::new(&r,16000,Instant::now())?; warm.feed(&vec![0.0;16000])?; warm.finish()?; drop(warm);
    let mut mic=Mic::open()?;
    let mut audio=Vec::with_capacity(mic.rate as usize*seconds as usize); audio.append(&mut mic.initial);
    eprintln!("Speak now for {seconds} seconds: the quick brown fox jumps over the lazy dog. Say the sentence once, then remain quiet.");
    let t=Instant::now();
    while t.elapsed()<Duration::from_secs(seconds) {
        while let Ok(v)=mic.rx.pop(){audio.push(v);}
        thread::sleep(Duration::from_millis(5));
    }
    drop(mic.capture.take());
    while let Ok(v)=mic.rx.pop(){audio.push(v);}
    if mic.fault.load(Ordering::Relaxed)||audio.is_empty(){bail!("Microphone capture failed");}
    let mut any=false;
    for gain in [1.0,2.0,4.0,8.0] {
        let t=Instant::now(); let mut d=Decode::new(&r,mic.rate,t)?; let mut signal=Signal::default();
        let mut chunk=Vec::with_capacity((mic.rate as usize/50).max(1));
        for x in audio.chunks((mic.rate as usize/50).max(1)) {
            chunk.clear();chunk.extend_from_slice(x);signal.apply(&mut chunk,gain);d.feed(&chunk)?;
        }
        let first_before_stop=d.first.is_some(); let stop=Instant::now();d.finish()?;
        any|=!d.text.trim().is_empty();
        let mut m=d.metrics();m["event"]=json!("mic_probe");m["text"]=json!(d.text);m["signal"]=signal.metrics(gain);m["input_device"]=json!(mic.name);m["input_rate"]=json!(mic.rate);m["input_channels"]=json!(mic.channels);m["first_text_before_finalize"]=json!(first_before_stop);m["stop_to_raw_final_ms"]=json!(ms(stop.elapsed()));
        println!("{m}");
    }
    if !any {bail!("No speech recognized at any tested gain; check physical microphone/source and listen to a test recording");}
    Ok(())
}
// Exercises the full recognizer -> formatter -> desktop insertion path with
// an explicitly selected WAV, independently of the live microphone.
fn dictate_file(path: &str, threads: i32) -> Result<()> {
    let r=recognizer(threads)?;
    let w=Wave::read(path).context("Cannot read WAV")?;
    if w.sample_rate()<=0 || w.samples().is_empty(){bail!("Invalid WAV");}
    let mut d=Decode::new(&r,w.sample_rate(),Instant::now())?;
    for chunk in w.samples().chunks((w.sample_rate() as usize/50).max(1)){d.feed(chunk)?;}
    d.finish()?;
    let text=format_recognition(&d.text);
    if text.trim().is_empty(){bail!("No speech recognized; no text inserted");}
    eprintln!("Click the target text field within five seconds. LiteFlow will insert, not submit.");
    thread::sleep(Duration::from_secs(5));
    let target=window();
    let status=paste(&text,&target)?;
    println!("{}",json!({"status":status,"text":text}));
    if status!="paste_dispatched"{bail!("Transcript is on clipboard; paste manually");}
    Ok(())
}
fn main()->Result<()> {
    let a:Vec<String>=env::args().skip(1).collect(); let cmd=a.first().map(String::as_str).unwrap_or("help");
    let threads=env::var("LITEFLOW_THREADS").unwrap_or_else(|_|"1".into()).parse::<i32>()?;
    match cmd {
        #[cfg(feature="moonshine")]
        "model-manifest"=>{println!("{}",moonshine_rs::get_stt_dependencies("en",Some(ModelArch::TinyStreaming),false).map_err(|e|anyhow!("Moonshine manifest: {e}"))?);Ok(())},
        "daemon"=>daemon(threads),"toggle"|"start"|"stop"|"cancel"|"status"|"quit"=>client(cmd),
        "bench"=>{let mut paced=true;let mut repeats=1usize;let mut files=Vec::new();let mut i=1;while i<a.len(){match a[i].as_str(){"--fast"=>paced=false,"--repeat"=>{i+=1;repeats=a.get(i).context("Missing repeat count")?.parse()?;},s if s.starts_with('-')=>bail!("Unknown flag: {s}"),_=>files.push(a[i].clone())}i+=1;}if files.is_empty()||repeats==0{bail!("bench [--fast] [--repeat N] file.wav ...");}bench(&files,threads,paced,repeats)},
        "probe"=>probe(threads,a.get(1).map(|v|v.parse::<u64>()).transpose()?.unwrap_or(7)),
        "dictate-file"=>dictate_file(a.get(1).context("Usage: dictate-file file.wav")?,threads),
        "devices"=>{for d in cpal::default_host().input_devices()?{println!("{}",d.name()?);}Ok(())},
        _=>{println!("liteflow-rust daemon|toggle|start|stop|cancel|status|quit|devices|probe [seconds]|dictate-file file.wav|bench [--fast] [--repeat N] file.wav ...");Ok(())}
    }
}
#[cfg(test)]
mod tests { use super::*; #[test] fn punctuation(){assert_eq!(format_text("HELLO INSERT COMMA WORLD INSERT PERIOD NEXT"),"Hello, world. Next");} #[test] fn blank(){assert_eq!(format_text("  "),"");} #[test] fn new_line(){assert_eq!(format_text("FIRST INSERT NEW LINE SECOND"),"First\nSecond");} }

#[cfg(test)]
mod audio_tests { use super::*;
    #[test] fn stereo_phase_cancellation_avoided(){let a=[0.1,-0.8,0.2,-0.7];assert_eq!(channel_index(&a,2,&|x|x,None),1);assert_eq!(channel_index(&a,2,&|x|x,Some(0)),0);}
    #[test] fn gain_and_clipping(){let mut a=[0.1,-0.5,0.0];let mut s=Signal::default();s.apply(&mut a,4.0);assert!((a[0]-0.19).abs()<1e-6);assert!((a[1]+0.95).abs()<1e-6);assert_eq!(s.clipped,0);assert_eq!(s.count,3);assert_eq!(s.peak,0.5);assert_eq!(s.limited_samples,3);}
    #[test] fn loud_input_is_not_boosted(){let mut a=[1.0,-0.8,0.2];let mut s=Signal::default();s.apply(&mut a,4.0);assert_eq!(a,[1.0,-0.8,0.2]);assert_eq!(s.clipped,0);assert_eq!(s.raw_saturated,1);}
    #[test] fn quiet_input_preserves_configured_gain(){let mut a=[0.02,-0.1];let mut s=Signal::default();s.apply(&mut a,4.0);assert!((a[1]+0.4).abs()<1e-6);assert_eq!(s.limited_samples,0);}
    #[test] fn silence_stays_silent(){let mut a=[0.0;320];let mut s=Signal::default();s.apply(&mut a,8.0);assert_eq!(a,[0.0;320]);assert_eq!(s.clipped,0);}
}

#[cfg(test)]
mod pcm_tests {
    use super::*;
    #[test] fn pcm_preserves_stereo_channels_across_odd_reads() {
        let mut pcm=Pcm16Reader::default(); let mut samples=Vec::new();
        let bytes:Vec<u8>=[32767_i16,-32768,8192,-16384].iter().flat_map(|s|s.to_le_bytes()).collect();
        for chunk in bytes.chunks(3){pcm.read(chunk,2,|ch,v|samples.push((ch,v)));}
        assert_eq!(samples,vec![(0,32767.0/32768.0),(1,-1.0),(0,0.25),(1,-0.5)]);
    }
    #[test] fn pcm_mono_has_correct_signed_scale() {
        let mut pcm=Pcm16Reader::default(); let mut samples=Vec::new();
        pcm.read(&[0,128,0,0,255,127],1,|ch,v|samples.push((ch,v)));
        assert_eq!(samples,vec![(0,-1.0),(0,0.0),(0,32767.0/32768.0)]);
    }
}

#[cfg(all(test,feature="moonshine"))]
#[test]
fn preserves_native_punctuation_and_acronyms(){assert_eq!(format_recognition("CPU, GPU, and RAM."),"CPU, GPU, and RAM.");assert_eq!(format_recognition("CPU"),"CPU");}
