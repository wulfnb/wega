// Wega contributors, 2026. Small members of `window`, `document`, `navigator` and the SVG
// elements, pointer capture, and the interface names that pages look for.
(() => {
  const host = __wega_call;
  const { list } = __wega_semantics;
  const fail = (name, message) => { throw new DOMException(message, name); };
  const members = (target, source) => {
    const all = Object.getOwnPropertyDescriptors(source);
    for (const key of Reflect.ownKeys(all)) Object.defineProperty(target, key, { ...all[key], configurable: true, enumerable: true });
  };
  const expose = (values) => {
    for (const [name, value] of Object.entries(values))
      if (!(name in globalThis)) Object.defineProperty(globalThis, name, { value, writable: true, configurable: true });
  };
  // A page may declare its own variable with any of these names.
  const replaceable = (name, get) => {
    if (Object.hasOwn(globalThis, name)) return;
    Object.defineProperty(globalThis, name, { configurable: true, enumerable: true, get,
      set(value) { Object.defineProperty(globalThis, name, { value, writable: true, configurable: true, enumerable: true }); } });
  };

  // ---- window ---------------------------------------------------------------------
  replaceable("outerWidth", () => innerWidth);
  replaceable("outerHeight", () => innerHeight);
  for (const name of ["screenX", "screenY", "screenLeft", "screenTop"]) replaceable(name, () => 0);
  replaceable("origin", () => location.origin);
  replaceable("closed", () => false);
  replaceable("status", () => "");
  replaceable("crossOriginIsolated", () => false);
  if (!("opener" in globalThis)) replaceable("opener", () => null);

  const token = {};
  // Wega has no pinch zoom, so the visual viewport is the layout viewport.
  class VisualViewport extends EventTarget {
    constructor(key) { super(); if (key !== token) throw new TypeError("Illegal constructor"); }
    get width() { return document.documentElement?.clientWidth || innerWidth; }
    get height() { return innerHeight; }
    get scale() { return 1; }
    get offsetLeft() { return 0; }
    get offsetTop() { return 0; }
    get pageLeft() { return scrollX; }
    get pageTop() { return scrollY; }
  }
  const viewport = new VisualViewport(token);
  for (const type of ["resize", "scroll"]) {
    let handler = null;
    Object.defineProperty(viewport, "on" + type, { configurable: true, enumerable: true, get: () => handler, set(value) {
      if (handler) viewport.removeEventListener(type, handler);
      handler = typeof value === "function" ? value : null;
      if (handler) viewport.addEventListener(type, handler);
    } });
  }
  addEventListener("resize", (event) => { if (event.target === globalThis) viewport.dispatchEvent(new Event("resize")); });
  replaceable("visualViewport", () => viewport);

  let restoration = "auto";
  Object.defineProperty(history, "scrollRestoration", { configurable: true, enumerable: true, get: () => restoration,
    set(value) { if (value === "auto" || value === "manual") restoration = value; } });

  // ---- navigator --------------------------------------------------------------------
  class PluginArray { get length() { return 0; } item() { return null; } namedItem() { return null; } refresh() {} [Symbol.iterator]() { return [][Symbol.iterator](); } }
  class MimeTypeArray { get length() { return 0; } item() { return null; } namedItem() { return null; } [Symbol.iterator]() { return [][Symbol.iterator](); } }
  const plugins = new PluginArray(), mimeTypes = new MimeTypeArray();
  for (const [name, value] of Object.entries({ plugins, mimeTypes, pdfViewerEnabled: false, doNotTrack: null, javaEnabled: () => false }))
    if (!(name in navigator)) Object.defineProperty(navigator, name, { configurable: true, enumerable: true, get: () => value });

  // ---- document ------------------------------------------------------------------------
  members(Document.prototype, {
    get doctype() { return [...this.childNodes].find((node) => node.nodeType === 10) ?? null; },
    get referrer() { return ""; },
    get lastModified() {
      const now = new Date(), two = (value) => String(value).padStart(2, "0");
      return `${two(now.getMonth() + 1)}/${two(now.getDate())}/${now.getFullYear()} ${two(now.getHours())}:${two(now.getMinutes())}:${two(now.getSeconds())}`;
    },
    get scrollingElement() { return this.documentElement; },
    get anchors() { return list(() => [...this.querySelectorAll("a[name]")], true); },
  });
  const createEvent = Document.prototype.createEvent;
  Document.prototype.createEvent = function (name) {
    const kind = { customevent: "CustomEvent", mouseevent: "MouseEvent", mouseevents: "MouseEvent", uievent: "UIEvent", uievents: "UIEvent",
      keyboardevent: "KeyboardEvent", focusevent: "FocusEvent", messageevent: "MessageEvent", hashchangeevent: "HashChangeEvent",
      compositionevent: "CompositionEvent", dragevent: "DragEvent", storageevent: "StorageEvent", beforeunloadevent: "BeforeUnloadEvent",
    }[String(name).toLowerCase()];
    if (!kind) return createEvent.call(this, name);
    return new globalThis[kind]("");
  };
  const init = (C, names) => function (type, bubbles, cancelable, ...values) {
    this.initEvent(type, bubbles, cancelable);
    names.forEach((name, index) => { if (name) Object.defineProperty(this, name, { value: values[index], configurable: true }); });
  };
  MouseEvent.prototype.initMouseEvent = init(MouseEvent, ["view", "detail", "screenX", "screenY", "clientX", "clientY", "ctrlKey", "altKey",
    "shiftKey", "metaKey", "button", "relatedTarget"]);
  UIEvent.prototype.initUIEvent = init(UIEvent, ["view", "detail"]);
  KeyboardEvent.prototype.initKeyboardEvent = init(KeyboardEvent, ["view", "key", "location", "ctrlKey", "altKey", "shiftKey", "metaKey"]);
  if (!CustomEvent.prototype.initCustomEvent) CustomEvent.prototype.initCustomEvent = init(CustomEvent, ["detail"]);

  // ---- Elements --------------------------------------------------------------------------
  members(Element.prototype, {
    webkitMatchesSelector(selector) { return this.matches(selector); },
    getHTML() { return this.innerHTML; },
    checkVisibility(options = {}) {
      if (!this.isConnected) return false;
      for (let at = this; at; at = at.parentElement) {
        const style = getComputedStyle(at);
        if (style.display === "none") return false;
        if ((options.opacityProperty || options.checkOpacity) && Number(style.opacity) === 0) return false;
      }
      return !(options.visibilityProperty || options.checkVisibilityCSS) || getComputedStyle(this).visibility === "visible";
    },
    setPointerCapture(id) {
      if (!active.has(Number(id))) fail("NotFoundError", "No pointer with this id is active");
      if (!this.isConnected) fail("InvalidStateError", "The element is not in the document");
      capture(Number(id), this);
    },
    releasePointerCapture(id) {
      if (!active.has(Number(id))) fail("NotFoundError", "No pointer with this id is active");
      if (captured.get(Number(id)) === this) capture(Number(id), null);
    },
    hasPointerCapture(id) { return captured.get(Number(id)) === this; },
  });
  // The pointers with a pressed button, and the element that gets all their events.
  const active = new Set(), captured = new Map();
  const capture = (id, element) => {
    const old = captured.get(id) ?? null;
    if (old === element) return;
    if (element) captured.set(id, element);
    else captured.delete(id);
    const tell = (target, type) => target?.isConnected && target.dispatchEvent(new PointerEvent(type, { pointerId: id, pointerType: "mouse", isPrimary: true, bubbles: true }));
    tell(old, "lostpointercapture");
    tell(element, "gotpointercapture");
  };
  const deliver = globalThis.__wega_native_event;
  const CAPTURED = ["pointermove", "pointerup", "pointercancel"];
  Object.defineProperty(globalThis, "__wega_native_event", { configurable: false, value: (type, id, options = {}) => {
    const pointer = options.pointerId ?? 1;
    if (type === "pointerdown") active.add(pointer);
    const holder = CAPTURED.includes(type) ? captured.get(pointer) : null;
    if (holder && !holder.isConnected) captured.delete(pointer);
    const result = deliver(type, holder?.isConnected ? holder._id : id, options);
    if (type === "pointerup" || type === "pointercancel") {
      capture(pointer, null);
      active.delete(pointer);
    }
    return result;
  } });

  // ---- SVG ------------------------------------------------------------------------------------
  const animated = (element, read, write) => Object.defineProperties({}, {
    baseVal: { enumerable: true, get: () => read(element), set: (value) => write(element, value) },
    animVal: { enumerable: true, get: () => read(element) },
  });
  const reference = ["http://www.w3.org/1999/xlink", "href"];
  members(SVGElement.prototype, {
    get className() {
      return animated(this, (e) => e.getAttribute("class") ?? "", (e, value) => e.setAttribute("class", String(value)));
    },
    get ownerSVGElement() { return this.parentElement?.closest("svg") ?? null; },
    get viewportElement() { return this.ownerSVGElement; },
  });
  for (const name of ["SVGAElement", "SVGUseElement", "SVGImageElement"])
    members(globalThis[name].prototype, {
      get href() {
        return animated(this, (e) => e.getAttribute("href") ?? e.getAttributeNS(...reference) ?? "", (e, value) => e.setAttribute("href", String(value)));
      },
    });
  members(SVGSVGElement.prototype, {
    get viewBox() {
      return animated(this, (e) => {
        const [x = 0, y = 0, width = 0, height = 0] = (e.getAttribute("viewBox") ?? "").split(/[\s,]+/).filter(Boolean).map(Number);
        return { x, y, width, height };
      }, () => {});
    },
  });

  // ---- Names of interfaces -----------------------------------------------------------------------
  // Pages test for these, patch their prototypes and use them with `instanceof`.
  const named = (name, object) => {
    if (!object || name in globalThis) return;
    const Interface = { [name]: function () { throw new TypeError("Illegal constructor"); } }[name];
    const above = Object.getPrototypeOf(object);
    Interface.prototype = above && above !== Object.prototype ? above : {};
    if (Interface.prototype !== above && Object.isExtensible(object)) Object.setPrototypeOf(object, Interface.prototype);
    expose({ [name]: Interface });
  };
  named("Navigator", navigator);
  named("History", history);
  named("Screen", screen);
  const event = (name, fields, Base = Event) => expose({ [name]: { [name]: class extends Base {
    constructor(type, options = {}) {
      super(type, options);
      for (const [key, initial] of Object.entries(fields)) Object.defineProperty(this, key, { value: options?.[key] ?? initial, configurable: true });
    }
  } }[name] });
  event("CompositionEvent", { data: "" }, UIEvent);
  event("PageTransitionEvent", { persisted: false });
  event("StorageEvent", { key: null, oldValue: null, newValue: null, url: "", storageArea: null });
  event("BeforeUnloadEvent", { returnValue: "" });
  event("MediaQueryListEvent", { media: "", matches: false });
  event("CloseEvent", { wasClean: false, code: 0, reason: "" });
  expose({ VisualViewport, PluginArray, MimeTypeArray });
})();
