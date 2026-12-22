(() => {
  if (!/^https?:$/.test(location.protocol)) return
  const style = document.createElement('style')
  style.textContent = `
    #onetrust-banner-sdk,#onetrust-consent-sdk,#CybotCookiebotDialog,.cc-window,
    #cookie-law-info-bar,.cookie-banner,.cookie-consent,#cookie-banner,
    #didomi-host,.qc-cmp2-container,ins.adsbygoogle,[id^="div-gpt-ad"] {display:none!important}
  `
  const apply = () => (document.head || document.documentElement).append(style)
  if (document.documentElement) apply()
  else document.addEventListener('DOMContentLoaded',apply,{once:true})
  // Reduce the precision of hardware attributes exposed to sites.
  for (const [k,v] of Object.entries({hardwareConcurrency:4,deviceMemory:4})) {
    try { Object.defineProperty(Navigator.prototype,k,{get:()=>v}) } catch {}
  }
})()
