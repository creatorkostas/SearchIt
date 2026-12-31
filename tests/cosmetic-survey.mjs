import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'
import assert from 'node:assert/strict'

// Insert descendants after their parent, then edit a deep descendant in the
// same batch. Large surveys must fit the message size limit.
const sent=[],rules=[]
let observer,work,scans=0
const element=(id,parentNode=null)=>({
 parentNode,isConnected:true,childElementCount:0,
 getAttribute:key=>key==='id'?id:'class-'+id,
 querySelectorAll(){scans++;return this.children}
})
const root=element('root'),middle=element('middle',root),inner=element('inner',middle)
root.children=[middle,inner,...Array.from({length:6500},(_,i)=>element('名字-'+i+'🌐',inner))]
inner.children=root.children.slice(2)
root.childElementCount=1
inner.childElementCount=inner.children.length
const host={sync:{searchit:{rules:()=>JSON.stringify({css:'',rules:[],calls:[],generic:true})}},searchit:{hide:async(url,text)=>{
 sent.push(text)
 return '[".ad"]'
}}}
const document={readyState:'complete',adoptedStyleSheets:[]}
const context={
 host,document,location:{href:'https://test.invalid/',protocol:'https:'},
 CSSStyleSheet:class{
  cssRules=[]
  replaceSync(){}
  insertRule(rule){rules.push(rule)}
 },
 MutationObserver:class{constructor(f){observer=f}observe(){}},
 addEventListener(){},setTimeout:f=>{work=f;return 1},
}
const source=readFileSync(new URL('../src/cosmetic.js',import.meta.url),'utf8')
runInNewContext(source.replace('/*HOST*/','host'),context)
const outside=element('outside')
observer([{type:'childList',addedNodes:[root,inner].map(e=>Object.assign(e,{nodeType:1}))},
 {type:'attributes',target:inner},{type:'attributes',target:outside}])
work()
await new Promise(setImmediate)
assert.equal(scans,1)
assert(sent.length>1&&sent.every(s=>Buffer.byteLength(s)<=128*1024))
const ids=sent.flatMap(s=>JSON.parse(s)[1])
assert.equal(ids.length,6504)
assert.equal(new Set(ids).size,ids.length)
assert(ids.includes('outside')&&ids.includes('名字-6499🌐'))
assert.equal(rules.length,1)
console.log('ok: one subtree scan, all',ids.length,'IDs delivered in',sent.length,'batches')
