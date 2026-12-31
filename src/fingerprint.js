(strict => {
  if (!/^https?:$/.test(location.protocol)) return
  const override = (proto, name, descriptor) => {
    const original = proto && Object.getOwnPropertyDescriptor(proto, name)
    if (original?.configurable) Object.defineProperty(proto, name, {...original, ...descriptor})
  }
  for (const name of ['hardwareConcurrency', 'deviceMemory']) {
    override(Navigator.prototype, name, {get: () => 4})
  }
  // Avoid initializing both WebGL bindings on pages that never use graphics.
  const protectedContexts = new WeakSet()
  function protectContext(context) {
    const proto = Object.getPrototypeOf(context)
    if (protectedContexts.has(proto)) return
    protectedContexts.add(proto)
    const {getExtension, getSupportedExtensions} = proto
    const debug = name => String(name).toLowerCase() === 'webgl_debug_renderer_info'
    override(proto, 'getExtension', {value(name) {
      return debug(name) ? null : getExtension.call(this, name)
    }})
    override(proto, 'getSupportedExtensions', {value() {
      return getSupportedExtensions.call(this)?.filter(name => !debug(name)) ?? null
    }})
    if (strict) override(proto, 'readPixels', {value: deny})
  }
  for (const type of [globalThis.HTMLCanvasElement, globalThis.OffscreenCanvas]) {
    const proto = type?.prototype
    if (!proto) continue
    const {getContext} = proto
    override(proto, 'getContext', {value(...args) {
      const context = getContext.apply(this, args)
      if (context && typeof context.getExtension === 'function') protectContext(context)
      return context
    }})
  }
  if (!strict) return
  function deny() {
    throw new DOMException('Readback blocked by fingerprint protection', 'SecurityError')
  }
  for (const [type, methods] of [
    ['HTMLCanvasElement', ['toDataURL', 'toBlob']],
    ['OffscreenCanvas', ['convertToBlob']],
    ['CanvasRenderingContext2D', ['getImageData']],
    ['OffscreenCanvasRenderingContext2D', ['getImageData']],
    ['AudioBuffer', ['getChannelData', 'copyFromChannel']],
    ['AnalyserNode', ['getFloatFrequencyData', 'getByteFrequencyData', 'getFloatTimeDomainData', 'getByteTimeDomainData']]
  ]) {
    for (const name of methods) override(globalThis[type]?.prototype, name, {value: deny})
  }
})(/*strict*/false)
