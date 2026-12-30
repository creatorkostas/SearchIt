import assert from 'node:assert/strict'
import {start} from './ui.mjs'
const app=await start(process.argv[2]||'target/debug/searchit.exe','tab-order-'+process.pid,{args:['--no-ubo']})
try{
 const {js}=app.shell
 const results=await js(`(()=>{
  const a=active(),tabs=[a]
  for(let i=0;i<4;i++){fresh();tabs.push(active())}
  const [first,other,pin,last,end]=tabs
  first.group=last.group='Work';pinTab(pin)
  select(pin.id)
  const key=k=>{receive(['key',k]);return tabs.indexOf(active())}
  const forward=[key('Tab'),key('Tab'),key('Tab'),key('Tab'),key('Tab')]
  const back=key('Shift+Tab')
  const numbers=['1','2','3','4','9'].map(key)
  state.folded[foldKey('Work')]=true;render()
  const folded=[first,last].every(t=>!tabRows.get(t).isConnected)
  key('2')
  const revealed=tabRows.get(first).isConnected&&!tabRows.get(last).isConnected
  key('Tab')
  const switched=!tabRows.get(first).isConnected&&tabRows.get(last).isConnected
  state.layout='horizontal';render()
  const strip=$('strip').contains(tabRows.get(last))&&!$('strip').contains(tabRows.get(first))
  delete state.folded[foldKey('Work')];render()
  const expanded=$('strip').contains(tabRows.get(first))
  return {forward,back,numbers,folded,revealed,switched,strip,expanded}
 })()`)
 assert.deepEqual(results,{forward:[0,3,1,4,2],back:4,numbers:[2,0,3,1,4],folded:true,revealed:true,switched:true,strip:true,expanded:true})
 console.log('Keyboard order matches pins and groups, including folded tabs and layout changes')
}finally{await app.stop()}
