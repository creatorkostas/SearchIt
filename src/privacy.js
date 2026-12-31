(() => {
  if (!/^https?:$/.test(location.protocol)) return
  const style = document.createElement('style')
  style.textContent = `
    ins.adsbygoogle,[id^="div-gpt-ad"] {display:none!important}
  `
  const apply = () => (document.head || document.documentElement).append(style)
  if (document.documentElement) apply()
  else document.addEventListener('DOMContentLoaded',apply,{once:true})
})()
