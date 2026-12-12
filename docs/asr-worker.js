import { pipeline, env } from 'https://cdn.jsdelivr.net/npm/@huggingface/transformers@4.2.0';
env.allowLocalModels=false;
env.useBrowserCache=true;
env.backends.onnx.wasm.numThreads=1;
let model=null;
self.onmessage=async({data})=>{
  try{
    if(data.type==='load'){
      model=await pipeline('automatic-speech-recognition','ysdede/parakeet-tdt-0.6b-v2-onnx-tfjs4',{device:'wasm',dtype:'int8',progress_callback:p=>{if(p.status==='progress')self.postMessage({type:'progress',file:p.file,progress:p.progress});}});
      self.postMessage({type:'ready'});
    }else if(data.type==='transcribe'){
      if(!model)throw Error('Model is not loaded.');
      const output=await model(data.audio);
      if(typeof output.text!=='string')throw Error('Unexpected model output.');
      self.postMessage({type:'result',text:output.text});
    }
  }catch(error){self.postMessage({type:'error',message:String(error?.message||error)});}
};