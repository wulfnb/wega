// Wega contributors, 2026. CSS Font Loading: `document.fonts` and `FontFace`.
// The engine downloads and registers the files (src/document/fonts.rs); this only shows
// their state. A `FontFace` of script is usable as soon as it has loaded, also before
// `document.fonts.add()`.
(() => {
  const host = __wega_call;
  const { classes: { EventTarget, Event } } = __wega_semantics;
  const later = globalThis.setTimeout;
  const key = {};
  const fail = (name, message) => { throw new DOMException(message, name); };
  const deferred = () => {
    const result = Promise.withResolvers();
    // `loaded` may reject without anybody asking for it.
    result.promise.catch(() => {});
    return result;
  };
  const DESCRIPTORS = { style: "normal", weight: "normal", stretch: "normal", unicodeRange: "U+0-10FFFF",
    featureSettings: "normal", variationSettings: "normal", display: "auto", ascentOverride: "normal",
    descentOverride: "normal", lineGapOverride: "normal" };
  const faces = new Map(); // engine number -> FontFace
  let settled; // the faces that finished since the set was last idle
  let fontSet, timer = 0;

  class FontFace {
    #family; #values = {}; #source = ""; #bytes; #status = "unloaded"; #done = deferred(); #rule = false;
    constructor(family, source, descriptors = {}) {
      if (family === key) { // an @font-face rule
        this.#rule = true;
        this.#family = source.family;
        Object.assign(this.#values, DESCRIPTORS, { weight: String(source.weight ?? "normal"), style: source.style ?? "normal" });
        this.#status = "loading";
        return;
      }
      if (arguments.length < 2) throw new TypeError("FontFace requires a family and a source");
      this.#family = String(family);
      for (const [name, initial] of Object.entries(DESCRIPTORS))
        this.#values[name] = descriptors?.[name] === undefined ? initial : String(descriptors[name]);
      if (source instanceof ArrayBuffer || ArrayBuffer.isView(source)) {
        this.#bytes = source instanceof ArrayBuffer ? new Uint8Array(source.slice(0))
          : new Uint8Array(source.buffer, source.byteOffset, source.byteLength).slice();
        this.load();
      } else {
        this.#source = String(source);
        if (!/\b(url|local)\(/i.test(this.#source)) {
          this.#status = "error";
          this.#done.reject(new DOMException("The font source is not valid", "SyntaxError"));
        }
      }
    }
    get family() { return this.#family; }
    set family(value) { this.#family = String(value); }
    get status() { return this.#status; }
    get loaded() { return this.#done.promise; }
    load() {
      if (this.#status !== "unloaded") return this.#done.promise;
      this.#status = "loading";
      const { weight, style } = this.#values;
      let id;
      if (this.#bytes) {
        let text = "";
        for (let at = 0; at < this.#bytes.length; at += 8192)
          text += String.fromCharCode(...this.#bytes.subarray(at, at + 8192));
        this.#bytes = undefined;
        id = host("fontData", this.#family, btoa(text), weight, style);
      } else {
        id = host("fontLoad", this.#family, this.#source, weight, style);
      }
      faces.set(Number(id), this);
      watch();
      return this.#done.promise;
    }
    static valuesOf(face) { return face.#values; }
    static isRule(face) { return face.#rule; }
    static finish(face, status) {
      if (face.#status !== "loading" || status === "loading") return false;
      face.#status = status;
      if (status === "loaded") face.#done.resolve(face);
      else face.#done.reject(new DOMException("The font could not be loaded", "NetworkError"));
      return true;
    }
  }
  const { valuesOf, isRule, finish } = FontFace;
  delete FontFace.valuesOf;
  delete FontFace.isRule;
  delete FontFace.finish;
  for (const name of Object.keys(DESCRIPTORS))
    Object.defineProperty(FontFace.prototype, name, { configurable: true, enumerable: true,
      get() { return valuesOf(this)[name]; }, set(value) { valuesOf(this)[name] = String(value); } });

  class FontFaceSetLoadEvent extends Event {
    #fontfaces;
    constructor(type, init = {}) { super(type, init); this.#fontfaces = Object.freeze([...(init.fontfaces ?? [])]); }
    get fontfaces() { return this.#fontfaces; }
  }

  // ---- document.fonts -----------------------------------------------------------
  const added = new Set();
  let ready = deferred(), idle = false;
  // ponytail: polls while something loads. Fonts that a page starts while the set is idle are
  // noticed at its next use of `document.fonts`, so a listener alone can miss them.
  const watch = () => { timer ||= later(() => { timer = 0; update(); }, 16); };
  function update() {
    const finished = [];
    let loading = false;
    host("fontList").forEach((entry, id) => {
      if (!faces.has(id) && !entry.script) faces.set(id, new FontFace(key, entry));
      const face = faces.get(id);
      if (!face) return;
      if (finish(face, entry.status)) finished.push(face);
      loading ||= face.status === "loading";
    });
    const start = loading && !settled;
    if (loading || finished.length) (settled ??= []).push(...finished);
    const busy = loading || document.readyState !== "complete";
    if (busy && idle) ready = deferred();
    idle = !busy;
    if (start) later(() => fire("loading", []), 0);
    if (busy) watch();
    if (!loading && settled) {
      const all = settled;
      settled = undefined;
      later(() => {
        fire("loadingdone", all.filter(face => face.status === "loaded"));
        const failed = all.filter(face => face.status === "error");
        if (failed.length) fire("loadingerror", failed);
      }, 0);
    }
    if (idle) ready.resolve(fontSet);
    return loading;
  }
  const fire = (type, fontfaces) => fontSet.dispatchEvent(new FontFaceSetLoadEvent(type, { fontfaces }));
  const members = () => {
    update();
    return [...new Set([...[...faces.values()].filter(isRule), ...added])];
  };
  // The faces of the set that the CSS `font` value asks for.
  function matching(font) {
    const { style } = document.createElement("span");
    style.font = String(font);
    if (!style.fontFamily || /^(inherit|initial|unset|revert|revert-layer)$/i.test(String(font).trim()))
      fail("SyntaxError", "The font value is not valid");
    const families = style.fontFamily.split(",").map(name => name.trim().replace(/^(["'])(.*)\1$/, "$2").toLowerCase());
    const number = weight => ({ normal: 400, bold: 700 })[weight] ?? (Number(weight) || 400);
    return families.flatMap(family => {
      const all = members().filter(face => face.family.replace(/^(["'])(.*)\1$/, "$2").toLowerCase() === family);
      const exact = all.filter(face => number(valuesOf(face).weight) === number(style.fontWeight)
        && valuesOf(face).style.split(" ")[0] === (style.fontStyle || "normal").split(" ")[0]);
      return exact.length ? exact : all;
    });
  }
  const handlers = new WeakMap();
  class FontFaceSet extends EventTarget {
    constructor(token) {
      if (token !== key) throw new TypeError("Illegal constructor");
      super();
    }
    get ready() { update(); return ready.promise; }
    get status() { return update() ? "loading" : "loaded"; }
    get size() { return members().length; }
    check(font) { return matching(font).every(face => face.status === "loaded"); }
    async load(font) { return Promise.all(matching(font).map(face => face.load())); }
    add(face) {
      if (!(face instanceof FontFace)) throw new TypeError("FontFaceSet.add requires a FontFace");
      if (isRule(face)) fail("InvalidModificationError", "An @font-face rule cannot be added");
      added.add(face);
      return this;
    }
    delete(face) { return added.delete(face); }
    clear() { added.clear(); }
    has(face) { return members().includes(face); }
    forEach(callback, self) { for (const face of members()) callback.call(self, face, face, this); }
    *entries() { for (const face of members()) yield [face, face]; }
    values() { return members().values(); }
    keys() { return this.values(); }
    [Symbol.iterator]() { return this.values(); }
  }
  for (const type of ["loading", "loadingdone", "loadingerror"])
    Object.defineProperty(FontFaceSet.prototype, "on" + type, { configurable: true, enumerable: true,
      get() { return handlers.get(this)?.[type]?.handler ?? null; },
      set(handler) {
        const own = handlers.get(this) ?? {};
        handlers.set(this, own);
        if (own[type]) this.removeEventListener(type, own[type].listener);
        delete own[type];
        if (typeof handler !== "function") return;
        own[type] = { handler, listener: event => handler.call(this, event) };
        this.addEventListener(type, own[type].listener);
      } });
  fontSet = new FontFaceSet(key);
  const page = document;
  Object.defineProperty(Document.prototype, "fonts", { configurable: true, enumerable: true,
    get() {
      if (this !== page) return null;
      update();
      return fontSet;
    } });
  for (const [name, value] of Object.entries({ FontFace, FontFaceSet, FontFaceSetLoadEvent }))
    Object.defineProperty(globalThis, name, { value, writable: true, configurable: true });
})();
