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
// functions. SearchIt gives each site the code of its own scriptlets and what they depend on.
const usable=builtinScriptlets.filter(s=>!s.name.endsWith('.fn'))
const resources=usable.map(s=>({name:s.name,aliases:s.aliases||[],kind:{mime:'application/javascript'},content:base64(`function ${s.fn.name}(){}`),...trusted(s.requiresTrust)}))
// Name, code and dependencies, in an order in which every one can run.
const byName=new Map(builtinScriptlets.map(s=>[s.name,s.fn.name]))
const code=builtinScriptlets.map(s=>[s.fn.name,s.fn.toString(),(s.dependencies||[]).map(d=>byName.get(d))])
new Function('scriptletGlobals',code.map(s=>s[1]).join('\n'))({})
writeFileSync(out.replace('resources.json','scriptlets.json'),JSON.stringify(code))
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
