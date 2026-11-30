// TextDecoder deliberately rejects SharedArrayBuffer-backed views. Copy the
// bounded request before decoding; the worker owns that shared slot until ack.
export function readPluginPacket(shared,length){
 if(!Number.isInteger(length)||length<2||length>256*1024||length>shared.length)throw Error('Remote plug-in request too large');
 return JSON.parse(new TextDecoder().decode(new Uint8Array(shared.subarray(0,length))));
}
