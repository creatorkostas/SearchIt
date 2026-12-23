(async () => {
  const wait = ms => new Promise(resolve => setTimeout(resolve,ms))
  const check = (v,reason) => {if(!v) throw Error(reason)}
  const until = async fn => {
    for(let i=0;i<100;i++){if(fn())return;await wait(100)}
    throw Error('Timed out waiting for '+fn)
  }
  try {
    await until(()=>active())
    const url='http://127.0.0.1:'+TEST_PORT+'/'
    check(urlFor('!gh rust').includes('github.com/search?q=rust'),'bang')
    const metrics={}
    const original=state.tabs.slice()
    for(let i=0;i<99;i++)state.tabs.push({...active(),id:++next,title:'Tab '+i})
    const start=performance.now()
    for(let i=0;i<100;i++)select(state.tabs[i].id)
    metrics.switch100=Math.round(performance.now()-start)
    state.tabs=original
    select(original[0].id)
    state.bookmarks=Array.from({length:10000},(_,i)=>['Search example '+i,'https://example.org/'+i])
    state.history=Array.from({length:2000},(_,i)=>['Past visit '+i,'https://example.net/'+i])
    const typed=performance.now()
    for(let i=0;i<60;i++){
      address.value=['search','visit','no such query','example','777'][i%5]
      address.oninput()
    }
    metrics.type60=Math.round(performance.now()-typed)
    state.bookmarks=[]
    state.history=[]
    focusAddress()
    address.value=url
    address.oninput()
    await wait(1000)
    check(document.activeElement===address && address.value===url,"keep focus and address while preparing")
    const enter=performance.now()
    address.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter'}))
    await until(()=>active().title==='Local fixture')
    metrics.enterAt=enter+performance.timeOrigin
    metrics.enterToTitle=Math.round(performance.now()-enter)
    check(active().ubo,'uBO extension not enabled')
    bookmark()
    check(state.bookmarks[0][1]===url,'bookmark')
    check(urlFor('rust lang')==='https://duckduckgo.com/?q=rust%20lang','search encoding')
    check(matches('fixture').length===1,'deduplicate bookmark and visit')
    focusAddress()
    address.value='fixture'
    address.oninput()
    address.dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowDown'}))
    check(panel.querySelector('.suggestion.primary')?.textContent.includes(url),'keyboard selection')
    address.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter'}))
    check(panel.hidden && active().url===url,'open selected URL')
    const first=state.active
    fresh(url+'two','testbox')
    await until(()=>active().title==='Local fixture')
    split()
    check(shown().length===2 && shown()[1].id===first,'split')
    glance(url+'peek')
    await until(()=>peek?.title==='Local fixture')
    dismiss()
    split()
    hibernate(state.tabs.find(t=>t.id===first))
    select(first)
    check(!active().sleep,'wake')
    space('Research')
    check(local().length===1 && active().space==='Research','workspace')
    space('Home')
    actions.Compact()
    check($('side').hidden,'compact')
    menu()
    check(panel.innerText.includes('Settings'),'menu')
    hide()
    await until(()=>active().ubo && active().title==='Local fixture')
    fresh(url+'same-container',active().container)
    await until(()=>active().ubo && active().title==='Local fixture')
    await wait(400)
    nav('ubo')
    await until(()=>/Dashboard/i.test(active().title))
    send('test',{result:JSON.stringify(metrics)})
  }catch(e){send('test',{result:String(e)+JSON.stringify(active())+panel.innerText.slice(0,90)})}
})()





