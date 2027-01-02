// Wega contributors, 2026. The members of the HTML element interfaces that mirror content
// attributes, and the form control API (HTML §4.10).
(() => {
  const host = __wega_call;
  const { list, options: optionList } = __wega_semantics;
  const XHTML = "http://www.w3.org/1999/xhtml";
  const fail = (name, message) => { throw new DOMException(message, name); };
  class FileList {
    item(index) { return this[index] ?? null; }
    [Symbol.iterator]() { return Array.prototype[Symbol.iterator].call(this); }
  }
  Object.defineProperty(globalThis, "FileList", { value: FileList, writable: true, configurable: true });
  const own = (C) => (typeof C === "string" ? globalThis[C] : C)?.prototype;
  const place = (target, key, descriptor) => {
    // Some members are already complete, and fixed, in semantics.js.
    if (Object.getOwnPropertyDescriptor(target, key)?.configurable !== false)
      Object.defineProperty(target, key, { ...descriptor, configurable: true, enumerable: true });
  };
  const define = (names, members) => {
    const all = Object.getOwnPropertyDescriptors(members);
    for (const name of [names].flat()) {
      const target = own(name);
      if (!target) continue;
      for (const key of Reflect.ownKeys(all))
        place(target, key, all[key]);
    }
  };

  // ---- Reflected attributes ------------------------------------------------------
  const accessor = (names, key, get, set) => {
    for (const name of [names].flat()) {
      const target = own(name);
      if (target) place(target, key, { get, set });
    }
  };
  const attributeOf = (key) => ({ htmlFor: "for", httpEquiv: "http-equiv", acceptCharset: "accept-charset", noValidate: "novalidate",
    defaultMuted: "muted", dateTime: "datetime", vAlign: "valign" })[key] || key.toLowerCase();
  const text = (names, keys) => {
    for (const key of keys.split(" ")) {
      const name = attributeOf(key);
      accessor(names, key, function () { return this.getAttribute(name) ?? ""; },
        function (value) { this.setAttribute(name, String(value)); });
    }
  };
  const flag = (names, keys) => {
    for (const key of keys.split(" ")) {
      const name = attributeOf(key);
      accessor(names, key, function () { return this.hasAttribute(name); },
        function (value) { this.toggleAttribute(name, !!value); });
    }
  };
  const address = (names, keys) => {
    for (const key of keys.split(" ")) {
      const name = attributeOf(key);
      accessor(names, key, function () {
        const value = this.getAttribute(name);
        if (value === null || (value === "" && name !== "href")) return "";
        try { return new URL(value, this.baseURI).href; } catch { return value; }
      }, function (value) { this.setAttribute(name, String(value)); });
    }
  };
  // One of `values`; without the attribute `missing`, for anything else `invalid`.
  const choice = (names, key, values, missing = "", invalid = missing) => {
    const name = attributeOf(key);
    accessor(names, key, function () {
      const value = this.getAttribute(name);
      if (value === null) return missing;
      const lower = value.toLowerCase();
      return values.includes(lower) ? lower : invalid;
    }, function (value) {
      if (value === null && missing === null) this.removeAttribute(name);
      else this.setAttribute(name, String(value));
    });
  };
  const integer = (value) => {
    const found = /^[\t\n\f\r ]*([-+]?\d+)/.exec(value ?? "");
    const number = found ? Number(found[1]) : NaN;
    return number >= -2147483648 && number <= 2147483647 ? number : NaN;
  };
  const whole = (names, key, missing, { min = -Infinity, zero = missing } = {}) => {
    const name = attributeOf(key);
    accessor(names, key, function () {
      const value = integer(this.getAttribute(name));
      return Number.isNaN(value) || value < min ? (value === 0 ? zero : missing) : value;
    }, function (value) {
      const number = Number(value) | 0;
      if (number < min) fail("IndexSizeError", `${key} must be at least ${min}`);
      this.setAttribute(name, String(number));
    });
  };

  const CONTROLS = ["HTMLInputElement", "HTMLTextAreaElement", "HTMLSelectElement", "HTMLButtonElement"];
  const BOTH = [HTMLElement, SVGElement];
  // These were on every element. Libraries recognise controls by `"value" in element`.
  for (const key of ["lang", "title", "dir", "rel", "target", "htmlFor", "placeholder", "value", "checked", "defaultChecked",
    "defaultValue", "selected", "selectedIndex", "options", "type", "files", "disabled", "name", "href", "src", "form"])
    delete Element.prototype[key];

  text(HTMLElement, "title lang accessKey");
  choice(HTMLElement, "dir", ["ltr", "rtl", "auto"]);
  define(Document, {
    get dir() { return this.documentElement?.dir ?? ""; },
    set dir(value) { if (this.documentElement) this.documentElement.dir = value; },
  });
  flag(HTMLElement, "hidden");
  flag(BOTH, "autofocus");
  choice(HTMLElement, "inputMode", ["none", "text", "tel", "url", "email", "numeric", "decimal", "search"]);
  choice(HTMLElement, "enterKeyHint", ["enter", "done", "go", "next", "previous", "search", "send"]);
  choice(HTMLElement, "autocapitalize", ["none", "sentences", "words", "characters"]);
  text(Element, "slot");
  const natural = (e) => ["button", "input", "select", "textarea", "iframe", "summary"].includes(e.localName) ||
    (["a", "area", "link"].includes(e.localName) && e.hasAttribute("href")) || e.isContentEditable === true;
  accessor(BOTH, "tabIndex", function () {
    const value = integer(this.getAttribute("tabindex"));
    return Number.isNaN(value) ? (natural(this) ? 0 : -1) : value;
  }, function (value) { this.setAttribute("tabindex", String(Number(value) | 0)); });
  // True or false as written; otherwise what the parent says, and at the top `initial`.
  const inherited = (key, yes, no, initial) => accessor(HTMLElement, key, function () {
    for (let at = this; at; at = at.parentElement) {
      const value = at.getAttribute(key)?.toLowerCase();
      if (value === yes || value === "") return true;
      if (value === no) return false;
    }
    return initial;
  }, function (value) { this.setAttribute(key, value ? yes : no); });
  inherited("spellcheck", "true", "false", true);
  inherited("translate", "yes", "no", true);
  accessor(HTMLElement, "draggable", function () {
    const value = this.getAttribute("draggable")?.toLowerCase();
    if (value === "true" || value === "false") return value === "true";
    return this.localName === "img" || (this.localName === "a" && this.hasAttribute("href"));
  }, function (value) { this.setAttribute("draggable", String(!!value)); });
  const nonces = new WeakMap();
  accessor(BOTH, "nonce", function () { return nonces.get(this) ?? this.getAttribute("nonce") ?? ""; },
    function (value) { nonces.set(this, String(value)); });

  // ARIA: null without the attribute.
  for (const key of ["role", "ariaAtomic", "ariaAutoComplete", "ariaBrailleLabel", "ariaBrailleRoleDescription", "ariaBusy",
    "ariaChecked", "ariaColCount", "ariaColIndex", "ariaColIndexText", "ariaColSpan", "ariaCurrent", "ariaDescription",
    "ariaDisabled", "ariaExpanded", "ariaHasPopup", "ariaHidden", "ariaInvalid", "ariaKeyShortcuts", "ariaLabel", "ariaLevel",
    "ariaLive", "ariaModal", "ariaMultiLine", "ariaMultiSelectable", "ariaOrientation", "ariaPlaceholder", "ariaPosInSet",
    "ariaPressed", "ariaReadOnly", "ariaRequired", "ariaRoleDescription", "ariaRowCount", "ariaRowIndex", "ariaRowIndexText",
    "ariaRowSpan", "ariaSelected", "ariaSetSize", "ariaSort", "ariaValueMax", "ariaValueMin", "ariaValueNow", "ariaValueText"]) {
    const name = key === "role" ? key : "aria-" + key.slice(4).toLowerCase();
    accessor(Element, key, function () { return this.getAttribute(name); }, function (value) {
      if (value == null) this.removeAttribute(name);
      else this.setAttribute(name, String(value));
    });
  }

  const LINKS = ["HTMLAnchorElement", "HTMLAreaElement"];
  address([...LINKS, "HTMLLinkElement", "HTMLBaseElement"], "href");
  text([...LINKS, "HTMLLinkElement", "HTMLFormElement"], "rel");
  text([...LINKS, "HTMLBaseElement", "HTMLFormElement", "HTMLLinkElement"], "target");
  text(LINKS, "download ping");
  text(["HTMLAnchorElement", "HTMLLinkElement"], "hreflang type");
  text("HTMLAreaElement", "alt coords shape");
  text("HTMLLinkElement", "integrity as");
  const POLICIES = ["no-referrer", "no-referrer-when-downgrade", "same-origin", "origin", "strict-origin", "origin-when-cross-origin",
    "strict-origin-when-cross-origin", "unsafe-url"];
  choice([...LINKS, "HTMLLinkElement", "HTMLImageElement", "HTMLScriptElement"], "referrerPolicy", POLICIES);
  choice(["HTMLLinkElement", "HTMLImageElement", "HTMLMediaElement", "HTMLScriptElement"], "crossOrigin",
    ["anonymous", "use-credentials"], null, "anonymous");
  choice(["HTMLLinkElement", "HTMLImageElement", "HTMLScriptElement"], "fetchPriority", ["high", "low", "auto"], "auto");
  define("HTMLAnchorElement", {
    get text() { return this.textContent; },
    set text(value) { this.textContent = value; },
  });
  for (const key of ["protocol", "username", "password", "host", "hostname", "port", "pathname", "search", "hash", "origin"])
    for (const name of LINKS)
      accessor(name, key, function () {
        try { return new URL(this.href)[key]; } catch { return key === "protocol" ? ":" : ""; }
      }, key === "origin" ? undefined : function (value) {
        try { const url = new URL(this.href); url[key] = String(value); this.href = url.href; } catch {}
      });
  // `String(link)` is its address.
  for (const name of LINKS)
    Object.defineProperty(own(name), "toString", { value: function toString() { return this.href; }, writable: true, configurable: true, enumerable: true });

  text("HTMLMetaElement", "name content httpEquiv media scheme");
  text("HTMLMapElement", "name");
  text("HTMLParamElement", "name value");
  text(["HTMLStyleElement", "HTMLSourceElement", "HTMLEmbedElement", "HTMLObjectElement", "HTMLUListElement", "HTMLOListElement", "HTMLLIElement"], "type");
  text(["HTMLEmbedElement", "HTMLObjectElement"], "name width height");
  text("HTMLObjectElement", "useMap");
  address("HTMLObjectElement", "data");
  address(["HTMLEmbedElement", "HTMLSourceElement", "HTMLTrackElement", "HTMLFrameElement", "HTMLIFrameElement"], "src");
  text("HTMLSourceElement", "srcset sizes media");
  whole("HTMLSourceElement", "width", 0, { min: 0 });
  whole("HTMLSourceElement", "height", 0, { min: 0 });
  text("HTMLTrackElement", "srclang label");
  flag("HTMLTrackElement", "default");
  choice("HTMLTrackElement", "kind", ["subtitles", "captions", "descriptions", "chapters", "metadata"], "subtitles", "metadata");
  text(["HTMLModElement", "HTMLTimeElement"], "dateTime");
  address(["HTMLModElement", "HTMLQuoteElement"], "cite");
  text("HTMLDataElement", "value");
  flag("HTMLOListElement", "reversed");
  whole("HTMLOListElement", "start", 1);
  whole("HTMLLIElement", "value", 0);
  text("HTMLDetailsElement", "name");
  text("HTMLFontElement", "color face size");
  text("HTMLBodyElement", "bgColor text link aLink vLink background");
  text(["HTMLTableCellElement"], "headers abbr");
  choice("HTMLTableCellElement", "scope", ["row", "col", "rowgroup", "colgroup"]);
  text(["HTMLTableElement", "HTMLTableRowElement", "HTMLTableCellElement", "HTMLTableSectionElement", "HTMLDivElement", "HTMLParagraphElement",
    "HTMLHeadingElement", "HTMLHRElement", "HTMLTableColElement", "HTMLImageElement", "HTMLIFrameElement"], "align");
  text(["HTMLTableElement", "HTMLTableCellElement", "HTMLTableColElement", "HTMLHRElement"], "width");
  text(["HTMLTableElement", "HTMLTableRowElement", "HTMLTableCellElement"], "bgColor");
  text(["HTMLTableRowElement", "HTMLTableCellElement", "HTMLTableSectionElement", "HTMLTableColElement"], "vAlign");
  text("HTMLTableElement", "border cellPadding cellSpacing summary frame rules");
  text("HTMLScriptElement", "type charset event");
  HTMLScriptElement.supports ??= (type) => type === "classic" || type === "module";
  text("HTMLSlotElement", "name");
  text(["HTMLIFrameElement", "HTMLFrameElement"], "name scrolling frameBorder marginWidth marginHeight");
  flag("HTMLIFrameElement", "allowFullscreen");

  // ---- Images and media ------------------------------------------------------------
  const imageSource = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, "src");
  define("HTMLImageElement", {
    get src() {
      const value = this.getAttribute("src");
      if (!value) return "";
      try { return new URL(value, this.baseURI).href; } catch { return value; }
    },
    set src(value) { imageSource.set.call(this, value); },
    get currentSrc() { return this.src; },
    get width() { return this.isConnected && this.offsetWidth ? this.offsetWidth : integer(this.getAttribute("width")) || this.naturalWidth; },
    set width(value) { this.setAttribute("width", String(Number(value) >>> 0)); },
    get height() { return this.isConnected && this.offsetHeight ? this.offsetHeight : integer(this.getAttribute("height")) || this.naturalHeight; },
    set height(value) { this.setAttribute("height", String(Number(value) >>> 0)); },
    get x() { return Math.round(this.getBoundingClientRect().x); },
    get y() { return Math.round(this.getBoundingClientRect().y); },
    // Resolves when the picture can be shown.
    decode() {
      const broken = () => new DOMException("The source image cannot be decoded", "EncodingError");
      return new Promise((resolve, reject) => {
        const finish = () => (this.naturalWidth || /\.svg\b|^data:image\/svg/.test(this.src) ? resolve() : reject(broken()));
        if (!this.src) reject(broken());
        else if (this.complete) finish();
        else {
          this.addEventListener("load", () => resolve(), { once: true });
          this.addEventListener("error", () => reject(broken()), { once: true });
        }
      });
    },
  });
  text("HTMLImageElement", "alt srcset sizes useMap name border");
  address("HTMLImageElement", "longDesc lowsrc");
  flag("HTMLImageElement", "isMap");
  whole("HTMLImageElement", "hspace", 0);
  whole("HTMLImageElement", "vspace", 0);
  choice("HTMLImageElement", "loading", ["lazy", "eager"], "eager");
  choice("HTMLImageElement", "decoding", ["sync", "async", "auto"], "auto");

  const mediaSource = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, "src");
  define("HTMLMediaElement", {
    get src() {
      const value = mediaSource.get.call(this);
      try { return value && new URL(value, this.baseURI).href; } catch { return value; }
    },
    set src(value) { mediaSource.set.call(this, value); },
  });

  // ---- Forms -------------------------------------------------------------------------
  const LISTED = [...CONTROLS, "HTMLFieldSetElement", "HTMLOutputElement", "HTMLObjectElement"];
  const formOwner = (control) => {
    const id = control.getAttribute("form");
    if (id === null) return control.closest("form");
    const owner = id && control.isConnected ? control.getRootNode().getElementById?.(id) : null;
    return owner?.localName === "form" ? owner : null;
  };
  define([...LISTED, "HTMLLabelElement", "HTMLLegendElement"], { get form() { return formOwner(this); } });
  define("HTMLLabelElement", { get form() { return this.control ? formOwner(this.control) : null; } });
  define("HTMLLegendElement", { get form() { return this.parentElement?.localName === "fieldset" ? this.parentElement.form : null; } });
  text([...LISTED, "HTMLFormElement"], "name");
  flag([...CONTROLS, "HTMLFieldSetElement", "HTMLOptGroupElement", "HTMLOptionElement"], "disabled");
  text("HTMLOptGroupElement", "label");
  text(["HTMLLabelElement", "HTMLOutputElement"], "htmlFor");
  flag("HTMLFormElement", "noValidate");
  text("HTMLFormElement", "acceptCharset");
  choice("HTMLFormElement", "method", ["get", "post", "dialog"], "get");
  const ENCODINGS = ["application/x-www-form-urlencoded", "multipart/form-data", "text/plain"];
  choice("HTMLFormElement", "enctype", ENCODINGS, ENCODINGS[0]);
  Object.defineProperty(HTMLFormElement.prototype, "encoding", Object.getOwnPropertyDescriptor(HTMLFormElement.prototype, "enctype"));
  choice("HTMLFormElement", "autocomplete", ["on", "off"], "on");
  const SUBMITTERS = ["HTMLInputElement", "HTMLButtonElement"];
  define(SUBMITTERS, {
    get formAction() { const value = this.getAttribute("formaction"); return value ? new URL(value, this.baseURI).href : this.ownerDocument.URL; },
    set formAction(value) { this.setAttribute("formaction", String(value)); },
  });
  choice(SUBMITTERS, "formMethod", ["get", "post", "dialog"], "", "get");
  choice(SUBMITTERS, "formEnctype", ENCODINGS, "", ENCODINGS[0]);
  flag(SUBMITTERS, "formNoValidate");
  text(SUBMITTERS, "formTarget");
  define("HTMLFieldSetElement", {
    get type() { return "fieldset"; },
    get elements() { return list(() => [...this.querySelectorAll("button,fieldset,input,object,output,select,textarea")], true); },
  });

  // Labels.
  const labelable = (e) => e.namespaceURI === XHTML && (["button", "meter", "output", "progress", "select", "textarea"].includes(e.localName) ||
    (e.localName === "input" && e.type !== "hidden"));
  define("HTMLLabelElement", {
    get control() {
      const id = this.getAttribute("for");
      const found = id === null ? [...this.querySelectorAll("*")].find(labelable) : id ? this.getRootNode().getElementById?.(id) : null;
      return found && labelable(found) ? found : null;
    },
  });
  define([...CONTROLS, "HTMLMeterElement", "HTMLOutputElement", "HTMLProgressElement"], {
    get labels() {
      if (!labelable(this)) return null;
      return list(() => [...this.getRootNode().querySelectorAll?.("label") ?? []].filter((label) => label.control === this), false, null, true);
    },
  });

  // ---- The value of an input -----------------------------------------------------------
  const TYPES = ["hidden", "text", "search", "tel", "url", "email", "password", "date", "month", "week", "time", "datetime-local",
    "number", "range", "color", "checkbox", "radio", "file", "submit", "image", "reset", "button"];
  const BUTTONS = ["hidden", "submit", "image", "reset", "button"];
  const NUMBER = /^-?(\d+(\.\d+)?|\.\d+)([eE][-+]?\d+)?$/;
  const DAY = 86400000;
  const number = (value) => (value !== null && value !== undefined && NUMBER.test(value) ? Number(value) : NaN);
  const two = (value, width = 2) => String(value).padStart(width, "0");
  const day = (value) => {
    const found = /^(\d{4,6})-(\d\d)-(\d\d)$/.exec(value);
    if (!found || !Number(found[1])) return NaN;
    const date = new Date(0);
    date.setUTCFullYear(found[1], found[2] - 1, found[3]);
    return date.getUTCMonth() === found[2] - 1 && date.getUTCDate() === Number(found[3]) ? date.getTime() : NaN;
  };
  const clock = (value) => {
    const found = /^([01]\d|2[0-3]):([0-5]\d)(?::([0-5]\d)(?:\.(\d{1,3}))?)?$/.exec(value);
    return found ? ((found[1] * 60 + Number(found[2])) * 60 + Number(found[3] ?? 0)) * 1000 + Number((found[4] ?? "0").padEnd(3, "0")) : NaN;
  };
  const showDay = (time) => { const date = new Date(time); return `${two(date.getUTCFullYear(), 4)}-${two(date.getUTCMonth() + 1)}-${two(date.getUTCDate())}`; };
  const showClock = (time) => {
    const ms = ((time % DAY) + DAY) % DAY, rest = ms % 60000;
    const short = `${two(Math.floor(ms / 3600000))}:${two(Math.floor(ms / 60000) % 60)}`;
    return rest ? `${short}:${two(Math.floor(rest / 1000))}${rest % 1000 ? "." + two(rest % 1000, 3).replace(/0+$/, "") : ""}` : short;
  };
  // Monday of the first week of a year, which is the week with 4 January.
  const firstWeek = (year) => { const fourth = day(`${two(year, 4)}-01-04`); return fourth - ((new Date(fourth).getUTCDay() + 6) % 7) * DAY; };
  const KINDS = {
    number: { read: number, show: String, step: 1 },
    range: { read: number, show: String, step: 1 },
    date: { read: day, show: showDay, step: 1, unit: DAY, date: true },
    month: {
      read: (value) => { const time = day(value + "-01"); return Number.isNaN(time) ? NaN : (new Date(time).getUTCFullYear() - 1970) * 12 + new Date(time).getUTCMonth(); },
      show: (months) => `${two(1970 + Math.floor(months / 12), 4)}-${two((((months % 12) + 12) % 12) + 1)}`, step: 1, date: true,
      toDate: (months) => new Date(Date.UTC(1970, months, 1)), fromDate: (date) => (date.getUTCFullYear() - 1970) * 12 + date.getUTCMonth(),
    },
    week: {
      read: (value) => {
        const found = /^(\d{4,6})-W(\d\d)$/.exec(value), year = Number(found?.[1]), week = Number(found?.[2]);
        if (!found || !year || !week) return NaN;
        const time = firstWeek(year) + (week - 1) * 7 * DAY;
        return time < firstWeek(year + 1) ? time : NaN;
      },
      show: (time) => {
        const year = new Date(time + 3 * DAY).getUTCFullYear();
        return `${two(year, 4)}-W${two(Math.floor((time - firstWeek(year)) / (7 * DAY)) + 1)}`;
      }, step: 1, unit: 7 * DAY, date: true, base: -3 * DAY,
    },
    time: { read: clock, show: showClock, step: 60, unit: 1000, date: true },
    "datetime-local": {
      read: (value) => { const [date, time, rest] = value.split(/[T ]/); return rest === undefined && time ? day(date) + clock(time) : NaN; },
      show: (time) => `${showDay(time)}T${showClock(time)}`, step: 60, unit: 1000,
    },
  };
  const stepOf = (input, kind) => {
    const written = input.getAttribute("step");
    if (written?.toLowerCase() === "any") return null;
    const step = number(written);
    return (step > 0 ? step : kind.step) * (kind.unit ?? 1);
  };
  const limits = (input, kind) => {
    const range = input.type === "range";
    const read = (name, fallback) => { const value = kind.read(input.getAttribute(name) ?? ""); return Number.isNaN(value) ? fallback : value; };
    return [read("min", range ? 0 : NaN), read("max", range ? 100 : NaN)];
  };
  // Steps count from `min`, else from the value that the page was written with.
  const baseOf = (input, kind) => {
    const min = kind.read(input.getAttribute("min") ?? "");
    if (!Number.isNaN(min)) return min;
    const value = kind.read(input.getAttribute("value") ?? "");
    return Number.isNaN(value) ? kind.base ?? 0 : value;
  };
  const tidy = (value) => Number(value.toPrecision(15));
  const lines = (value) => value.replace(/[\r\n]+/g, "");
  const trimmed = (value) => value.replace(/^[\t\n\f\r ]+|[\t\n\f\r ]+$/g, "");
  function sanitize(input, value) {
    const type = input.type, kind = KINDS[type];
    switch (type) {
      case "text": case "search": case "tel": case "password": return lines(value);
      case "url": return trimmed(lines(value));
      case "email": return input.multiple ? value.split(",").map(trimmed).join(",") : trimmed(lines(value));
      case "color": return /^#[0-9a-f]{6}$/i.test(value) ? value.toLowerCase() : "#000000";
      case "range": {
        const [min, max] = limits(input, kind), step = stepOf(input, kind);
        let result = number(value);
        if (Number.isNaN(result)) result = max < min ? min : min + (max - min) / 2;
        else if (result >= min && result <= max && (step === null || Number.isInteger(tidy((result - min) / step)))) return value;
        result = Math.max(min, Math.min(Math.max(min, max), result));
        if (step !== null) {
          const base = baseOf(input, kind);
          let near = base + Math.round(tidy((result - base) / step)) * step;
          if (near > max) near -= step;
          if (near >= min) result = tidy(near);
        }
        return String(result);
      }
      case "datetime-local": {
        const time = kind.read(value);
        return Number.isNaN(time) ? "" : kind.show(time);
      }
      default: return kind && Number.isNaN(kind.read(value)) ? "" : value;
    }
  }
  choice("HTMLInputElement", "type", TYPES, "text");
  define("HTMLInputElement", {
    get value() {
      const type = this.type;
      if (BUTTONS.includes(type)) return this.getAttribute("value") ?? "";
      if (type === "checkbox" || type === "radio") return this.getAttribute("value") ?? "on";
      if (type === "file") return this._files?.length ? "C:\\fakepath\\" + this._files[0].name : "";
      return sanitize(this, host("inputValue", this._id) ?? "");
    },
    set value(value) {
      value = value === null ? "" : String(value);
      const type = this.type;
      if (BUTTONS.includes(type) || type === "checkbox" || type === "radio") this.setAttribute("value", value);
      else if (type === "file") {
        if (value) fail("InvalidStateError", "The value of a file input can only be emptied");
        this._files = [];
        this.removeAttribute("value");
        host("clearFiles", this._id);
      } else host("setInputValue", this._id, sanitize(this, value));
    },
    get checked() { return host("checked", this._id); },
    set checked(value) { host("setChecked", this._id, String(!!value)); },
    get files() {
      if (this.type !== "file") return null;
      const files = this._files || [];
      return Object.assign(Object.create(FileList.prototype), files, { length: files.length });
    },
    set files(value) { if (value) this._files = [...value]; },
    get indeterminate() { return this._indeterminate === true; },
    set indeterminate(value) { Object.defineProperty(this, "_indeterminate", { value: !!value, writable: true, configurable: true }); },
    get valueAsNumber() {
      const kind = KINDS[this.type];
      return kind ? kind.read(this.value) : NaN;
    },
    set valueAsNumber(value) {
      const kind = KINDS[this.type];
      value = Number(value);
      if (Math.abs(value) === Infinity) throw new TypeError("valueAsNumber must be finite");
      if (!kind) fail("InvalidStateError", "This input has no number");
      this.value = Number.isNaN(value) ? "" : kind.show(value);
    },
    get valueAsDate() {
      const kind = KINDS[this.type], value = kind?.date ? kind.read(this.value) : NaN;
      return Number.isNaN(value) ? null : kind.toDate ? kind.toDate(value) : new Date(value);
    },
    set valueAsDate(value) {
      const kind = KINDS[this.type];
      if (!kind?.date) fail("InvalidStateError", "This input has no date");
      if (value !== null && !(value instanceof Date)) throw new TypeError("valueAsDate must be a Date or null");
      this.value = value === null || Number.isNaN(value.getTime()) ? "" : kind.show(kind.fromDate ? kind.fromDate(value) : value.getTime());
    },
    stepUp(count = 1) { move(this, Number(count) | 0); },
    stepDown(count = 1) { move(this, -(Number(count) | 0)); },
    get width() { return this.type === "image" ? this.offsetWidth : 0; },
    set width(value) { this.setAttribute("width", String(Number(value) >>> 0)); },
    get height() { return this.type === "image" ? this.offsetHeight : 0; },
    set height(value) { this.setAttribute("height", String(Number(value) >>> 0)); },
    get list() {
      const found = this.hasAttribute("list") ? this.getRootNode().getElementById?.(this.getAttribute("list")) : null;
      return found?.localName === "datalist" ? found : null;
    },
  });
  function move(input, count) {
    const kind = KINDS[input.type], step = kind ? stepOf(input, kind) : null;
    if (step === null) fail("InvalidStateError", "This input has no steps");
    const [min, max] = limits(input, kind), base = baseOf(input, kind);
    if (min > max) return;
    const old = kind.read(input.value), from = Number.isNaN(old) ? 0 : old;
    const steps = tidy((from - base) / step);
    // A value between two steps goes to the next one first.
    let value = Number.isInteger(steps) || !count ? from + count * step
      : base + (count > 0 ? Math.ceil(steps) + count - 1 : Math.floor(steps) + count + 1) * step;
    if (value < min) value = min;
    if (value > max) value = base + Math.floor(tidy((max - base) / step)) * step;
    if (count && (count > 0) !== (value > from) && value !== from) return;
    input.value = kind.show(tidy(value));
  }
  flag("HTMLInputElement", "required multiple");
  accessor("HTMLInputElement", "defaultChecked", function () { return this.hasAttribute("checked"); },
    function (value) { this.toggleAttribute("checked", !!value); });
  accessor("HTMLInputElement", "defaultValue", function () { return this.getAttribute("value") ?? ""; },
    function (value) { this.setAttribute("value", String(value)); });
  text("HTMLInputElement", "accept alt dirName max min pattern step useMap align");
  address("HTMLInputElement", "src");
  text(["HTMLInputElement", "HTMLTextAreaElement"], "placeholder");
  text([...CONTROLS.slice(0, 3)], "autocomplete");
  flag(["HTMLInputElement", "HTMLTextAreaElement"], "readOnly");
  for (const key of ["maxLength", "minLength"]) whole(["HTMLInputElement", "HTMLTextAreaElement"], key, -1, { min: 0 });
  whole("HTMLInputElement", "size", 20, { min: 1 });

  define("HTMLTextAreaElement", {
    get type() { return "textarea"; },
    get value() { return host("inputValue", this._id).replace(/\r\n?/g, "\n"); },
    set value(value) { host("setInputValue", this._id, value === null ? "" : String(value).replace(/\r\n?/g, "\n")); },
    get defaultValue() { return this.textContent; },
    set defaultValue(value) { this.textContent = String(value); },
    get textLength() { return this.value.length; },
  });
  flag("HTMLTextAreaElement", "required");
  text("HTMLTextAreaElement", "wrap dirName");
  whole("HTMLTextAreaElement", "rows", 2, { min: 1 });
  whole("HTMLTextAreaElement", "cols", 20, { min: 1 });

  const SELECTABLE = ["text", "search", "url", "tel", "password", "textarea"];
  const directions = new WeakMap();
  const nativeRange = HTMLInputElement.prototype.setSelectionRange;
  const selectable = (field) => { if (!SELECTABLE.includes(field.type)) fail("InvalidStateError", `An input of type ${field.type} has no selection`); };
  for (const name of ["selectionStart", "selectionEnd"]) {
    const old = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, name);
    accessor(["HTMLInputElement", "HTMLTextAreaElement"], name, function () { return SELECTABLE.includes(this.type) ? old.get.call(this) : null; },
      function (value) { selectable(this); old.set.call(this, Number(value) >>> 0); });
  }
  define(["HTMLInputElement", "HTMLTextAreaElement"], {
    get selectionDirection() { return SELECTABLE.includes(this.type) ? directions.get(this) ?? "none" : null; },
    set selectionDirection(value) { selectable(this); directions.set(this, ["forward", "backward"].includes(value) ? value : "none"); },
    setSelectionRange(start, end, direction) {
      selectable(this);
      end = Number(end) >>> 0;
      nativeRange.call(this, Math.min(Number(start) >>> 0, end), end);
      directions.set(this, ["forward", "backward"].includes(direction) ? direction : "none");
    },
    setRangeText(replacement, start = this.selectionStart, end = this.selectionEnd, mode = "preserve") {
      selectable(this);
      if (start > end) fail("IndexSizeError", "The start is after the end");
      const value = this.value, text = String(replacement);
      let from = this.selectionStart, to = this.selectionEnd;
      start = Math.min(start, value.length); end = Math.min(end, value.length);
      const after = start + text.length, change = after - end;
      this.value = value.slice(0, start) + text + value.slice(end);
      if (mode === "select") [from, to] = [start, after];
      else if (mode === "start") from = to = start;
      else if (mode === "end") from = to = after;
      else {
        from = from > end ? from + change : from > start ? start : from;
        to = to > end ? to + change : to > start ? after : to;
      }
      this.setSelectionRange(from, to);
    },
    // Also for the kinds of input whose selection script cannot see.
    select() {
      nativeRange.call(this, 0, this.value.length);
      directions.delete(this);
    },
  });

  // ---- Lists of options ------------------------------------------------------------------
  define("HTMLSelectElement", {
    get type() { return this.multiple ? "select-multiple" : "select-one"; },
    get options() {
      if (!this._options) Object.defineProperty(this, "_options", { value: optionList(this) });
      return this._options;
    },
    get length() { return this.options.length; },
    set length(value) { this.options.length = value; },
    get selectedOptions() { return list(() => [...this.options].filter((option) => option.selected), true); },
    get selectedIndex() { return [...this.options].findIndex((option) => option.selected); },
    set selectedIndex(value) {
      const option = this.options[Number(value) | 0];
      host("selectNothing", this._id);
      if (option) option.selected = true;
    },
    get value() { return [...this.options].find((option) => option.selected)?.value ?? ""; },
    set value(value) {
      const option = [...this.options].find((option) => option.value === String(value));
      host("selectNothing", this._id);
      if (option) option.selected = true;
    },
    add(element, before = null) {
      if (!["option", "optgroup"].includes(element?.localName)) throw new TypeError("add requires an option or an optgroup");
      if (typeof before === "number") before = this.options[before] ?? null;
      if (before && !this.contains(before)) fail("NotFoundError", "The reference is not in this list");
      if (before !== element) (before?.parentNode ?? this).insertBefore(element, before);
    },
    remove(...index) {
      if (index.length) this.options[Number(index[0]) | 0]?.remove();
      else Element.prototype.remove.call(this);
    },
    item(index) { return this.options.item(index); },
    namedItem(name) { return this.options.namedItem(name); },
  });
  flag("HTMLSelectElement", "required multiple");
  whole("HTMLSelectElement", "size", 0, { min: 0 });
  define("HTMLDataListElement", { get options() { return this.getElementsByTagName("option"); } });
  const words = (value) => value.replace(/[\t\n\f\r ]+/g, " ").replace(/^ | $/g, "");
  define("HTMLOptionElement", {
    get selected() { return host("optionSelected", this._id); },
    set selected(value) { host("setChecked", this._id, String(!!value)); },
    get text() { return words(this.textContent); },
    set text(value) { this.textContent = String(value); },
    get value() { return this.getAttribute("value") ?? this.text; },
    set value(value) { this.setAttribute("value", String(value)); },
    get label() { return this.getAttribute("label") || this.text; },
    set label(value) { this.setAttribute("label", String(value)); },
    get form() { return this.closest("select")?.form ?? null; },
  });

  // `form.email` and `form[0]`, `select[0]`: looked up when nothing else has the name.
  const named = (C, find) => {
    const parent = Object.getPrototypeOf(C.prototype);
    Object.setPrototypeOf(C.prototype, new Proxy(Object.create(parent), {
      get(target, key, receiver) {
        if (typeof key !== "string" || key[0] === "_" || key in target) return Reflect.get(target, key, receiver);
        return receiver instanceof C && receiver !== C.prototype ? find(receiver, key) : undefined;
      },
      // `instanceof` must still find the interface above.
      getPrototypeOf: () => parent,
    }));
  };
  const INDEX = /^(0|[1-9]\d*)$/;
  define("HTMLFormElement", {
    get elements() {
      if (!this._elements) Object.defineProperty(this, "_elements", { value: list(() => {
        // Image buttons are left out for historical reasons.
        const query = "button,fieldset,input:not([type=image i]),object,output,select,textarea";
        const root = this.isConnected && this.id ? this.getRootNode() : this;
        return [...root.querySelectorAll(query)].filter((control) => formOwner(control) === this);
      }, true) });
      return this._elements;
    },
    [Symbol.iterator]() { return [...this.elements][Symbol.iterator](); },
  });
  named(HTMLFormElement, (form, key) => {
    if (INDEX.test(key)) return form.elements[key];
    const found = [...form.elements].filter((control) => control.id === key || control.getAttribute("name") === key);
    if (found.length > 1) return radioList(found);
    return found[0] ?? [...form.querySelectorAll("img")].find((image) => image.id === key || image.getAttribute("name") === key);
  });
  named(HTMLSelectElement, (select, key) => (INDEX.test(key) ? select.options[key] : undefined));
  // Several controls with one name act as one radio group.
  const radioList = (controls) => Object.defineProperty(list(() => controls), "value", {
    configurable: true,
    get: () => controls.find((control) => control.type === "radio" && control.checked)?.value ?? "",
    set(value) { const found = controls.find((control) => control.type === "radio" && control.value === String(value)); if (found) found.checked = true; },
  });

  // ---- Output, progress and meter ------------------------------------------------------------
  const outputs = new WeakMap();
  define("HTMLOutputElement", {
    get type() { return "output"; },
    get value() { return this.textContent; },
    set value(value) { if (!outputs.has(this)) outputs.set(this, this.textContent); this.textContent = String(value); },
    get defaultValue() { return outputs.get(this) ?? this.textContent; },
    set defaultValue(value) { if (outputs.has(this)) outputs.set(this, String(value)); else this.textContent = String(value); },
  });
  const decimal = (element, name, fallback) => { const value = parseFloat(element.getAttribute(name)); return Number.isFinite(value) ? value : fallback; };
  const between = (value, min, max) => Math.max(min, Math.min(max, value));
  const write = (name) => function (value) {
    value = Number(value);
    if (!Number.isFinite(value)) throw new TypeError(`${name} must be a finite number`);
    this.setAttribute(name, String(value));
  };
  accessor("HTMLProgressElement", "max", function () { const max = decimal(this, "max", 1); return max > 0 ? max : 1; }, write("max"));
  accessor("HTMLProgressElement", "value", function () { return between(decimal(this, "value", 0), 0, this.max); }, write("value"));
  accessor("HTMLProgressElement", "position", function () { return this.hasAttribute("value") ? this.value / this.max : -1; });
  for (const [key, get] of Object.entries({
    min: (e) => decimal(e, "min", 0),
    max: (e) => Math.max(e.min, decimal(e, "max", 1)),
    value: (e) => between(decimal(e, "value", 0), e.min, e.max),
    low: (e) => between(decimal(e, "low", e.min), e.min, e.max),
    high: (e) => between(decimal(e, "high", e.max), e.low, e.max),
    optimum: (e) => between(decimal(e, "optimum", (e.min + e.max) / 2), e.min, e.max),
  })) accessor("HTMLMeterElement", key, function () { return get(this); }, write(key));
})();
