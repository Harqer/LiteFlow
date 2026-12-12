const $=id=>document.getElementById(id);
const status=$('status'), transcript=$('transcript');
const platform=navigator.userAgentData?.platform || navigator.platform || '';
const nativeLinux=/linux/i.test(platform)&&!/android|cros/i.test(navigator.userAgent);
$('platform-help').textContent=nativeLinux?'On Linux: use the native installer for system-wide dictation, or install the web app.':'Use the web app for local dictation in your browser. Native system-wide dictation is currently Linux-only.';
$('native-link').hidden=!nativeLinux;
let worker, phase='idle', recorder, stream, limit, installPrompt, generation=0;
const update=(next,message)=>{phase=next;status.textContent=message;$('load').disabled=!['idle','failed'].includes(phase);$('record').disabled=phase!=='ready';$('stop').disabled=phase!=='recording';$('cancel').disabled=!['requesting','recording'].includes(phase);};
const release=()=>{clearTimeout(limit);stream?.getTracks().forEach(t=>t.stop());stream=null;};
const fail=message=>{release();worker?.terminate();worker=null;update('failed',message+' Select Load speech model to retry.');};
$('load').onclick=()=>{update('loading','Downloading or loading speech model…');worker?.terminate();worker=new Worker('./asr-worker.js',{type:'module'});worker.onerror=()=>fail('Model runtime failed to load.');worker.onmessage=({data})=>{if(data.type==='progress'&&phase==='loading')status.textContent='Loading '+data.file+' '+Math.round(data.progress||0)+'%';if(data.type==='ready')update('ready','Ready. Start recording when you want to speak.');if(data.type==='result'){const text=data.text.trim();if(text)transcript.value+=(transcript.value?'\n':'')+text;update('ready',text?'Transcription complete.':'No speech recognized.');}if(data.type==='error')fail(data.message);};worker.postMessage({type:'load'});};
$('record').onclick=async()=>{
  const token=++generation;
  update('requesting','Allow microphone access.');
  try{
    const input=await navigator.mediaDevices.getUserMedia({audio:true});
    if(token!==generation||phase!=='requesting'){input.getTracks().forEach(t=>t.stop());return;}
    stream=input;let chunks=[];const rec=new MediaRecorder(input);recorder=rec;
    rec.ondataavailable=e=>{if(e.data.size)chunks.push(e.data);};
    rec.onerror=()=>{if(token!==generation)return;release();update('ready','Recording failed. Try again.');};
    rec.onstop=async()=>{
      if(token!==generation||recorder!==rec||phase!=='transcribing')return;release();
      let context;
      try{
        const blob=new Blob(chunks,{type:rec.mimeType});chunks=[];
        context=new AudioContext();
        const buffer=await context.decodeAudioData(await blob.arrayBuffer());
        const output=new OfflineAudioContext(1,Math.max(1,Math.ceil(buffer.duration*16000)),16000);
        const source=output.createBufferSource();source.buffer=buffer;source.connect(output.destination);source.start();
        const rendered=await output.startRendering(), audio=rendered.getChannelData(0).slice();
        worker.postMessage({type:'transcribe',audio},[audio.buffer]);
      }catch(error){update('ready','Audio could not be decoded: '+error.message);}
      finally{if(context)await context.close().catch(()=>{});}
    };
    rec.start();update('recording','Recording…');limit=setTimeout(()=>$('stop').click(),30000);
  }catch(error){if(token!==generation)return;release();if(token===generation&&phase==='requesting')update('ready','Microphone unavailable: '+error.message);}
};
$('stop').onclick=()=>{if(phase!=='recording')return;update('transcribing','Transcribing locally…');clearTimeout(limit);recorder.stop();release();};
$('cancel').onclick=()=>{generation++;update('ready','Recording cancelled.');if(recorder?.state==='recording')recorder.stop();release();};
document.addEventListener('visibilitychange',()=>{if(document.hidden&&['requesting','recording'].includes(phase))$('cancel').click();});
window.addEventListener('pagehide',()=>release());
async function copy(text){try{await navigator.clipboard.writeText(text);status.textContent='Copied.';}catch{status.textContent='Clipboard unavailable. Select and copy text manually.';}}
$('copy').onclick=()=>copy(transcript.value);$('clear').onclick=()=>{transcript.value='';};$('copy-command').onclick=()=>copy($('command').textContent);
window.addEventListener('beforeinstallprompt',e=>{e.preventDefault();installPrompt=e;});
$('install').onclick=async()=>{if(installPrompt){const p=installPrompt;installPrompt=null;await p.prompt();}else{$('install-help').textContent='Open your browser menu and choose Install app, Add to Home Screen, or on Safari use Share → Add to Home Screen, if available.';}};
if('serviceWorker' in navigator)navigator.serviceWorker.register('./sw.js').catch(()=>{$('install-help').textContent='Offline app shell unavailable; online use may still work.';});
