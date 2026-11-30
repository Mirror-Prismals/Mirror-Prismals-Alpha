// File bytes remain on this origin; no upload endpoint is involved.
export function encodeWave(buffer){
 const channels=Math.min(buffer.numberOfChannels,2),frames=buffer.length;
 if(frames*channels*4>128*1024*1024)throw Error('Decoded audio exceeds the 128 MB import limit.');
 const bytes=new ArrayBuffer(44+frames*channels*4),v=new DataView(bytes);
 const text=(at,s)=>{for(let i=0;i<s.length;i++)v.setUint8(at+i,s.charCodeAt(i));};
 text(0,'RIFF');v.setUint32(4,bytes.byteLength-8,true);text(8,'WAVE');text(12,'fmt ');v.setUint32(16,16,true);v.setUint16(20,3,true);v.setUint16(22,channels,true);v.setUint32(24,buffer.sampleRate,true);v.setUint32(28,buffer.sampleRate*channels*4,true);v.setUint16(32,channels*4,true);v.setUint16(34,32,true);text(36,'data');v.setUint32(40,frames*channels*4,true);
 const data=Array.from({length:channels},(_,c)=>buffer.getChannelData(c));
 for(let i=0;i<frames;i++)for(let c=0;c<channels;c++)v.setFloat32(44+(i*channels+c)*4,Number.isFinite(data[c][i])?data[c][i]:0,true);
 return new Uint8Array(bytes);
}
export function openAudioImport({audio,saves}){
 if(document.querySelector('#audio-import'))return;
 const panel=document.createElement('section');panel.id='audio-import';panel.className='pause-menu';
 const card=document.createElement('div');card.className='pause-card';panel.append(card);
 const title=document.createElement('h2');title.textContent='Import audio';card.append(title);
 const status=document.createElement('p');status.textContent='Choose audio files. Files stay in this browser. After import, restart Mirror to refresh your library.';card.append(status);
 const input=document.createElement('input');input.type='file';input.accept='audio/*,.wav,.flac,.aiff,.aif,.mp3,.m4a';input.multiple=true;card.append(input);
 const close=document.createElement('button');close.textContent='Cancel';close.onclick=()=>panel.remove();card.append(close);
 input.onchange=async()=>{input.disabled=true;close.disabled=true;try{
  const files=Array.from(input.files);if(files.length>16)throw Error('Choose at most 16 audio files at a time.');
  let total=0;const batch=[];
  for(const file of files){if(file.size>64*1024*1024)throw Error('Each source file must be smaller than 64 MB.');status.textContent='Decoding '+file.name+'…';const decoded=await audio.context.decodeAudioData(await file.arrayBuffer());const bytes=encodeWave(decoded);total+=bytes.length;if(total>128*1024*1024)throw Error('This batch exceeds the 128 MB decoded import limit.');const name=file.name.replace(/\.[^.]*$/,'').replace(/[^a-zA-Z0-9 _-]/g,'_').slice(0,90)||'Audio';batch.push({path:'USER/USER_SAMPLES/'+name+'-'+crypto.randomUUID().slice(0,8)+'.wav',bytes});}
  await saves.write(batch);status.textContent='Imported '+batch.length+' file(s). Restart Mirror to find them in User Samples. Your saved project will be restored.';input.remove();close.textContent='Restart Mirror';close.onclick=()=>location.reload();
 }catch(e){status.textContent=String(e.message||e);input.disabled=false;}finally{close.disabled=false;}};
 document.body.append(panel);
}
