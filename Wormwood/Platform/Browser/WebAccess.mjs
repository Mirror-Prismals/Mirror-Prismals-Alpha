// Invoked only by the paid entry page. Offline project data is never removed.
export async function authorizeWebRuntime({fetcher=fetch,apiOrigin='https://api.prismals.net'}={}){
 const result=await fetcher(apiOrigin+'/web-access/ticket',{method:'POST',credentials:'include',signal:AbortSignal.timeout(12000)});
 if(result.status===401)return {allowed:false,reason:'sign-in'};
 if(result.status===403)return {allowed:false,reason:'purchase'};
 if(!result.ok)throw Error('Could not check your Mirror purchase. Please try again. Your local saves are unchanged.');
 const proof=await result.json();if(!/^[a-f0-9]{64}$/.test(proof.ticket))throw Error('Invalid access response.');
 const redeemed=await fetcher('/web-access/redeem',{method:'POST',credentials:'include',headers:{'Content-Type':'application/json'},body:JSON.stringify({ticket:proof.ticket}),signal:AbortSignal.timeout(12000)});
 if(!redeemed.ok)throw Error('Your access request expired. Please try again.');
 return {allowed:true};
}
