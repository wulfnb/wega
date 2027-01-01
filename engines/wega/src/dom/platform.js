// Wega contributors, 2026. Document-realm Web APIs built on the DOM bindings and on
// Deno's Web extensions: rendered text, document parsing and serialization, table and
// dialog members, idle callbacks and page-load timing.
(() => {
  const host = __wega_call;
  const { list } = __wega_semantics;
  const styleOf = globalThis.getComputedStyle;
  const later = globalThis.setTimeout;
  const HTML = "http://www.w3.org/1999/xhtml";
  const XML = "http://www.w3.org/XML/1998/namespace";
  const XMLNS = "http://www.w3.org/2000/xmlns/";
  const members = (target, source) => {
    const all = Object.getOwnPropertyDescriptors(source);
    for (const key of Reflect.ownKeys(all)) Object.defineProperty(target, key, all[key]);
  };
  const expose = (values) => {
    for (const [name, value] of Object.entries(values))
      Object.defineProperty(globalThis, name, { value, writable: true, configurable: true });
  };
  const fail = (name, message) => { throw new DOMException(message, name); };
  const isHtml = (node, ...names) =>
    node?.nodeType === 1 && node.namespaceURI === HTML && (!names.length || names.includes(node.localName));

  // ---- innerText -------------------------------------------------------------
  // https://html.spec.whatwg.org/multipage/dom.html#the-innertext-idl-attribute
  const BLOCK = /^(block|flow-root|flex|grid|list-item|table|table-caption)$/;
  // Numbers are required line breaks; strings are text whose spaces are already collapsed.
  function collect(node, style, items) {
    if (node.nodeType === 3) {
      if (style.visibility !== "visible") return;
      const space = style.whiteSpace;
      let text = node.data;
      if (/^(pre|pre-wrap|break-spaces)$/.test(space)) {
        items.push({ text, keep: true });
      } else {
        text = space === "pre-line"
          ? text.replace(/[ \t\r\f]*\n[ \t\r\f]*/g, "\n").replace(/[ \t\r\f]+/g, " ")
          : text.replace(/[ \t\r\n\f]+/g, " ");
        items.push({ text, keep: false });
      }
      return;
    }
    if (node.nodeType !== 1) return;
    const own = styleOf(node);
    const display = own.display;
    if (display === "none") return;
    if (isHtml(node, "br")) { items.push({ text: "\n", keep: true }); return; }
    // Replaced elements and controls expose no child text.
    if (isHtml(node, "textarea", "input", "select", "video", "audio", "canvas", "iframe", "object", "img")) return;
    const breaks = isHtml(node, "p") ? 2 : BLOCK.test(display) ? 1 : 0;
    if (breaks) items.push(breaks);
    for (const child of node.childNodes) collect(child, own, items);
    const sibling = (names) => {
      for (let next = node.nextElementSibling; next; next = next.nextElementSibling)
        if (names.test(styleOf(next).display)) return true;
      return false;
    };
    if (display === "table-cell" && sibling(/^table-cell$/)) items.push({ text: "\t", keep: true });
    if (display === "table-row") {
      const group = node.parentElement;
      if (sibling(/^table-row$/) ||
          (isHtml(group, "thead", "tbody", "tfoot") && group.nextElementSibling))
        items.push({ text: "\n", keep: true });
    }
    if (breaks) items.push(breaks);
  }
  function renderedText(element) {
    if (!element.isConnected || styleOf(element).display === "none") return element.textContent;
    const items = [], style = styleOf(element);
    for (const child of element.childNodes) collect(child, style, items);
    // Joined once at the end: reading the end of a growing string is quadratic on large pages.
    const parts = [];
    const dropSpace = () => {
      const tail = parts.at(-1);
      if (!tail?.endsWith(" ")) return;
      if (tail.length > 1) parts[parts.length - 1] = tail.slice(0, -1);
      else parts.pop();
    };
    let pending = 0, lineStart = true;
    for (const item of items) {
      if (typeof item === "number") { pending = Math.max(pending, item); continue; }
      let { text } = item;
      if (!item.keep && (lineStart || pending || /[ \n\t]/.test(parts.at(-1)?.at(-1) ?? ""))) text = text.replace(/^ /, "");
      if (!text) continue;
      if (pending || text[0] === "\n") dropSpace();
      if (pending && parts.length) parts.push("\n".repeat(pending));
      pending = 0;
      parts.push(text);
      lineStart = text.endsWith("\n");
    }
    const last = items.findLast((item) => typeof item === "object" && item.text);
    if (last && !last.keep) dropSpace();
    return parts.join("");
  }
  function textFragment(owner, value) {
    const fragment = owner.createDocumentFragment();
    String(value ?? "").split(/\r\n|\r|\n/).forEach((line, index) => {
      if (index) fragment.appendChild(owner.createElement("br"));
      if (line) fragment.appendChild(owner.createTextNode(line));
    });
    return fragment;
  }
  members(HTMLElement.prototype, {
    get innerText() { return renderedText(this); },
    set innerText(value) { this.replaceChildren(textFragment(this.ownerDocument, value)); },
    get outerText() { return renderedText(this); },
    set outerText(value) {
      if (!this.parentNode) fail("NoModificationAllowedError", "The element has no parent");
      this.replaceWith(textFragment(this.ownerDocument, value));
    },
  });

  // ---- DOMParser / XMLSerializer ----------------------------------------------
  const ENTITIES = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" };
  const NAME = /[A-Za-z_:\u0080-￿][\w:.\-\u0080-￿]*/y;
  // A small non-validating XML parser. DTD-declared entities are not expanded.
  function parseXml(source, doc) {
    let at = source.charCodeAt(0) === 0xfeff ? 1 : 0;
    const bad = (message) => { throw new SyntaxError(`${message} at character ${at}`); };
    const decode = (text) => text.replace(/&([^;&<\s]*);?/g, (all, name) => {
      if (!all.endsWith(";")) bad("Unescaped '&'");
      if (Object.hasOwn(ENTITIES, name)) return ENTITIES[name];
      const code = /^#(?:x([0-9a-f]+)|(\d+))$/i.exec(name);
      const value = code ? parseInt(code[1] ?? code[2], code[1] ? 16 : 10) : NaN;
      if (!(value > 0 && value <= 0x10ffff)) bad(`Undefined entity '${name}'`);
      return String.fromCodePoint(value);
    });
    const until = (end, what) => {
      const stop = source.indexOf(end, at);
      if (stop < 0) bad(`Unterminated ${what}`);
      const text = source.slice(at, stop);
      at = stop + end.length;
      return text;
    };
    const name = () => {
      NAME.lastIndex = at;
      const match = NAME.exec(source);
      if (!match) bad("Expected a name");
      at = NAME.lastIndex;
      return match[0];
    };
    const space = () => { const from = at; while (/[ \t\r\n]/.test(source[at] ?? "")) at++; return at > from; };
    const stack = [{ node: doc, spaces: { xml: XML, xmlns: XMLNS, "": null }, name: null }];
    let root = false;
    while (at < source.length) {
      const top = stack[stack.length - 1];
      if (source[at] !== "<") {
        const stop = source.indexOf("<", at), raw = source.slice(at, stop < 0 ? source.length : stop);
        if (stack.length === 1) {
          if (raw.trim()) bad("Text outside the root element");
        } else top.node.appendChild(doc.createTextNode(decode(raw.replace(/\r\n?/g, "\n"))));
        at += raw.length;
      } else if (source.startsWith("<!--", at)) {
        at += 4;
        top.node.appendChild(doc.createComment(until("-->", "comment")));
      } else if (source.startsWith("<![CDATA[", at)) {
        if (stack.length === 1) bad("CDATA outside the root element");
        at += 9;
        top.node.appendChild(doc.createCDATASection(until("]]>", "CDATA section")));
      } else if (source.startsWith("<?", at)) {
        at += 2;
        const target = name(), data = until("?>", "processing instruction").trim();
        if (target.toLowerCase() !== "xml")
          top.node.appendChild(doc.createProcessingInstruction(target, data));
      } else if (source.startsWith("<!DOCTYPE", at)) {
        if (root || stack.length > 1) bad("Misplaced document type");
        for (let depth = 0; ; at++) {
          if (at >= source.length) bad("Unterminated document type");
          if (source[at] === "[") depth++;
          else if (source[at] === "]") depth--;
          else if (source[at] === ">" && depth <= 0) { at++; break; }
        }
      } else if (source.startsWith("</", at)) {
        at += 2;
        const closing = name();
        space();
        if (source[at++] !== ">") bad("Malformed end tag");
        if (stack.length === 1 || top.name !== closing) bad(`Mismatched end tag '${closing}'`);
        stack.pop();
      } else {
        at++;
        const tag = name(), attributes = new Map(), spaces = { __proto__: top.spaces };
        for (;;) {
          const gap = space();
          if (source[at] === ">" || source.startsWith("/>", at)) break;
          if (!gap) bad("Expected whitespace");
          const key = name();
          space();
          if (source[at++] !== "=") bad(`Attribute '${key}' has no value`);
          space();
          const quote = source[at++];
          if (quote !== '"' && quote !== "'") bad(`Attribute '${key}' is not quoted`);
          const raw = until(quote, "attribute value");
          if (raw.includes("<")) bad("'<' in an attribute value");
          if (attributes.has(key)) bad(`Duplicate attribute '${key}'`);
          const value = decode(raw.replace(/[\t\r\n]/g, " "));
          attributes.set(key, value);
          if (key === "xmlns") spaces[""] = value || null;
          else if (key.startsWith("xmlns:")) spaces[key.slice(6)] = value;
        }
        const lookup = (qualified, attribute) => {
          const colon = qualified.indexOf(":");
          if (colon < 0) return attribute ? (qualified === "xmlns" ? XMLNS : null) : spaces[""];
          const prefix = qualified.slice(0, colon);
          if (!(prefix in spaces)) bad(`Undeclared namespace prefix '${prefix}'`);
          return spaces[prefix];
        };
        if (stack.length === 1 && root) bad("More than one root element");
        root = true;
        if (stack.length > 512) bad("Elements are nested too deeply");
        const element = doc.createElementNS(lookup(tag, false), tag);
        for (const [key, value] of attributes) element.setAttributeNS(lookup(key, true), key, value);
        top.node.appendChild(element);
        if (source[at] === "/") at += 2;
        else { at++; stack.push({ node: element, spaces, name: tag }); }
      }
    }
    if (stack.length > 1) bad(`Unclosed element '${stack[stack.length - 1].name}'`);
    if (!root) bad("No root element");
  }
  // The source of the <html> tag's attributes. Comments are skipped by search: one pattern
  // that repeats them backtracks exponentially.
  function htmlAttributes(source) {
    const skip = /\s+|<!doctype[^>]*>/iy;
    for (let at = 0; ;) {
      if (source.startsWith("<!--", at)) {
        const end = source.indexOf("-->", at + 2);
        if (end < 0) return "";
        at = end + 3;
        continue;
      }
      skip.lastIndex = at;
      if (skip.test(source)) { at = skip.lastIndex; continue; }
      const tag = /<html(\s(?:"[^"]*"|'[^']*'|[^>"'])*)>/iy;
      tag.lastIndex = at;
      return tag.exec(source)?.[1] ?? "";
    }
  }
  const TYPES = ["text/html", "text/xml", "application/xml", "application/xhtml+xml", "image/svg+xml"];
  class DOMParser {
    parseFromString(string, type) {
      if (arguments.length < 2) throw new TypeError("parseFromString requires 2 arguments");
      string = String(string);
      type = String(type);
      if (!TYPES.includes(type)) throw new TypeError(`'${type}' is not a supported document type`);
      let doc;
      if (type === "text/html") {
        doc = document.implementation.createHTMLDocument();
        const root = doc.documentElement;
        // ponytail: `doctype` stays null; the host has no createDocumentType operation yet.
        // Fragment parsing in an <html> context builds <head> and <body>, but drops the
        // attributes of an <html> tag; read those from the tag itself.
        root.innerHTML = string;
        const attributes = htmlAttributes(string);
        if (attributes) {
          const holder = doc.createElement("div");
          holder.innerHTML = `<div${attributes}></div>`;
          for (const { name, value } of holder.firstElementChild?.attributes ?? [])
            root.setAttribute(name, value);
        }
      } else {
        doc = document.implementation.createDocument(null, "", null);
        try {
          parseXml(string, doc);
        } catch (error) {
          if (!(error instanceof SyntaxError)) throw error;
          doc = document.implementation.createDocument(null, "", null);
          const report = doc.createElementNS(
            "http://www.mozilla.org/newlayout/xml/parsererror.xml", "parsererror");
          report.textContent = `XML Parsing Error: ${error.message}`;
          doc.appendChild(report);
        }
      }
      Object.defineProperty(doc, "contentType", { value: type, configurable: true });
      return doc;
    }
  }
  const escapeText = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  const escapeValue = (text) => escapeText(text).replace(/"/g, "&quot;")
    .replace(/\t/g, "&#9;").replace(/\n/g, "&#10;").replace(/\r/g, "&#13;");
  const VOID = /^(area|base|br|col|embed|hr|img|input|link|meta|param|source|track|wbr)$/;
  function toXml(node, spaces) {
    const children = (scope) => {
      const source = isHtml(node, "template") ? node.content : node;
      return [...source.childNodes].map((child) => toXml(child, scope)).join("");
    };
    switch (node.nodeType) {
      case 1: {
        const prefix = node.prefix || "", uri = node.namespaceURI || null;
        const scope = { __proto__: spaces }, attributes = [...node.attributes];
        let extra = "";
        for (const { name, value } of attributes) {
          if (name === "xmlns") scope[""] = value || null;
          else if (name.startsWith("xmlns:")) scope[name.slice(6)] = value;
        }
        const declare = (key, value) => {
          if ((scope[key] ?? null) === value || key === "xml") return;
          // The element's own namespace wins over a stale declaration attribute.
          const name = key ? `xmlns:${key}` : "xmlns";
          const stale = attributes.findIndex((attribute) => attribute.name === name);
          if (stale >= 0) attributes.splice(stale, 1);
          scope[key] = value;
          extra += ` ${name}="${escapeValue(value ?? "")}"`;
        };
        declare(prefix, uri);
        for (const { name, namespaceURI } of attributes) {
          const colon = name.indexOf(":");
          if (namespaceURI && namespaceURI !== XMLNS && colon > 0) declare(name.slice(0, colon), namespaceURI);
        }
        const tag = prefix ? `${prefix}:${node.localName}` : node.localName;
        const text = attributes.map(({ name, value }) => ` ${name}="${escapeValue(value)}"`).join("");
        const body = children(scope);
        if (body || (uri === HTML && !VOID.test(node.localName)))
          return `<${tag}${extra}${text}>${body}</${tag}>`;
        return `<${tag}${extra}${text}${uri === HTML ? " />" : "/>"}`;
      }
      case 3: return escapeText(node.data);
      case 4: return `<![CDATA[${node.data}]]>`;
      case 7: return `<?${node.target} ${node.data}?>`;
      case 8: return `<!--${node.data}-->`;
      case 9: case 11: return children(spaces);
      case 10: {
        const { name, publicId, systemId } = node;
        return `<!DOCTYPE ${name}${publicId ? ` PUBLIC "${publicId}"` : systemId ? " SYSTEM" : ""}${systemId ? ` "${systemId}"` : ""}>`;
      }
      default: return "";
    }
  }
  class XMLSerializer {
    serializeToString(root) {
      if (!(root instanceof Node)) throw new TypeError("serializeToString requires a Node");
      return toXml(root, { __proto__: null, "": null });
    }
  }

  // ---- Option ----------------------------------------------------------------
  function Option(text = "", value = undefined, defaultSelected = false, selected = false) {
    if (!new.target) throw new TypeError("Option is a constructor");
    const option = document.createElement("option");
    if (text !== "") option.appendChild(document.createTextNode(String(text)));
    if (value !== undefined) option.setAttribute("value", String(value));
    if (defaultSelected) option.setAttribute("selected", "");
    option.selected = !!selected;
    return option;
  }
  Option.prototype = HTMLOptionElement.prototype;

  // ---- Tables ----------------------------------------------------------------
  const kids = (node, ...names) => [...node.children].filter((child) => isHtml(child, ...names));
  const position = (index, length) => {
    index = Number(index) | 0;
    if (index < -1 || index > length) fail("IndexSizeError", "The index is out of range");
    return index;
  };
  const removeAt = (rows, index) => {
    index = Number(index) | 0;
    if (index < -1 || index >= rows.length) fail("IndexSizeError", "The index is out of range");
    rows.at(index)?.remove();
  };
  // [SameObject] live collections, one per element and member.
  const collections = new WeakMap();
  const live = (node, key, read) => {
    let own = collections.get(node);
    if (!own) collections.set(node, own = {});
    return own[key] ??= list(read, true);
  };
  const create = (node, name) => node.ownerDocument.createElement(name);
  const tableRows = (table) => [
    ...kids(table, "thead").flatMap((part) => kids(part, "tr")),
    ...kids(table, "tr", "tbody").flatMap((part) => (part.localName === "tr" ? [part] : kids(part, "tr"))),
    ...kids(table, "tfoot").flatMap((part) => kids(part, "tr")),
  ];
  const setPart = (table, name, value) => {
    if (value !== null && !isHtml(value, name)) throw new TypeError(`Expected a <${name}> element or null`);
    kids(table, name)[0]?.remove();
    if (!value) return;
    if (name === "caption") table.prepend(value);
    else if (name === "tfoot") table.appendChild(value);
    else {
      const before = [...table.children].find((child) => !isHtml(child, "caption", "colgroup"));
      table.insertBefore(value, before ?? null);
    }
  };
  const ensurePart = (table, name) => {
    if (!kids(table, name)[0]) setPart(table, name, create(table, name));
    return kids(table, name)[0];
  };
  members(HTMLTableElement.prototype, {
    get caption() { return kids(this, "caption")[0] ?? null; },
    set caption(value) { setPart(this, "caption", value); },
    get tHead() { return kids(this, "thead")[0] ?? null; },
    set tHead(value) { setPart(this, "thead", value); },
    get tFoot() { return kids(this, "tfoot")[0] ?? null; },
    set tFoot(value) { setPart(this, "tfoot", value); },
    get tBodies() { return live(this, "tBodies", () => kids(this, "tbody")); },
    get rows() { return live(this, "rows", () => tableRows(this)); },
    createCaption() { return ensurePart(this, "caption"); },
    createTHead() { return ensurePart(this, "thead"); },
    createTFoot() { return ensurePart(this, "tfoot"); },
    deleteCaption() { this.caption?.remove(); },
    deleteTHead() { this.tHead?.remove(); },
    deleteTFoot() { this.tFoot?.remove(); },
    createTBody() {
      const body = create(this, "tbody"), last = kids(this, "tbody").at(-1);
      this.insertBefore(body, last ? last.nextSibling : null);
      return body;
    },
    insertRow(index = -1) {
      const rows = tableRows(this), row = create(this, "tr");
      index = position(index, rows.length);
      if (!rows.length) (kids(this, "tbody").at(-1) ?? this.createTBody()).appendChild(row);
      else if (index === -1 || index === rows.length) rows.at(-1).after(row);
      else rows[index].before(row);
      return row;
    },
    deleteRow(index) { removeAt(tableRows(this), index); },
  });
  members(HTMLTableSectionElement.prototype, {
    get rows() { return live(this, "rows", () => kids(this, "tr")); },
    insertRow(index = -1) {
      const rows = kids(this, "tr"), row = create(this, "tr");
      this.insertBefore(row, rows[position(index, rows.length)] ?? null);
      return row;
    },
    deleteRow(index) { removeAt(kids(this, "tr"), index); },
  });
  members(HTMLTableRowElement.prototype, {
    get cells() { return live(this, "cells", () => kids(this, "td", "th")); },
    get rowIndex() { const table = this.closest("table"); return table ? tableRows(table).indexOf(this) : -1; },
    get sectionRowIndex() { return this.parentElement ? kids(this.parentElement, "tr").indexOf(this) : -1; },
    insertCell(index = -1) {
      const cells = kids(this, "td", "th"), cell = create(this, "td");
      this.insertBefore(cell, cells[position(index, cells.length)] ?? null);
      return cell;
    },
    deleteCell(index) { removeAt(kids(this, "td", "th"), index); },
  });
  const span = (name, low, high) => ({
    configurable: true, enumerable: true,
    get() {
      const value = parseInt(this.getAttribute(name), 10);
      return value >= low ? Math.min(value, high) : 1;
    },
    set(value) { this.setAttribute(name, String(value >>> 0)); },
  });
  members(HTMLTableCellElement.prototype, {
    get cellIndex() { return this.parentElement ? kids(this.parentElement, "td", "th").indexOf(this) : -1; },
  });
  Object.defineProperties(HTMLTableCellElement.prototype, {
    colSpan: span("colspan", 1, 1000),
    rowSpan: span("rowspan", 0, 65534),
  });

  // ---- Dialogs and details -----------------------------------------------------
  const openAttribute = {
    configurable: true, enumerable: true,
    get() { return this.hasAttribute("open"); },
    set(value) { this.toggleAttribute("open", !!value); },
  };
  Object.defineProperty(HTMLDetailsElement.prototype, "open", openAttribute);
  Object.defineProperty(HTMLDialogElement.prototype, "open", openAttribute);
  const dialogs = new WeakMap(), modals = [];
  const dialogState = (dialog) => {
    let state = dialogs.get(dialog);
    if (!state) {
      dialogs.set(dialog, state = { value: "", modal: false, previous: null });
      // <form method=dialog> closes its dialog with the submitter's value.
      dialog.addEventListener("submit", (event) => {
        if ((event.target.getAttribute("method") || "").toLowerCase() !== "dialog") return;
        const submitter = event.submitter;
        later(() => { if (!event.defaultPrevented) dialog.close(submitter?.getAttribute("value") ?? undefined); }, 0);
      });
    }
    return state;
  };
  const focusDialog = (dialog) => {
    dialogState(dialog).previous = document.activeElement;
    const focusable = "button,input:not([type=hidden]),select,textarea,a[href],[tabindex]";
    const target = dialog.querySelector("[autofocus]") ??
      [...dialog.querySelectorAll(focusable)].find((node) => !node.disabled && node.getAttribute("tabindex") !== "-1");
    target?.focus();
  };
  const cancel = (dialog) => {
    if (dialog.dispatchEvent(new Event("cancel", { cancelable: true }))) dialog.close();
  };
  members(HTMLDialogElement.prototype, {
    get returnValue() { return dialogState(this).value; },
    set returnValue(value) { dialogState(this).value = String(value); },
    show() {
      if (this.open) {
        if (dialogState(this).modal) fail("InvalidStateError", "The dialog is already open as modal");
        return;
      }
      this.setAttribute("open", "");
      focusDialog(this);
    },
    showModal() {
      const state = dialogState(this);
      if (this.open) {
        if (state.modal) return;
        fail("InvalidStateError", "The dialog is already open");
      }
      if (!this.isConnected) fail("InvalidStateError", "The dialog is not in a document");
      this.setAttribute("open", "");
      // The engine has no top layer: a default-stylesheet rule raises the modal dialog.
      this.setAttribute("wega-modal", "");
      state.modal = true;
      modals.push(this);
      focusDialog(this);
    },
    close(value = undefined) {
      if (!this.open) return;
      const state = dialogState(this);
      this.removeAttribute("open");
      if (state.modal) {
        this.removeAttribute("wega-modal");
        modals.splice(modals.indexOf(this), 1);
        state.modal = false;
      }
      if (value !== undefined) state.value = String(value);
      if (state.previous?.isConnected) state.previous.focus?.();
      state.previous = null;
      later(() => this.dispatchEvent(new Event("close")), 0);
    },
    requestClose(value = undefined) {
      if (!this.open) return;
      if (this.dispatchEvent(new Event("cancel", { cancelable: true }))) this.close(value);
    },
  });
  addEventListener("keydown", (event) => {
    if (event.key !== "Escape" || !modals.length) return;
    later(() => {
      const dialog = modals.at(-1);
      if (dialog?.isConnected && !event.defaultPrevented) cancel(dialog);
    }, 0);
  });

  // ---- Idle callbacks ----------------------------------------------------------
  // The engine has no idle period signal: run after a task turn with a 50 ms budget.
  const idle = new Map();
  let nextIdle = 1;
  class IdleDeadline {
    #end;
    constructor(end) { this.#end = end; }
    get didTimeout() { return false; }
    timeRemaining() { return Math.max(0, this.#end - performance.now()); }
  }
  const clearLater = globalThis.clearTimeout;

  // ---- Page-load timing ----------------------------------------------------------
  // The realm starts once the response has arrived, so network milestones are not known
  // here; as for a response that opts out of timing, they read 0 (or the time origin).
  const marks = {};
  const mark = (name) => { marks[name] = performance.now(); };
  document.addEventListener("readystatechange", () => {
    if (document.readyState === "interactive") mark("domInteractive");
    if (document.readyState === "complete") mark("domComplete");
  });
  document.addEventListener("DOMContentLoaded", () => {
    mark("domContentLoadedEventStart");
    later(() => mark("domContentLoadedEventEnd"), 0);
  });
  addEventListener("load", () => {
    marks.domComplete ??= performance.now();
    mark("loadEventStart");
    later(() => mark("loadEventEnd"), 0);
  });
  const NETWORK = ["redirectStart", "redirectEnd", "fetchStart", "domainLookupStart", "domainLookupEnd",
    "connectStart", "connectEnd", "secureConnectionStart", "requestStart", "responseStart", "responseEnd",
    "unloadEventStart", "unloadEventEnd"];
  const LOADING = ["domInteractive", "domContentLoadedEventStart", "domContentLoadedEventEnd", "domComplete",
    "loadEventStart", "loadEventEnd"];
  class PerformanceNavigationTiming {
    constructor() { throw new TypeError("Illegal constructor"); }
    toJSON() { return { ...this }; }
  }
  const navigationEntry = () => {
    const entry = Object.create(PerformanceNavigationTiming.prototype);
    Object.assign(entry, { name: location.href, entryType: "navigation", startTime: 0,
      duration: marks.loadEventEnd ?? 0, initiatorType: "navigation", type: "navigate", nextHopProtocol: "",
      redirectCount: 0, transferSize: 0, encodedBodySize: 0, decodedBodySize: 0, workerStart: 0, serverTiming: [] });
    for (const name of NETWORK) entry[name] = 0;
    for (const name of LOADING) entry[name] = marks[name] ?? 0;
    return entry;
  };
  const timing = {};
  for (const name of ["navigationStart", ...NETWORK, "domLoading", ...LOADING])
    Object.defineProperty(timing, name, { enumerable: true, get() {
      const origin = Math.round(performance.timeOrigin);
      if (LOADING.includes(name)) return marks[name] === undefined ? 0 : Math.round(origin + marks[name]);
      return /^(redirect|unload|secure)/.test(name) ? 0 : origin;
    } });
  Object.defineProperty(timing, "toJSON", { value() { return { ...this }; } });
  const navigation = { type: 0, redirectCount: 0, toJSON() { return { type: 0, redirectCount: 0 }; } };
  const proto = Object.getPrototypeOf(performance);
  const { getEntries, getEntriesByType, getEntriesByName } = proto;
  members(proto, {
    get timing() { return timing; },
    get navigation() { return navigation; },
    getEntries() { return [navigationEntry(), ...getEntries.call(this)]; },
    getEntriesByType(type) {
      return String(type) === "navigation" ? [navigationEntry()] : getEntriesByType.apply(this, arguments);
    },
    getEntriesByName(name, type) {
      const found = getEntriesByName.apply(this, arguments);
      return String(name) === location.href && (type === undefined || type === "navigation")
        ? [navigationEntry(), ...found] : found;
    },
  });

  expose({
    DOMParser, XMLSerializer, Option, IdleDeadline, PerformanceNavigationTiming,
    requestIdleCallback(callback) {
      if (typeof callback !== "function") throw new TypeError("requestIdleCallback requires a function");
      const id = nextIdle++;
      idle.set(id, later(() => {
        idle.delete(id);
        callback(new IdleDeadline(performance.now() + 50));
      }, 1));
      return id;
    },
    cancelIdleCallback(id) {
      clearLater(idle.get(Number(id)));
      idle.delete(Number(id));
    },
  });
})();
