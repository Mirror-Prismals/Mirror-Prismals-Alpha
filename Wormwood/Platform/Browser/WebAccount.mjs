import {mountAccount} from './AccountUI.mjs';
export function installWebAccount({onChange=()=>{}}={}) {
 const panel=document.createElement('details');panel.className='web-account';
 const summary=document.createElement('summary');summary.textContent='Checking account…';panel.append(summary);
 const body=document.createElement('div');body.className='web-account-body';panel.append(body);document.body.append(panel);
 let observedAccount;
 const account=mountAccount(body,{showLibrary:false,onChange:state=>{
  summary.textContent=state.loading?'Checking account…':state.error?'Account check needs attention':state.account?'Signed in · '+state.account.slice(0,8)+'…'+state.account.slice(-6):'Relay account';
  if(!state.loading&&!state.error){if(observedAccount===null&&state.account)panel.open=false;observedAccount=state.account;}
  onChange(state);
 }});
 return {
  ...account,
  open(){panel.open=true;},
  async requireSignIn(){const state=await account.refresh();if(!state.account||state.error){panel.open=true;return false;}return true;},
 };
}
