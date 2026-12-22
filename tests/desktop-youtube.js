(async()=>{
 const delay=ms=>new Promise(r=>setTimeout(r,ms))
 const now=()=>performance.timeOrigin+performance.now()
 while(!active())await delay(20)
 for(const visit of ['first','repeat']){
   if(visit==='repeat')fresh()
   if(visit==='first'&&!QUICK)await delay(3000) // reading the window before typing
   focusAddress()
   address.value='https://www.youtube.com/'
   address.oninput()
   await delay(QUICK&&visit==='first'?100:1200)
   const start=now()
   address.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter'}))
   while(now()-start<30000){
     await delay(200)
     send('sample',{id:state.active,start,visit})
     if(window.measured===visit)break
   }
   if(window.measured!==visit)break
 }
 send('exit')
})()
