// Pairing secrets remain in the fragment, never in server requests or storage.
export const MIRROR_WEB_DAW_ORIGIN='https://mirror.prismals.net';
const secretPattern=/^[a-f0-9]{48}$/;

export function parseLocalPairingLink(value,page){
 const url=new URL(value),owner=new URL(page);
 const localPreview=owner.protocol==='http:'&&owner.hostname==='127.0.0.1';
 if(!localPreview&&owner.origin!==MIRROR_WEB_DAW_ORIGIN)return null;
 if(url.protocol!=='http:'||url.hostname!=='127.0.0.1'||url.pathname!=='/'||url.search||url.username||url.password||
    (url.port!=='18749'&&!(localPreview&&owner.port==='8771'&&url.port==='18769'))||
    !secretPattern.test(url.hash.slice(1)))return null;
 return {token:url.hash.slice(1),directOrigin:localPreview?'':url.origin};
}

export function localPairingState(value){
 const url=new URL(value);
 const hosted=url.origin===MIRROR_WEB_DAW_ORIGIN;
 if(!hosted&&(url.protocol!=='http:'||url.hostname!=='127.0.0.1'))return null;
 const match=/^#local-host=([a-f0-9]{48})(&resume=1)?$/.exec(url.hash);
 if(!match)return null;
 return {link:'http://127.0.0.1:18749/#'+match[1],resume:!!match[2]&&
  (hosted?url.searchParams.has('host-session'):url.searchParams.get('local-preview')==='1')};
}
export function localContinuation(value,token){
 const url=new URL(value);
 const hosted=url.origin===MIRROR_WEB_DAW_ORIGIN;
 if(!secretPattern.test(token)||(!hosted&&(url.protocol!=='http:'||url.hostname!=='127.0.0.1')))return '';
 return 'local-host='+token+((hosted||url.searchParams.get('local-preview')==='1')?'&resume=1':'');
}
