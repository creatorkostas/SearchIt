// Packs the scriptlets and stand-in files of uBlock Origin for the built-in blocker.
// Usage: node scripts/ubo-resources.mjs <uBlock0.chromium folder> <.../ubo-resources.json>
import {readFileSync,readdirSync,writeFileSync} from 'node:fs'
import {join,resolve,extname} from 'node:path'
import {pathToFileURL} from 'node:url'
const [root,out]=process.argv.slice(2).map(p=>resolve(p))
const load=file=>import(pathToFileURL(join(root,'js',file)))
const {builtinScriptlets}=await load('resources/scriptlets.js')
const {default:files}=await load('redirect-resources.js')
const base64=x=>Buffer.from(x).toString('base64'),trusted=on=>on?{permission:1}:{}
// The filter library only decides which scriptlets a site gets, so it knows them as empty
// functions. Their code goes to every page as one script, together with what they depend on.
const usable=builtinScriptlets.filter(s=>!s.name.endsWith('.fn'))
const resources=usable.map(s=>({name:s.name,aliases:s.aliases||[],kind:{mime:'application/javascript'},content:base64(`function ${s.fn.name}(){}`),...trusted(s.requiresTrust)}))
const code=builtinScriptlets.map(s=>s.fn.toString()).join('\n')
const run=`const scriptlets={${usable.map(s=>s.fn.name).join()}}
for(const [name,args] of calls)try{scriptlets[name](...args)}catch{}`
new Function('calls','scriptletGlobals',code+run)([],{})
writeFileSync(out.replace('resources.json','scriptlets.js'),code+'\n'+run)
const mimes={'.js':'application/javascript','.gif':'image/gif','.png':'image/png','.mp3':'audio/mp3','.mp4':'video/mp4','.xml':'text/xml','.css':'text/css','.html':'text/html','.json':'application/json','.txt':'text/plain','':'text/plain'}
const present=new Set(readdirSync(join(root,'web_accessible_resources')))
for(const [name,{alias=[],params,requiresTrust}] of files){
 // A page with parameters only works inside the extension.
 if(params||!present.has(name))continue
 resources.push({name,aliases:[alias].flat(),kind:{mime:mimes[extname(name)]},content:base64(readFileSync(join(root,'web_accessible_resources',name))),...trusted(requiresTrust)})
}
const names=new Set(resources.map(r=>r.name)),known=new Set(builtinScriptlets.map(s=>s.name)),missing=builtinScriptlets.flatMap(s=>(s.dependencies||[]).filter(d=>!known.has(d)))
if(missing.length||!names.has('set-constant.js')||!names.has('noop.js'))throw Error('uBlock Origin changed its resources. Missing: '+missing)
writeFileSync(out,JSON.stringify(resources))
console.log(`${resources.length} resources`)
