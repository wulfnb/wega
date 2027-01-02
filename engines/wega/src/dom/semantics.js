// Wega contributors, 2026. DOM semantic algorithms and private lifetime state.
// Public IDL descriptors are installed by bindings.js and generated family factories.
(() => {
  const NativeWeakMap = WeakMap, NativeWeakSet = WeakSet;
  const apply = Reflect.apply, freeze = Object.freeze;
  const weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set, weakHas = WeakMap.prototype.has;
  const weakSetAdd = WeakSet.prototype.add, weakSetHas = WeakSet.prototype.has;
  const isPrototypeOf = Object.prototype.isPrototypeOf;
  function privateWeakMap() {
    const map = new NativeWeakMap();
    return freeze({ get: key => apply(weakGet, map, [key]), set: (key, value) => apply(weakSet, map, [key, value]), has: key => apply(weakHas, map, [key]) });
  }
  function privateWeakSet() {
    const set = new NativeWeakSet();
    return freeze({ add: value => apply(weakSetAdd, set, [value]), has: value => apply(weakSetHas, set, [value]) });
  }
  const host = globalThis.__wega_call;
  const web = typeof __wega_web === "object" ? __wega_web : null;
  const missing = new Set(),
    cache = new Map(),
    connected = new Map();
  const weak =
    typeof WeakRef === "function" && typeof FinalizationRegistry === "function";
  let constructingNode = 0;
  let document;
  const nodeHandles = privateWeakMap();
  const collectionData = privateWeakMap();
  const attrData = privateWeakMap();
  const namedMapData = privateWeakMap();
  const observerData = privateWeakMap();
  const recordData = privateWeakMap();
  const tokenData = privateWeakMap();
  const locationData = privateWeakSet();
  const internalToken = {};

  const componentConstructors = new Map();
  const componentCallbacks = new Map();
  const constructorDefinitions = privateWeakMap();
  const componentWaiters = new Map();
  const constructionStack = [];
  const shadowDescriptors = privateWeakMap();
  const shadowToken = {};
  let constructorIdentity = 0;
  let flushingComponents = false;
  function component(op, a = "", b = "", c = "") {
    try { return host(op, String(a), String(b), String(c)); }
    catch (error) {
      const match = /^([A-Za-z]+Error):\s*(.*)/.exec(error.message || "");
      if (match) fail(match[1], match[2]);
      throw error;
    }
  }
  function flushComponents() {
    if (flushingComponents || constructionStack.length) return;
    flushingComponents = true;
    try {
      for (;;) {
        const reactions = component("customReactions");
        if (!reactions.length) break;
        for (const reaction of reactions) {
          const element = wrap(reaction.node);
          const args = reaction.callback === "adoptedCallback" ? reaction.args.map(id => wrap(id)) : reaction.args;
          try { componentCallbacks.get(reaction.definition)?.[reaction.callback]?.apply(element, args); } catch (error) { report(error); }
        }
      }
    } finally { flushingComponents = false; }
  }
  function shadowWrapper(descriptor) {
    if (!descriptor) return null;
    const cached = weak ? cache.get(descriptor.root)?.deref() : cache.get(descriptor.root);
    if (cached instanceof ShadowRoot) return cached;
    const root = new ShadowRoot(shadowToken, descriptor);
    cache.set(descriptor.root, weak ? new WeakRef(root) : root);
    host("retain", descriptor.root);
    finalizer?.register(root, descriptor.root);
    return root;
  }
  // DOM algorithms throw DOMException; only Web IDL's simple errors stay JS errors.
  const jsErrors = { TypeError, RangeError, ReferenceError, EvalError };
  const fail = (name, message) => {
    throw jsErrors[name] ? new jsErrors[name](message) : new DOMException(message, name);
  };
  const fatal = (error) =>
    (error?.name === "InternalError" &&
      /out of memory|stack overflow|interrupted/.test(error.message)) ||
    (error?.name === "RangeError" &&
      /Maximum call stack size exceeded/.test(error.message));
  function report(error) {
    if (fatal(error)) throw error;
    const message = String(error);
    // Undefined expando reads and feature detection are normal. Only name an
    // API as missing when the failing call actually identifies that property.
    const absent = [...missing].filter((name) => {
      const key = name.slice(name.indexOf(".") + 1)
        .replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      const called = new RegExp(
        "(?:^|[^\\w$])" + key +
        "(?:['\"]\\s*\\])?\\s+is not a (?:function|constructor)",
      );
      return called.test(message);
    });
    const text = message + "\n" + String(error?.stack || "");
    host(
      "error",
      text +
        (message.includes("TypeError") && absent.length
          ? "; missing: " + absent.join(", ")
          : ""),
    );
    if (report.active) return;
    report.active = true;
    try {
      const event = web
        ? new web.ErrorEvent("error", {
            message: String(error),
            error,
            cancelable: true,
          })
        : new Event("error");
      if (!web) {
        event.message = String(error);
        event.error = error;
      }
      globalThis.dispatchEvent(event);
    } finally {
      report.active = false;
    }
  }
  Object.defineProperties(globalThis, {
    __wega_report: { value: report },
    __wega_missing: {
      value: () => {
        const result = [...missing].join(", ");
        missing.clear();
        return result;
      },
    },
  });
  class FallbackEvent {
    constructor(type, options = {}) {
      this.type = String(type);
      this.bubbles = !!options.bubbles;
      this.cancelable = !!options.cancelable;
      this.composed = !!options.composed;
      this.defaultPrevented = false;
      this.eventPhase = 0;
      this.target = null;
      this.currentTarget = null;
      this.timeStamp = host("now");
      this.isTrusted = false;
    }
    preventDefault() {
      if (this.cancelable && !this._passive) this.defaultPrevented = true;
    }
    stopPropagation() {
      this._stopped = true;
    }
    stopImmediatePropagation() {
      this._stopped = this._immediate = true;
    }
    composedPath() {
      return [...(this._path || [])];
    }
    initEvent(type, bubbles = false, cancelable = false) {
      this.type = String(type);
      this.bubbles = !!bubbles;
      this.cancelable = !!cancelable;
    }
  }
  class FallbackEventTarget {
    constructor() {
      Object.defineProperty(this, "_events", { value: new Map() });
    }
    addEventListener(type, callback, options = {}) {
      if (!callback) return;
      type = String(type);
      const capture =
        typeof options === "boolean" ? options : !!options.capture;
      let list = this._events.get(type);
      if (!list) this._events.set(type, (list = []));
      if (!list.some((x) => x.callback === callback && x.capture === capture))
        list.push({
          callback,
          capture,
          once: !!options.once,
          passive: !!options.passive,
        });
    }
    removeEventListener(type, callback, options = {}) {
      const capture =
        typeof options === "boolean" ? options : !!options.capture;
      this._events.set(
        String(type),
        (this._events.get(String(type)) || []).filter(
          (x) => x.callback !== callback || x.capture !== capture,
        ),
      );
    }
    dispatchEvent(event) {
      if (!event?.type) fail("InvalidStateError", "Event type is empty");
      const originalTarget = this;
      event.target = this;
      const path = [this];
      let curr = this;
      while (true) {
        if (curr.parentNode) {
          curr = curr.parentNode;
          path.push(curr);
        } else if (curr._host) {
          if (event.composed) {
            curr = curr._host;
            path.push(curr);
          } else {
            break;
          }
        } else {
          break;
        }
      }
      if (path.at(-1)?.nodeType === 9) path.push(globalThis);
      event._path = path;
      const invoke = (target, capture, phase) => {
        event.currentTarget = target;
        event.eventPhase = phase;
        if (originalTarget.getRootNode && target.getRootNode) {
          const targetRoot = target.getRootNode();
          if (originalTarget.getRootNode() === targetRoot) {
            event.target = originalTarget;
          } else {
            let retargeted = originalTarget;
            for (const node of path) {
              if (node.getRootNode && node.getRootNode() === targetRoot) {
                retargeted = node;
                break;
              }
            }
            event.target = retargeted;
          }
        }
        for (const entry of [...(target._events?.get(event.type) || [])]) {
          if (entry.capture !== capture) continue;
          if (entry.once)
            target.removeEventListener(
              event.type,
              entry.callback,
              entry.capture,
            );
          event._passive = entry.passive;
          try {
            typeof entry.callback === "function"
              ? entry.callback.call(target, event)
              : entry.callback.handleEvent(event);
          } catch (error) {
            report(error);
          }
          if (event._immediate) break;
        }
        event._passive = false;
      };
      for (let i = path.length - 1; i > 0 && !event._stopped; i--)
        invoke(path[i], true, 1);
      if (!event._stopped) {
        invoke(this, true, 2);
        if (!event._immediate) invoke(this, false, 2);
        if (!event._immediate && typeof this["on" + event.type] === "function") {
          try { this["on" + event.type].call(this, event); } catch (error) { report(error); }
        }
      }
      if (event.bubbles)
        for (let i = 1; i < path.length && !event._stopped; i++)
          invoke(path[i], false, 3);
      event.currentTarget = null;
      event.eventPhase = 0;
      event.target = originalTarget;
      event._path = [];
      return !event.defaultPrevented;
    }
  }
  const Event = web?.Event || FallbackEvent,
    BaseTarget = web?.EventTarget || FallbackEventTarget;
  const finalizer = weak
    ? new FinalizationRegistry((id) => {
        if (!cache.get(id)?.deref()) {
          cache.delete(id);
          host("release", id);
        }
      })
    : null;
  function setOwner(node, owner) {
    if (node && owner) {
      Object.defineProperty(node, "_owner", {
        value: owner,
        writable: true,
        configurable: true,
        enumerable: false,
      });
    }
  }
  function wrap(id, owner) {
    if (id === null || id === undefined) return null;
    let result = weak ? cache.get(id)?.deref() : cache.get(id);
    if (result) {
      if (owner && !result._owner) setOwner(result, owner);
      return result;
    }
    const info = host("info", id);
    if (info.nodeType === 11) {
      const owner = component("shadowHost", id);
      if (owner !== null) return shadowWrapper(component("shadowInternal", owner));
    }
    const Ctor =
      info.nodeType === 9
        ? Document
        : info.nodeType === 11
          ? DocumentFragment
          : info.nodeType === 10
            ? DocumentType
            : info.nodeType === 8
              ? Comment
              : info.nodeType === 7
                ? ProcessingInstruction
                : info.nodeType === 4
                  ? CDATASection
                  : info.nodeType === 3
                    ? Text
                    : info.namespaceURI === "http://www.w3.org/2000/svg"
                      ? svgConstructors[info.localName] || SVGElement
                      : htmlConstructors[info.localName] || HTMLElement;
    let instance;
    constructingNode++;
    try { instance = new Ctor(id, info); } finally { constructingNode--; }
    result = new Proxy(instance, {
      get(target, key, receiver) {
        const value = Reflect.get(target, key, receiver);
        if (
          value === undefined &&
          typeof key === "string" &&
          !key.startsWith("_") &&
          !(key === "namespaceURI" && info.nodeType !== 1)
        ) {
          if (missing.size >= 32) missing.delete(missing.values().next().value);
          missing.add((info.nodeType === 9 ? "Document." : "Element.") + key);
        }
        return value;
      },
    });
    nodeHandles.set(result, id);
    cache.set(id, weak ? new WeakRef(result) : result);
    host("retain", id);
    finalizer?.register(result, id);
    if (owner) setOwner(result, owner);
    if (host("connected", id)) connected.set(id, result);
    if (info.nodeType === 1) {
      if (typeof customElements === "object") {
        const definition = component("customUpgrade", id);
        if (definition !== null) upgradeElement(result, definition);
      }
      for (const attr of host("attributes", id)) {
        if (attr.name.startsWith("on")) {
          try {
            setInlineHandler(result, attr.name, attr.value);
          } catch (error) {
            report(error);
          }
        }
      }
    }
    return result;
  }
  // Before replacing all children: forget them as connected, and wrap them only
  // when a MutationObserver needs removedNodes (wrappers keep nodes alive).
  function detachChildren(parent) {
    if (liveIterators.size) for (const child of [...parent.childNodes]) leaveIterators(child);
    const old = mutationObservers.size ? [...parent.childNodes] : [];
    for (const id of host("subtree", parent._id))
      if (id !== parent._id) connected.delete(id);
    return old;
  }
  function retainTree(node, live) {
    for (const id of host("subtree", node._id)) {
      const value = weak ? cache.get(id)?.deref() : cache.get(id);
      if (live && value) connected.set(id, value);
      else connected.delete(id);
    }
  }
  function nodeList(
    read,
    collection = false,
    indexed = null,
    live = collection,
    clock = "revision",
  ) {
    if (live && !indexed) {
      const query = read;
      let revision = -1, nodes = [];
      const entries = () => {
        const current = host(clock);
        if (revision !== current) {
          // Cache identities, not wrappers: a live collection must not retain
          // removed subtrees and their allocation budget until its next read.
          nodes = query().map((node) => [node._id, node.ownerDocument]);
          revision = current;
        }
        return nodes;
      };
      read = () => entries().map(([id, owner]) => wrap(id, owner));
      indexed = {
        length: () => entries().length,
        at: (index) => {
          const entry = entries()[index];
          return entry ? wrap(entry[0], entry[1]) : undefined;
        },
      };
    }
    const length = () => indexed ? indexed.length() : read().length;
    const at = (index) => indexed ? indexed.at(index) : read()[index];
    const target = collection ? new HTMLCollection() : new NodeList();
    const proxy = new Proxy(target, {
      get(target, key, receiver) {
        if (typeof key === "string" && /^\d+$/.test(key)) {
          return at(Number(key));
        }
        const value = Reflect.get(target, key, receiver);
        if (value === undefined && collection && typeof key === "string") {
          return read().find(
            (n) => n.id === key || n.getAttribute("name") === key,
          );
        }
        return value;
      },
      has(target, key) {
        return typeof key === "string" && /^\d+$/.test(key)
          ? Number(key) < length()
          : Reflect.has(target, key);
      },
      ownKeys() {
        return Array.from({ length: length() }, (_, i) => String(i));
      },
      getOwnPropertyDescriptor(target, key) {
        if (
          typeof key === "string" &&
          /^\d+$/.test(key) &&
          Number(key) < length()
        ) {
          return {
            enumerable: true,
            configurable: true,
            value: at(Number(key)),
          };
        }
        return Reflect.getOwnPropertyDescriptor(target, key);
      },
    });
    const state = { read, length, at };
    collectionData.set(target, state);
    collectionData.set(proxy, state);
    return proxy;
  }
  class NodeList {
    get length() {
      const state = collectionData.get(this);
      if (!state) throw new TypeError("Illegal invocation");
      return state.length();
    }
    item(index) {
      const state = collectionData.get(this);
      if (!state) throw new TypeError("Illegal invocation");
      return state.at(Number(index)) || null;
    }
  }
  class HTMLCollection {
    get length() {
      const state = collectionData.get(this);
      if (!state) throw new TypeError("Illegal invocation");
      return state.length();
    }
    item(index) {
      const state = collectionData.get(this);
      if (!state) throw new TypeError("Illegal invocation");
      return state.at(Number(index)) || null;
    }
    namedItem(name) {
      return (
        [...this].find(
          (n) => n.id === name || n.getAttribute("name") === name,
        ) || null
      );
    }
  }
  function makeCollection(target) {
    const proxy = new Proxy(target, {
      get(t, key, r) {
        if (typeof key === "string" && /^(0|[1-9]\d*)$/.test(key)) return t.item(Number(key)) ?? undefined;
        const value = Reflect.get(t, key, r);
        if (value !== undefined) return value;
        if (typeof key === "string") {
          // Legacy named properties: try namedItem first (by id/name)
          const named = t.namedItem(key);
          if (named) return named;
        }
        return value;
      },
      ownKeys(t) {
        const len = t.length;
        const keys = [];
        for (let i = 0; i < len; i++) keys.push(String(i));
        // Also add named properties by id/name
        const seen = new Set(keys);
        for (const node of [...t]) {
          if (node.id && !seen.has(node.id)) { keys.push(node.id); seen.add(node.id); }
          const name = node.getAttribute("name");
          if (name && !seen.has(name)) { keys.push(name); seen.add(name); }
        }
        return keys;
      },
      getOwnPropertyDescriptor(t, key) {
        if (typeof key === "string" && /^(0|[1-9]\d*)$/.test(key) && Number(key) < t.length)
          return { configurable: true, enumerable: true, value: t.item(Number(key)) };
        if (typeof key === "string" && t.namedItem(key))
          return { configurable: true, enumerable: true, value: t.namedItem(key) };
        return Reflect.getOwnPropertyDescriptor(t, key);
      },
      has(t, key) {
        if (typeof key === "string" && /^(0|[1-9]\d*)$/.test(key)) return Number(key) < t.length;
        if (typeof key === "string") return !!t.namedItem(key);
        return Reflect.has(t, key);
      },
    });
    collectionData.set(proxy, collectionData.get(target));
    return proxy;
  }
  /** The live options of a `<select>`, which script may also shorten, extend and replace. */
  class HTMLOptionsCollection extends HTMLCollection {}
  function optionsOf(select) {
    const list = nodeList(() => [...select.getElementsByTagName("option")], true);
    const own = {
      add: (element, before) => select.add(element, before),
      remove: (index) => { list[Number(index) | 0]?.remove(); },
    };
    const proxy = new Proxy(list, {
      get(target, key) {
        if (key === "selectedIndex") return select.selectedIndex;
        return Object.hasOwn(own, key) ? own[key] : Reflect.get(target, key);
      },
      set(target, key, value) {
        if (key === "selectedIndex") select.selectedIndex = value;
        else if (key === "length") {
          const length = Number(value) >>> 0;
          for (const option of [...target].slice(length)) option.remove();
          // Chrome's limit: a mistaken length must not fill the memory.
          if (length <= 100000)
            for (let count = target.length; count < length; count++) select.append(select.ownerDocument.createElement("option"));
        } else if (typeof key === "string" && /^(0|[1-9]\d*)$/.test(key)) {
          const index = Number(key), old = target[index];
          if (value === null) old?.remove();
          else if (old) old.replaceWith(value);
          else { proxy.length = Math.min(index, 100000); select.append(value); }
        } else return Reflect.set(target, key, value);
        return true;
      },
      getPrototypeOf: () => HTMLOptionsCollection.prototype,
    });
    collectionData.set(proxy, collectionData.get(list));
    return proxy;
  }
  for (const name of ["keys", "values", "entries", "forEach"])
    NodeList.prototype[name] = Array.prototype[name];
  NodeList.prototype[Symbol.iterator] = Array.prototype.values;
  HTMLCollection.prototype[Symbol.iterator] = Array.prototype.values;
  Object.defineProperty(NodeList.prototype, Symbol.toStringTag, {
    value: "NodeList",
  });
  Object.defineProperty(HTMLCollection.prototype, Symbol.toStringTag, {
    value: "HTMLCollection",
  });
  // DOM "ensure pre-insertion validity" and replaceChild's variant (replaced
  // is the node being replaced, else null), in specification order.
  const insertionToken = {};
  function insertionValidity(parent, node, child, replaced) {
    const hierarchy = (message) => fail("HierarchyRequestError", message);
    if (![1, 9, 11].includes(parent.nodeType)) hierarchy("Parent cannot have children");
    // Most new nodes are empty and can only be their own ancestor.
    const inhabited = node.firstChild || component("shadowInternal", node._id) !== null;
    for (let n = parent; n; n = inhabited ? n.parentNode || (n.nodeType === 11 ? n.host : null) : null) {
      if (n === node) hierarchy("Cannot create a DOM cycle");
    }
    if (child && child.parentNode !== parent) fail("NotFoundError", "Reference is not a child");
    if (![1, 3, 4, 7, 8, 10, 11].includes(node.nodeType)) hierarchy("Node cannot be inserted");
    if ((node.nodeType === 3 && parent.nodeType === 9) || (node.nodeType === 10 && parent.nodeType !== 9)) {
      hierarchy("Node cannot be inserted here");
    }
    if (parent.nodeType !== 9) return;
    const children = [...parent.childNodes];
    const others = children.filter((n) => n !== replaced);
    const after = child ? children.slice(children.indexOf(child) + 1) : [];
    const before = child ? children.slice(0, children.indexOf(child)) : children;
    const doctypeAfter = (child && child.nodeType === 10 && child !== replaced) || after.some((n) => n.nodeType === 10);
    const elementOf = (nodes) => nodes.some((n) => n.nodeType === 1);
    if (node.nodeType === 11 || node.nodeType === 1) {
      const elements = node.nodeType === 1 ? 1 : [...node.childNodes].filter((n) => n.nodeType === 1).length;
      if (node.nodeType === 11 && (elements > 1 || [...node.childNodes].some((n) => n.nodeType === 3))) hierarchy("Document can have one element");
      if (elements === 1 && (elementOf(others) || doctypeAfter)) hierarchy("Document can have one element");
    } else if (node.nodeType === 10) {
      if (others.some((n) => n.nodeType === 10) || elementOf(before.filter((n) => n !== replaced)) || (!child && elementOf(children))) {
        hierarchy("Document can have one doctype before its element");
      }
    }
  }
  // DOM "convert nodes into a node" and ChildNode's viable next sibling.
  function nodesIntoNode(document, values) {
    const nodes = values.map((value) => value instanceof Node ? value : document.createTextNode(String(value)));
    if (nodes.length === 1) return nodes[0];
    const fragment = document.createDocumentFragment();
    for (const node of nodes) fragment.appendChild(node);
    return fragment;
  }
  function viableNextSibling(node, values) {
    let next = node.nextSibling;
    while (next && values.includes(next)) next = next.nextSibling;
    return next;
  }
  class Node extends BaseTarget {
    constructor(id, info) {
      if (!constructingNode && new.target !== Attr && new.target !== ShadowRoot && !constructorDefinitions.has(new.target)) throw new TypeError("Illegal constructor");
      super();
      // Deno allocates listener data lazily; a node must take part in event
      // paths (delegation) even before it has listeners of its own.
      web?.event.setEventTargetData(this);
      nodeHandles.set(this, id);
      Object.defineProperties(this, {
        _id: { value: id },
        _info: { value: info },
        _callbacks: { value: new Map() },
      });
    }
    get nodeType() {
      return this._info.nodeType;
    }
    get nodeName() {
      return this._info.nodeName;
    }
    get ownerDocument() {
      return this.nodeType === 9 ? null : this._owner || document;
    }
    get parentNode() {
      return wrap(host("parent", this._id), this.ownerDocument || this);
    }
    get parentElement() {
      const parent = this.parentNode;
      return parent?.nodeType === 1 ? parent : null;
    }
    get childNodes() {
      return (
        this._childNodes ||
        (this._childNodes = nodeList(
          () =>
            host("children", this._id).map((id) =>
              wrap(id, this.ownerDocument || this)
            ),
          false,
          {
            length: () => host("childCount", this._id),
            at: (index) => {
              const id = host("childAt", this._id, String(index));
              return id === null
                ? undefined
                : wrap(id, this.ownerDocument || this);
            },
          },
        ))
      );
    }
    get children() {
      return (
        this._children ||
        (this._children = nodeList(
          () => [...this.childNodes].filter((n) => n.nodeType === 1),
          true, null, true, "structure",
        ))
      );
    }
    get firstChild() {
      return wrap(host("firstChild", this._id), this.ownerDocument || this);
    }
    get lastChild() {
      return wrap(host("lastChild", this._id), this.ownerDocument || this);
    }
    get firstElementChild() {
      let node = this.firstChild;
      while (node && node.nodeType !== 1) node = node.nextSibling;
      return node;
    }
    get lastElementChild() {
      let node = this.lastChild;
      while (node && node.nodeType !== 1) node = node.previousSibling;
      return node;
    }
    get childElementCount() {
      return this.children.length;
    }
    get previousSibling() {
      return wrap(
        host("previousSibling", this._id),
        this.ownerDocument || this,
      );
    }
    get nextSibling() {
      return wrap(host("nextSibling", this._id), this.ownerDocument || this);
    }
    get previousElementSibling() {
      let node = this.previousSibling;
      while (node && node.nodeType !== 1) node = node.previousSibling;
      return node;
    }
    get nextElementSibling() {
      let node = this.nextSibling;
      while (node && node.nodeType !== 1) node = node.nextSibling;
      return node;
    }
    get textContent() {
      return host("text", this._id);
    }
    set textContent(value) {
      const text = String(value === null ? "" : value);
      const oldLength = this instanceof CharacterData ? this.length : 0;
      const children = liveRanges.size ? [...this.childNodes] : [];
      const old = detachChildren(this);
      host("setText", this._id, text);
      if (this instanceof CharacterData) {
        changedRangeData(this, 0, oldLength, text.length);
      } else replacedRangeChildren(this, children);
      if (mutationObservers.size) {
        notify(this, "childList", {
          removedNodes: old,
          addedNodes: [...this.childNodes],
        });
      }
      if (isScript(this) && this.isConnected) prepareScript(this);
    }
    get nodeValue() {
      return [3, 8].includes(this.nodeType) ? this.textContent : null;
    }
    set nodeValue(value) {
      if ([3, 8].includes(this.nodeType)) {
        const old = this.textContent;
        const text = String(value === null ? "" : value);
        host("setText", this._id, text);
        changedRangeData(this, 0, old.length, text.length);
        notify(this, "characterData", { oldValue: old });
      }
    }
    get isConnected() {
      return this.getRootNode({ composed: true }).nodeType === 9;
    }
    hasChildNodes() {
      return this.childNodes.length > 0;
    }
    getRootNode(options) {
      return wrap(component("componentRoot", this._id, !!options?.composed), this.ownerDocument || this);
    }
    get baseURI() { return (this.ownerDocument || this).URL; }
    lookupNamespaceURI(prefix) {
      if (this.nodeType === 9) return this.documentElement?.lookupNamespaceURI(prefix) ?? null;
      if (this.nodeType !== 1) return this.parentElement?.lookupNamespaceURI(prefix) ?? null;
      if ((this.prefix || null) === (prefix || null) && this.namespaceURI) return this.namespaceURI;
      const value = this.getAttribute(prefix ? "xmlns:" + prefix : "xmlns");
      return value !== null ? value || null : this.parentElement?.lookupNamespaceURI(prefix) ?? null;
    }
    lookupPrefix(namespace) {
      if (!namespace) return null;
      if (this.nodeType === 9) return this.documentElement?.lookupPrefix(namespace) ?? null;
      if (this.namespaceURI === namespace && this.prefix) return this.prefix;
      for (const attr of this.attributes || [])
        if (attr.prefix === "xmlns" && attr.value === namespace && this.lookupNamespaceURI(attr.localName) === namespace) return attr.localName;
      return this.parentElement?.lookupPrefix(namespace) ?? null;
    }
    isDefaultNamespace(namespace) { return this.lookupNamespaceURI(null) === (namespace || null); }
    contains(other) {
      for (let node = other; node; node = node.parentNode)
        if (node === this) return true;
      return false;
    }
    isSameNode(other) {
      return this === other;
    }
    isEqualNode(other) {
      if (
        !other ||
        this.nodeType !== other.nodeType ||
        this.nodeName !== other.nodeName ||
        this.nodeValue !== other.nodeValue
      )
        return false;
      const attrs = this.nodeType === 1 ? [...this.attributes] : [];
      if (
        attrs.length !== (other.attributes?.length || 0) ||
        attrs.some(
          (a) => other.getAttributeNS(a.namespaceURI, a.localName) !== a.value,
        )
      )
        return false;
      return (
        this.childNodes.length === other.childNodes.length &&
        [...this.childNodes].every((node, i) =>
          node.isEqualNode(other.childNodes[i]),
        )
      );
    }
    compareDocumentPosition(other) {
      if (this === other) return 0;
      if (this.getRootNode() !== other.getRootNode()) return 1 | 32 | 4;
      if (this.contains(other)) return 4 | 16;
      if (other.contains(this)) return 2 | 8;
      const all = [];
      const walk = (n) => {
        all.push(n);
        for (const child of n.childNodes) walk(child);
      };
      walk(this.getRootNode());
      return all.indexOf(this) < all.indexOf(other) ? 4 : 2;
    }
    appendChild(child) {
      return this.insertBefore(child, null);
    }
    insertBefore(child, reference, validated) {
      if (!(child instanceof Node)) throw new TypeError("Expected a Node");
      if (validated !== insertionToken) insertionValidity(this, child, reference ?? null, null);
      if (child.nodeType === 11) {
        for (const node of [...child.childNodes]) {
          this.insertBefore(node, reference, insertionToken);
        }
        return child;
      }
      const oldParent = child.parentNode;
      const wasConnected = !!oldParent && child.isConnected;
      if (child === reference) return child;
      if (oldParent) removedRangeNode(child);
      if (liveRanges.size) {
        const index = reference
          ? nodeIndex(reference) -
            Number(oldParent === this && nodeIndex(child) < nodeIndex(reference))
          : this.childNodes.length - Number(oldParent === this);
        insertedRangeNode(this, index);
      }
      host("insert", this._id, child._id, reference ? reference._id : "");
      setOwner(child, this.ownerDocument || this);
      const connected = this.isConnected;
      retainTree(child, connected);
      if (wasConnected) triggerDisconnected(child);
      if (oldParent) {
        notify(oldParent, "childList", {
          removedNodes: [child],
          addedNodes: [],
        });
      }
      notify(this, "childList", { removedNodes: [], addedNodes: [child] });
      // Callbacks above may have moved the parent, so this asks again only then.
      if (wasConnected ? this.isConnected : connected) {
        prepareInserted(child);
        triggerConnected(child);
        if (isScript(this)) prepareScript(this);
      }
      return child;
    }
    removeChild(child) {
      if (child?.parentNode !== this) {
        fail("NotFoundError", "Node is not a child");
      }
      const wasConnected = child.isConnected;
      removedRangeNode(child);
      retainTree(child, false);
      host("remove", child._id);
      notify(this, "childList", { removedNodes: [child], addedNodes: [] });
      if (wasConnected) {
        triggerDisconnected(child);
      }
      return child;
    }
    replaceChild(child, old) {
      if (!(child instanceof Node)) throw new TypeError("Expected a Node");
      insertionValidity(this, child, old, old);
      if (child === old) return old;
      this.insertBefore(child, old, insertionToken);
      this.removeChild(old);
      return old;
    }
    replaceChildren(...values) {
      for (const child of [...this.childNodes]) this.removeChild(child);
      this.append(...values);
    }
    append(...values) {
      this.appendChild(nodesIntoNode(this.ownerDocument || this, values));
    }
    prepend(...values) {
      this.insertBefore(nodesIntoNode(this.ownerDocument || this, values), this.firstChild);
    }
    before(...values) {
      const parent = this.parentNode;
      if (!parent) return;
      let previous = this.previousSibling;
      while (previous && values.includes(previous)) previous = previous.previousSibling;
      const node = nodesIntoNode(this.ownerDocument, values);
      parent.insertBefore(node, previous ? previous.nextSibling : parent.firstChild);
    }
    after(...values) {
      const parent = this.parentNode;
      if (!parent) return;
      const next = viableNextSibling(this, values);
      parent.insertBefore(nodesIntoNode(this.ownerDocument, values), next);
    }
    replaceWith(...values) {
      const parent = this.parentNode;
      if (!parent) return;
      const next = viableNextSibling(this, values);
      const node = nodesIntoNode(this.ownerDocument, values);
      if (this.parentNode === parent) parent.replaceChild(node, this);
      else parent.insertBefore(node, next);
    }
    remove() {
      this.parentNode?.removeChild(this);
    }
    cloneNode(deep = false) {
      return wrap(host("clone", this._id, String(!!deep)), this.ownerDocument);
    }
    normalize() {
      if (mutationObservers.size === 0) {
        let previous = null;
        for (const child of [...this.childNodes]) {
          if (child.nodeType === 3) {
            if (child.data === "") child.remove();
            else if (previous) {
              previous.data += child.data;
              child.remove();
            } else previous = child;
          } else {
            previous = null;
            child.normalize();
          }
        }
        return;
      }
      // Track mutations for MutationObserver childList records.
      const removed = [], added = [];
      function walk(node) {
        if (node.childNodes?.length) node.childNodes.forEach(walk);
      }
      walk(this);
      let previous = null;
      for (const child of [...this.childNodes]) {
        if (child.nodeType === 3) {
          if (child.data === "") {
            removed.push(child);
            child.remove();
          } else if (previous) {
            const oldLen = previous.length;
            previous.data += child.data;
            const newLen = previous.length;
            removed.push(child);
            added.push(previous);
            child.remove();
          } else previous = child;
        } else {
          previous = null;
          child.normalize();
        }
      }
      if (removed.length || added.length) {
        notify(this, "childList", { removedNodes: new NodeList(removed), addedNodes: new NodeList(added) });
      }
    }
    addEventListener(type, callback, options = {}) {
      if (!callback) return;
      const capture =
        typeof options === "boolean" ? options : !!options.capture;
      const key = String(type) + ":" + capture;
      let callbacks = this._callbacks.get(key);
      if (!callbacks) this._callbacks.set(key, (callbacks = new Map()));
      if (callbacks.has(callback)) return;
      const wrapped = (event) => {
        try {
          typeof callback === "function"
            ? callback.call(this, event)
            : callback.handleEvent(event);
        } catch (error) {
          report(error);
        }
      };
      callbacks.set(callback, wrapped);
      super.addEventListener(type, wrapped, options);
      if (this.getRootNode() === document) connected.set(this._id, this);
    }
    removeEventListener(type, callback, options = {}) {
      const capture =
        typeof options === "boolean" ? options : !!options.capture;
      const wrapped = this._callbacks
        .get(String(type) + ":" + capture)
        ?.get(callback);
      if (wrapped) {
        super.removeEventListener(type, wrapped, options);
        this._callbacks.get(String(type) + ":" + capture).delete(callback);
      }
    }
  }
  for (const [name, value] of Object.entries({
    ELEMENT_NODE: 1,
    ATTRIBUTE_NODE: 2,
    TEXT_NODE: 3,
    CDATA_SECTION_NODE: 4,
    ENTITY_REFERENCE_NODE: 5,
    ENTITY_NODE: 6,
    PROCESSING_INSTRUCTION_NODE: 7,
    COMMENT_NODE: 8,
    DOCUMENT_NODE: 9,
    DOCUMENT_TYPE_NODE: 10,
    DOCUMENT_FRAGMENT_NODE: 11,
    NOTATION_NODE: 12,
    DOCUMENT_POSITION_DISCONNECTED: 1,
    DOCUMENT_POSITION_PRECEDING: 2,
    DOCUMENT_POSITION_FOLLOWING: 4,
    DOCUMENT_POSITION_CONTAINS: 8,
    DOCUMENT_POSITION_CONTAINED_BY: 16,
    DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC: 32,
  })) {
    Object.defineProperty(Node, name, { value, configurable: true, enumerable: true });
    Object.defineProperty(Node.prototype, name, { value, configurable: true, enumerable: true });
  }
  class CharacterData extends Node {
    get data() {
      return this.nodeValue;
    }
    set data(value) {
      this.nodeValue = value;
    }
    get length() {
      return this.data.length;
    }
    substringData(offset, count) {
      if (offset > this.length) fail("IndexSizeError", "Offset exceeds data");
      return this.data.substring(offset, offset + count);
    }
    appendData(value) {
      this.replaceData(this.length, 0, value);
    }
    insertData(offset, value) {
      this.replaceData(offset, 0, value);
    }
    deleteData(offset, count) {
      this.replaceData(offset, count, "");
    }
    replaceData(offset, count, value) {
      if (offset > this.length) fail("IndexSizeError", "Offset exceeds data");
      value = String(value);
      count = Math.min(Number(count) >>> 0, this.length - offset);
      const old = this.data;
      host(
        "setText",
        this._id,
        old.slice(0, offset) + value + old.slice(offset + count),
      );
      changedRangeData(this, offset, count, value.length);
      notify(this, "characterData", { oldValue: old });
    }
  }
  class Text extends CharacterData {
    splitText(offset) {
      if (offset > this.length) fail("IndexSizeError", "Offset exceeds text");
      const next = this.ownerDocument.createTextNode(this.data.slice(offset));
      const old = this.data;
      if (this.parentNode) this.parentNode.insertBefore(next, this.nextSibling);
      eachRange((range) => {
        for (const point of [range._start, range._end]) {
          if (point[0] === this && point[1] > offset) {
            point[0] = next;
            point[1] -= offset;
          } else if (
            this.parentNode && point[0] === this.parentNode &&
            point[1] === nodeIndex(this) + 1
          ) point[1]++;
        }
      });
      host("setText", this._id, old.slice(0, offset));
      notify(this, "characterData", { oldValue: old });
      return next;
    }
    get wholeText() {
      let node = this;
      while (node.previousSibling?.nodeType === 3) node = node.previousSibling;
      let result = "";
      while (node?.nodeType === 3) {
        result += node.data;
        node = node.nextSibling;
      }
      return result;
    }
  }
  class Comment extends CharacterData {}
  class CDATASection extends Text {
    constructor(token, descriptor) {
      if (token !== internalToken) throw new TypeError("Illegal constructor");
      super(descriptor, descriptor);
    }
  }
  class ProcessingInstruction extends CharacterData {
    get target() {
      const info = host("info", this._id);
      return info.localName;
    }
  }
  class DocumentType extends Node {
    constructor(token, descriptor) {
      if (token !== internalToken) throw new TypeError("Illegal constructor");
      super(descriptor.root, host("info", descriptor.root));
    }
    get name() { return this._name || ""; }
    get publicId() { return this._publicId || ""; }
    get systemId() { return this._systemId || ""; }
    cloneNode(deep = false) {
      const target = component("clone", this._id, deep);
      const doc = this.ownerDocument || document;
      return new DocumentType(internalToken, { root: target, name: this.name, publicId: this.publicId, systemId: this.systemId });
    }
  }
  class DOMImplementation {
    createDocumentType(qualifiedName, publicId, systemId) {
      const target = component("createDocumentType", qualifiedName, publicId, systemId);
      return new DocumentType(internalToken, { root: target, name: qualifiedName, publicId, systemId });
    }
    createDocument(namespace, qualifiedName, doctype) {
      const id = component("createDocument", namespace || "", qualifiedName);
      return wrap(id, this._document || document);
    }
    createHTMLDocument(title) {
      const doc = new Document();
      const wrapper = doc.createElement("html");
      wrapper.append(doc.createElement("head"), doc.createElement("body"));
      doc.appendChild(wrapper);
      if (title !== undefined) doc.title = String(title);
      doc._readyState = "complete";
      return doc;
    }
    hasFeature() { return true; }
  }
  class DocumentFragment extends Node {
    querySelector(selector) {
      return wrap(
        host("queryIn", this._id, String(selector)),
        this.ownerDocument,
      );
    }
    querySelectorAll(selector) {
      const nodes = host("queryAllIn", this._id, String(selector)).map((id) =>
        wrap(id, this.ownerDocument),
      );
      return nodeList(() => nodes);
    }
    getElementById(id) {
      return (
        [...this.querySelectorAll("[id]")].find((n) => n.id === String(id)) ||
        null
      );
    }
  }
  // https://dom.spec.whatwg.org/#retarget : the node as seen from `scope`'s tree.
  function shadowIncludingInclusiveAncestor(ancestor, node) {
    for (let current = node; current; ) {
      if (current === ancestor) return true;
      current = current.parentNode || (current instanceof ShadowRoot ? current.host : null);
    }
    return false;
  }
  function retarget(node, scope) {
    while (node) {
      const root = node.getRootNode();
      if (!(root instanceof ShadowRoot) || shadowIncludingInclusiveAncestor(root, scope))
        return node;
      node = root.host;
    }
    return null;
  }
  class ShadowRoot extends DocumentFragment {
    constructor(token, descriptor) {
      if (token !== shadowToken) fail("TypeError", "Illegal constructor");
      super(descriptor.root, host("info", descriptor.root));
      shadowDescriptors.set(this, descriptor);
      setOwner(this, wrap(descriptor.host)?.ownerDocument || document);
    }
    get host() { return wrap(shadowDescriptors.get(this).host); }
    get activeElement() {
      const focused = wrap(host("active"), this.ownerDocument);
      const candidate = focused && retarget(focused, this);
      return candidate && candidate.getRootNode() === this ? candidate : null;
    }
    get mode() { return shadowDescriptors.get(this).mode; }
    get delegatesFocus() { return shadowDescriptors.get(this).delegates_focus; }
    get innerHTML() {
      return [...this.childNodes]
        .map((child) => host("serialize", child._id))
        .join("");
    }
    set innerHTML(value) {
      elementInnerHTMLSet.call(this, value);
    }
    getElementById(id) {
      return (
        [...this.querySelectorAll("[id]")].find((n) => n.id === String(id)) ||
        null
      );
    }
  }
  const cssName = (name) =>
    String(name)
      .replace(/[A-Z]/g, (c) => "-" + c.toLowerCase())
      .replace(/^css-float$/, "float");
  class CSSStyleDeclaration {
    constructor(element, computed = false, pseudo = "") {
      this._element = element;
      this._computed = computed;
      this._pseudo = pseudo;
      return new Proxy(this, {
        get(target, key, receiver) {
          if (key in target || typeof key !== "string")
            return Reflect.get(target, key, receiver);
          if (/^\d+$/.test(key)) return target.item(Number(key));
          return target.getPropertyValue(cssName(key));
        },
        set(target, key, value, receiver) {
          if (key in target || typeof key !== "string")
            return Reflect.set(target, key, value, receiver);
          target.setProperty(cssName(key), value);
          return true;
        },
        has(target, key) {
          if (key in target || typeof key !== "string") return key in target;
          return host("supportsProperty", cssName(key), "initial");
        },
      });
    }
    get cssText() {
      // A computed declaration never answers from the inline style.
      return this._computed ? "" : host("inlineCSS", this._element._id);
    }
    set cssText(value) {
      if (this._computed)
        fail("NoModificationAllowedError", "Computed style is readonly");
      this._element.setAttribute("style", String(value));
    }
    // The block's longhands, in order (CSSOM: shorthands count as their longhands).
    get length() {
      return this._computed ? 0 : host("inlineNames", this._element._id).length;
    }
    item(index) {
      if (this._computed) return "";
      return host("inlineNames", this._element._id)[Number(index) >>> 0] ?? "";
    }
    getPropertyValue(name) {
      return host(
        this._computed ? "computed" : "inlineProperty",
        this._element._id,
        String(name),
        this._pseudo,
      );
    }
    setProperty(name, value, priority = "") {
      if (this._computed)
        fail("NoModificationAllowedError", "Computed style is readonly");
      priority = String(priority ?? "").toLowerCase();
      if (priority && priority !== "important") return;
      const old = this._element.getAttribute("style");
      // The host applies CSSOM rules: an invalid declaration or an unchanged block is
      // not a mutation.
      const changed = host(
        priority ? "styleSetImportant" : "styleSet",
        this._element._id,
        String(name),
        String(value === null ? "" : value),
      );
      if (!changed) return;
      notify(this._element, "attributes", {
        attributeName: "style",
        oldValue: old,
      });
      flushComponents();
    }
    removeProperty(name) {
      const old = this.getPropertyValue(name);
      this.setProperty(name, "");
      return old;
    }
    getPropertyPriority(name) {
      if (this._computed) return "";
      return host("inlinePriority", this._element._id, String(name));
    }
  }
  class Element extends Node {
    get tagName() {
      return this.nodeName;
    }
    get localName() {
      return this._info.localName;
    }
    get namespaceURI() {
      return this._info.namespaceURI;
    }
    get prefix() {
      return this._info.prefix;
    }
    querySelector(selector) {
      return wrap(
        host("queryIn", this._id, String(selector)),
        this.ownerDocument,
      );
    }
    querySelectorAll(selector) {
      const nodes = host("queryAllIn", this._id, String(selector)).map((id) =>
        wrap(id, this.ownerDocument),
      );
      return nodeList(() => nodes);
    }
    matches(selector) {
      return host("matches", this._id, String(selector));
    }
    closest(selector) {
      return wrap(
        host("closest", this._id, String(selector)),
        this.ownerDocument,
      );
    }
    getElementsByTagName(name) {
      return nodeList(() => [...this.querySelectorAll(String(name))], true, null, true, "structure");
    }
    getElementsByClassName(names) {
      return nodeList(
        () => [
          ...this.querySelectorAll(
            String(names)
              .trim()
              .split(/\s+/)
              .map((n) => "." + cssEscape(n))
              .join(""),
          ),
        ],
        true,
      );
    }
    getAttribute(name) {
      name = String(name);
      return host(
        "attr",
        this._id,
        this.namespaceURI === "http://www.w3.org/1999/xhtml"
          ? name.toLowerCase()
          : name,
      );
    }
    hasAttribute(name) {
      return this.getAttribute(name) !== null;
    }
    setAttribute(name, value) {
      name = String(name);
      if (this.namespaceURI === "http://www.w3.org/1999/xhtml")
        name = name.toLowerCase();
      if (!/^[^\s"'<>/=]+$/.test(name))
        fail("InvalidCharacterError", "Invalid attribute name");
      const old = this.getAttribute(name);
      host("setAttr", this._id, name, String(value));
      if (name === "src" && isScript(this) && this.isConnected)
        prepareScript(this);
      if (name.startsWith("on")) {
        setInlineHandler(this, name, String(value));
      }
      notify(this, "attributes", { attributeName: name, oldValue: old });
      flushComponents();
    }
    removeAttribute(name) {
      const old = this.getAttribute(name);
      detachAttribute(this, null, String(name));
      host("removeAttr", this._id, String(name));
      if (String(name).startsWith("on")) this[name] = null;
      if (old !== null) {
        notify(this, "attributes", {
          attributeName: String(name),
          oldValue: old,
        });
        flushComponents();
      }
    }
    toggleAttribute(name, force) {
      const add = force === undefined ? !this.hasAttribute(name) : !!force;
      if (add) this.setAttribute(name, "");
      else this.removeAttribute(name);
      return add;
    }
    getAttributeNS(namespace, name) {
      return host("attrNS", this._id, String(namespace || ""), String(name));
    }
    hasAttributeNS(namespace, name) {
      return this.getAttributeNS(namespace, name) !== null;
    }
    setAttributeNS(namespace, name, value) {
      host(
        "setAttrNS",
        this._id,
        String(namespace || ""),
        String(name),
        String(value),
      );
      notify(this, "attributes", {
        attributeName: String(name),
        oldValue: null,
      });
      flushComponents();
    }
    removeAttributeNS(namespace, name) {
      const attr = [...this.attributes].find(
        (a) => a.namespaceURI === namespace && a.localName === name,
      );
      if (attr) {
        const old = attr.value;
        detachAttribute(this, attr.namespaceURI, attr.localName);
        // The native qualified-name operation removes this namespace/name pair.
        host("removeAttrNS", this._id, String(namespace || ""), String(name));
        notify(this, "attributes", { attributeName: String(name), attributeNamespace: namespace || null, oldValue: old });
      }
    }
    get attributes() {
      return this._attributes || (this._attributes = makeNamedNodeMap(this));
    }
    hasAttributes() { return this.attributes.length !== 0; }
    getAttributeNames() { return [...this.attributes].map(attr => attr.name); }
    getAttributeNode(name) { return this.attributes.getNamedItem(name); }
    getAttributeNodeNS(namespace, name) { return this.attributes.getNamedItemNS(namespace, name); }
    setAttributeNode(attr) { return this.attributes.setNamedItem(attr); }
    setAttributeNodeNS(attr) { return this.attributes.setNamedItemNS(attr); }
    removeAttributeNode(attr) {
      if (attr.ownerElement !== this) fail("NotFoundError", "Attribute does not belong to this element");
      return this.attributes.removeNamedItemNS(attr.namespaceURI, attr.localName);
    }
    getElementsByTagNameNS(namespace, localName) {
      return nodeList(() => [...this.querySelectorAll("*")].filter(node =>
        (namespace === "*" || node.namespaceURI === (namespace || null)) &&
        (localName === "*" || node.localName === localName)), true);
    }
    get id() {
      return this.getAttribute("id") || "";
    }
    set id(value) {
      this.setAttribute("id", value);
    }
    get className() {
      return this.getAttribute("class") || "";
    }
    set className(value) {
      this.setAttribute("class", value);
    }
    get classList() { return this._classList || (this._classList = makeTokenList(this, "class")); }
    set classList(value) { this.classList.value = String(value); }
    get dataset() {
      if (this._dataset) return this._dataset;
      const element = this;
      const attr = (name) =>
        "data-" + String(name).replace(/[A-Z]/g, (c) => "-" + c.toLowerCase());
      return (this._dataset = new Proxy(
        {},
        {
          get(_target, key) {
            if (typeof key === "string")
              return element.getAttribute(attr(key)) ?? undefined;
          },
          set(_target, key, value) {
            element.setAttribute(attr(key), String(value));
            return true;
          },
          deleteProperty(_target, key) {
            element.removeAttribute(attr(key));
            return true;
          },
          ownKeys() {
            return [...element.attributes]
              .filter((a) => a.name.startsWith("data-"))
              .map((a) =>
                a.name.slice(5).replace(/-([a-z])/g, (_, c) => c.toUpperCase()),
              );
          },
          getOwnPropertyDescriptor() {
            return { enumerable: true, configurable: true };
          },
        },
      ));
    }
    get style() {
      return this._style || (this._style = new CSSStyleDeclaration(this));
    }
    set style(value) {
      this.style.cssText = value;
    }
    get innerHTML() {
      return [...this.childNodes]
        .map((child) => host("serialize", child._id))
        .join("");
    }
    set innerHTML(value) {
      const children = liveRanges.size ? [...this.childNodes] : [];
      const old = detachChildren(this);
      host("innerHTML", this._id, String(value));
      replacedRangeChildren(this, children);
      if (mutationObservers.size) {
        notify(this, "childList", {
          removedNodes: old,
          addedNodes: [...this.childNodes],
        });
      }
    }
    get outerHTML() {
      return host("serialize", this._id);
    }
    set outerHTML(value) {
      if (!this.parentNode) return;
      const context = this.ownerDocument.createElement(
        this.parentElement?.localName || "body",
      );
      context.innerHTML = String(value);
      this.replaceWith(...context.childNodes);
    }
    insertAdjacentHTML(position, html) {
      position = String(position).toLowerCase();
      const outside = position === "beforebegin" || position === "afterend";
      if (!outside && position !== "afterbegin" && position !== "beforeend")
        fail("SyntaxError", "Invalid insertion position");
      let context = outside ? this.parentNode : this;
      if (!context || context.nodeType === 9)
        fail("NoModificationAllowedError", "Insertion needs a parent element");
      if (
        context.nodeType !== 1 ||
        (context.namespaceURI === "http://www.w3.org/1999/xhtml" &&
          context.localName === "html")
      )
        context = this.ownerDocument.createElement("body");
      const fragment = this.ownerDocument.createElementNS(
        context.namespaceURI,
        context.localName,
      );
      fragment.innerHTML = String(html);
      this.insertAdjacentElementList(position, [...fragment.childNodes]);
    }
    insertAdjacentElementList(position, nodes) {
      switch (String(position).toLowerCase()) {
        case "beforebegin":
          this.before(...nodes);
          break;
        case "afterend":
          this.after(...nodes);
          break;
        case "afterbegin":
          this.prepend(...nodes);
          break;
        case "beforeend":
          this.append(...nodes);
          break;
        default:
          fail("SyntaxError", "Invalid insertion position");
      }
    }
    insertAdjacentElement(position, element) {
      this.insertAdjacentElementList(position, [element]);
      return element;
    }
    insertAdjacentText(position, text) {
      this.insertAdjacentElementList(position, [
        this.ownerDocument.createTextNode(text),
      ]);
    }
    getBoundingClientRect() {
      return DOMRect.fromRect(host("rect", this._id));
    }
    getClientRects() {
      return host("clientRects", this._id).map(rect=>DOMRect.fromRect(rect));
    }
    get clientWidth() {
      return Math.floor(host("clientBox", this._id).width);
    }
    get clientHeight() {
      return Math.floor(host("clientBox", this._id).height);
    }
    get clientLeft() {
      return Math.round(host("clientBox", this._id).left);
    }
    get clientTop() {
      return Math.round(host("clientBox", this._id).top);
    }
    get offsetWidth() {
      return Math.round(host("offsetBox", this._id).width);
    }
    get offsetHeight() {
      return Math.round(host("offsetBox", this._id).height);
    }
    get offsetLeft() {
      return Math.round(host("offsetBox", this._id).x);
    }
    get offsetTop() {
      return Math.round(host("offsetBox", this._id).y);
    }
    get offsetParent() {
      return wrap(host("offsetBox", this._id).parent);
    }
    get scrollWidth() {
      return Math.round(host("scrollSize", this._id).width);
    }
    get scrollHeight() {
      return Math.round(host("scrollSize", this._id).height);
    }
    get value() {
      if (this.localName === "select")
        return (
          [...this.options].find((n) => n.selected)?.value ||
          this.options[0]?.value ||
          ""
        );
      if (this.localName === "option")
        return this.getAttribute("value") ?? this.textContent;
      return host("inputValue", this._id);
    }
    set value(value) {
      if (this.localName === "select") {
        for (const option of this.options)
          option.selected = option.value === String(value);
      } else {
        this.setAttribute("value", String(value));
        host("setInputValue", this._id, String(value));
      }
    }
    get checked() {
      return host("checked", this._id);
    }
    set checked(value) {
      host("setChecked", this._id, String(!!value));
    }
    get defaultChecked() {
      return this.hasAttribute("checked");
    }
    set defaultChecked(value) {
      this.toggleAttribute("checked", value);
    }
    get defaultValue() {
      return this.getAttribute("value") || "";
    }
    set defaultValue(value) {
      this.setAttribute("value", String(value));
    }
    get selected() {
      return this.hasAttribute("selected");
    }
    set selected(value) {
      this.toggleAttribute("selected", value);
    }
    get selectedIndex() {
      return [...this.options].findIndex((n) => n.selected);
    }
    set selectedIndex(value) {
      [...this.options].forEach((n, i) => (n.selected = i === Number(value)));
    }
    get options() {
      return this.getElementsByTagName("option");
    }
    get type() {
      return (
        this.getAttribute("type") ||
        (["input"].includes(this.localName) ? "text" : "")
      );
    }
    set type(value) {
      this.setAttribute("type", value);
    }
    get files() {
      if (this.type !== "file") return null;
      const fileList = this._files || [];
      return {
        length: fileList.length,
        item(index) { return fileList[index] || null; },
        [Symbol.iterator]: function* () { for (const f of fileList) yield f; },
        ...fileList
      };
    }
    get disabled() {
      return this.hasAttribute("disabled");
    }
    set disabled(value) {
      this.toggleAttribute("disabled", value);
    }
    get name() {
      return this.getAttribute("name") || "";
    }
    set name(value) {
      this.setAttribute("name", value);
    }
    get href() {
      const value = this.getAttribute("href");
      return value === null ? "" : new URL(value, this.ownerDocument.URL).href;
    }
    set href(value) {
      this.setAttribute("href", value);
    }
    get src() {
      return new URL(this.getAttribute("src") || "", this.ownerDocument.URL)
        .href;
    }
    set src(value) {
      this.setAttribute("src", value);
    }
    focus() {
      const previous = host("active");
      if (previous === this._id) return;
      host("focus", this._id);
      globalThis.__wega_focus_events(previous, host("active"));
    }
    blur() {
      if (host("active") !== this._id) return;
      host("blur");
      globalThis.__wega_focus_events(this._id, null);
    }
    click() {
      if (this._clicking || this.hasAttribute("disabled")) return;
      this._clicking = true;
      try {
        const Mouse = globalThis.MouseEvent || Event;
        const event = new Mouse("click", {
          bubbles: true,
          cancelable: true,
          composed: true,
          detail: 1,
        });
        // Activation behaviour (links, submit buttons, checkboxes) runs natively.
        if (this.dispatchEvent(event)) host("activate", this._id);
      } finally {
        this._clicking = false;
      }
    }
    attachShadow(options) {
      const descriptor = component("shadowAttach", this._id, String(options?.mode), !!options?.delegatesFocus);
      return shadowWrapper(descriptor);
    }
    get shadowRoot() { return shadowWrapper(component("shadowRoot", this._id)); }
    get assignedSlot() { return wrap(component("assignedSlot", this._id)); }
  }
  function upgradeElement(element, definition) {
    const constructor = componentConstructors.get(definition);
    if (!constructor || !component("customBegin", element._id, definition)) return;
    Object.setPrototypeOf(element, constructor.prototype);
    constructionStack.push({ element, constructor, used: false });
    let success = false;
    try {
      const result = Reflect.construct(constructor, [], constructor);
      if (result !== element) fail("TypeError", "Custom element constructor returned a different object");
      success = true;
    } catch (error) { report(error); }
    finally {
      constructionStack.pop();
      component("customComplete", element._id, success);
    }
    flushComponents();
  }
  function triggerConnected(node) {
    component("customConnected", node._id); flushComponents();
  }
  function triggerDisconnected(node) {
    component("customDisconnected", node._id); flushComponents();
  }
  class CustomElementRegistry {
    define(name, constructor, options) {
      if (typeof constructor !== "function" || !constructor.prototype) fail("TypeError", "Custom element constructor must be constructible");
      const identity = constructorDefinitions.get(constructor)?.constructorIdentity || ++constructorIdentity;
      const nameString = String(name);
      const extendsName = options?.extends === undefined ? "" : String(options.extends);
      component("customPreflight", nameString, identity, extendsName);
      const callbacks = Object.create(null);
      for (const name of ["connectedCallback", "disconnectedCallback", "adoptedCallback", "attributeChangedCallback"]) {
        const callback = constructor.prototype[name];
        if (callback !== undefined && typeof callback !== "function") fail("TypeError", name + " must be callable");
        callbacks[name] = callback;
      }
      const observed = callbacks.attributeChangedCallback ? Array.from(constructor.observedAttributes || [], String) : [];
      const definition = component("customDefine", nameString, identity, JSON.stringify({ observed, extends: extendsName || undefined }));
      constructorDefinitions.set(constructor, { ...definition, constructorIdentity: identity });
      componentConstructors.set(definition.id, constructor);
      componentCallbacks.set(definition.id, callbacks);
      componentWaiters.get(definition.name)?.resolve(constructor);
      componentWaiters.delete(definition.name);
      for (const id of component("customCandidates", document._id, definition.id)) upgradeElement(wrap(id), definition.id);
    }
    get(name) {
      const definition = component("customDefinition", String(name));
      return definition ? componentConstructors.get(definition.id) : undefined;
    }
    getName(constructor) { return constructorDefinitions.get(constructor)?.name || null; }
    whenDefined(name) {
      name = String(name);
      if (!component("customNameValid", name)) return Promise.reject(new SyntaxError("Invalid custom element name"));
      const existing = this.get(name);
      if (existing) return Promise.resolve(existing);
      if (!componentWaiters.has(name)) {
        let resolve;
        const promise = new Promise(done => { resolve = done; });
        componentWaiters.set(name, { promise, resolve });
      }
      return componentWaiters.get(name).promise;
    }
    upgrade(root) {
      if (!(root instanceof Node)) fail("TypeError", "upgrade requires a Node");
      for (const [definition] of componentConstructors) {
        for (const id of component("customCandidates", root._id, definition)) upgradeElement(wrap(id), definition);
      }
    }
  }
  const customElements = new CustomElementRegistry();
  // Captured before the generated layer brand-checks Element.prototype;
  // ShadowRoot reuses the semantic fragment-parsing setter.
  const elementInnerHTMLSet = Object.getOwnPropertyDescriptor(Element.prototype, "innerHTML").set;
  class HTMLElement extends Element {
    constructor(id, info) {
      if ((id !== undefined || info !== undefined) && !constructingNode) throw new TypeError("Illegal constructor");
      const construction = constructionStack[constructionStack.length - 1];
      if (id === undefined && info === undefined && construction?.constructor === new.target) {
        if (construction.used) fail("TypeError", "Custom element already constructed");
        construction.used = true;
        return construction.element;
      }
      if (id === undefined || info === undefined) {
        const definition = constructorDefinitions.get(new.target);
        if (!definition) fail("TypeError", "Illegal constructor");
        id = component("customConstruct", definition.id);
        info = host("info", id);
      }
      super(id, info);
      cache.set(id, weak ? new WeakRef(this) : this);
      host("retain", id);
      finalizer?.register(this, id);
    }
  }
  Object.defineProperty(HTMLElement.prototype, "contentEditable", {
    get() {
      const val = this.getAttribute("contenteditable");
      if (val === null) return "inherit";
      const lower = val.toLowerCase();
      if (lower === "" || lower === "true") return "true";
      if (lower === "false") return "false";
      if (lower === "plaintext-only") return "plaintext-only";
      return "inherit";
    },
    set(value) {
      const lower = String(value).toLowerCase();
      if (lower === "inherit") {
        this.removeAttribute("contenteditable");
      } else if (lower === "true" || lower === "false" || lower === "plaintext-only") {
        this.setAttribute("contenteditable", lower);
      } else {
        fail("SyntaxError", "Invalid contentEditable value");
      }
    },
  });
  Object.defineProperty(HTMLElement.prototype, "isContentEditable", {
    get() {
      let cur = this;
      while (cur && cur.nodeType === 1) {
        const ce = cur.contentEditable;
        if (ce === "true" || ce === "plaintext-only") return true;
        if (ce === "false") return false;
        cur = cur.parentElement;
      }
      return (this.ownerDocument || document).designMode === "on";
    },
  });
  class SVGElement extends Element {}
  class SVGGraphicsElement extends SVGElement {}
  class SVGGeometryElement extends SVGGraphicsElement {}
  const svgInterfaces = { SVGElement, SVGGraphicsElement, SVGGeometryElement }, svgConstructors = {};
  for (const [Base, names] of [
    [SVGGeometryElement, "path rect circle ellipse line polyline polygon"],
    [SVGGraphicsElement, "svg g a use image text defs symbol switch foreignObject"],
    [SVGElement, "title desc style script mask pattern marker filter stop linearGradient radialGradient clipPath"],
  ])
    for (const tag of names.split(" ")) {
      const name = `SVG${tag === "svg" ? "SVG" : tag[0].toUpperCase() + tag.slice(1)}Element`;
      svgInterfaces[name] = svgConstructors[tag] = { [name]: class extends Base {} }[name];
    }
  for (const key of [
    "title",
    "lang",
    "dir",
    "rel",
    "target",
    "htmlFor",
    "placeholder",
  ])
    Object.defineProperty(Element.prototype, key, {
      configurable: true,
      get() {
        return this.getAttribute(key === "htmlFor" ? "for" : key) || "";
      },
      set(value) {
        this.setAttribute(key === "htmlFor" ? "for" : key, value);
      },
    });

  function tokensChecked(tokens) {
    for (const token of tokens) {
      if (!token) fail("SyntaxError", "Token must not be empty");
      if (/[\t\n\f\r ]/.test(token)) fail("InvalidCharacterError", "Token contains ASCII whitespace");
    }
    return tokens;
  }
  const attributeCaches = privateWeakMap();
  function checkedAttributeName(namespace, name) {
    if (!/^[A-Za-z_][\w.:-]*$/.test(name) || name.split(":").length > 2)
      fail("InvalidCharacterError", "Invalid attribute name");
    const parts = name.split(":"), prefix = parts.length === 2 ? parts[0] : null;
    if ((prefix && !namespace) || (prefix === "xml" && namespace !== "http://www.w3.org/XML/1998/namespace") ||
        ((name === "xmlns" || prefix === "xmlns") !== (namespace === "http://www.w3.org/2000/xmlns/")))
      fail("NamespaceError", "Invalid attribute namespace");
    return { namespace: namespace || null, name, prefix, localName: parts.at(-1) };
  }
  function makeAttribute(ownerDocument, namespace, name, value) {
    const meta = checkedAttributeName(namespace, name);
    return new Attr(internalToken, { ...meta, value, owner: null, document: ownerDocument });
  }
  // The parser accepts names that script may not create, such as `@click` and `[value]`.
  function parsedAttribute(element, { namespaceURI, name, localName, value }) {
    return new Attr(internalToken, { namespace: namespaceURI || null, name, localName, prefix: null, value,
      owner: null, document: element.ownerDocument });
  }
  function attributesFor(element) {
    let cache = attributeCaches.get(element);
    if (!cache) attributeCaches.set(element, cache = new Map());
    return cache;
  }
  const attributeKey = (namespace, localName) => JSON.stringify([namespace || null, localName]);
  function attachedAttribute(element, meta) {
    const cache = attributesFor(element), key = attributeKey(meta.namespaceURI, meta.localName);
    let attr = cache.get(key);
    if (!attr) {
      attr = parsedAttribute(element, meta);
      attrData.get(attr).owner = element; cache.set(key, attr);
    }
    const state = attrData.get(attr);
    state.name = meta.name;
    state.prefix = meta.namespaceURI && meta.name.includes(":") ? meta.name.split(":")[0] : null;
    return attr;
  }
  function detachAttribute(element, namespace, localName) {
    const cache = attributeCaches.get(element), key = attributeKey(namespace, localName), attr = cache?.get(key);
    if (!attr) return;
    const state = attrData.get(attr);
    state.value = element.getAttributeNS(state.namespace, state.localName) ?? "";
    state.owner = null; cache.delete(key);
  }
  class Attr extends Node {
    constructor(token, state) {
      if (token !== internalToken) throw new TypeError("Illegal constructor");
      super("", { nodeType: 2, nodeName: state.name });
      attrData.set(this, state); setOwner(this, state.document);
    }
    get namespaceURI() { return attrData.get(this).namespace; }
    get prefix() { return attrData.get(this).prefix; }
    get localName() { return attrData.get(this).localName; }
    get name() { return attrData.get(this).name; }
    get nodeName() { return this.name; }
    get specified() { return true; }
    get ownerElement() { return attrData.get(this).owner; }
    get value() { const s = attrData.get(this); return s.owner ? s.owner.getAttributeNS(s.namespace, s.localName) ?? "" : s.value; }
    set value(value) { const s = attrData.get(this); if (s.owner) s.owner.setAttributeNS(s.namespace, s.name, value); else s.value = String(value); }
    get nodeValue() { return this.value; }
    set nodeValue(value) { this.value = value ?? ""; }
    get textContent() { return this.value; }
    set textContent(value) { this.value = value ?? ""; }
    get parentNode() { return null; }
    get parentElement() { return null; }
    get firstChild() { return null; }
    get lastChild() { return null; }
    get previousSibling() { return null; }
    get nextSibling() { return null; }
    get childNodes() { return this._childNodes || (this._childNodes = nodeList(() => [])); }
    get isConnected() { return false; }
    getRootNode() { return this; }
    cloneNode() { return makeAttribute(this.ownerDocument, this.namespaceURI, this.name, this.value); }
    appendChild() { fail("HierarchyRequestError", "Attributes have no children"); }
    insertBefore() { fail("HierarchyRequestError", "Attributes have no children"); }
  }
  class NamedNodeMap {
    constructor(token, element) {
      if (token !== internalToken) throw new TypeError("Illegal constructor");
      namedMapData.set(this, { element });
    }
    _read() { const { element } = namedMapData.get(this); return host("attributes", element._id).map(meta => attachedAttribute(element, meta)); }
    get length() { return this._read().length; }
    item(index) { return this._read()[index] || null; }
    getNamedItem(name) {
      const { element } = namedMapData.get(this);
      if (element.namespaceURI === HTML_NS) name = name.toLowerCase();
      return this._read().find(attr => attr.name === name) || null;
    }
    getNamedItemNS(namespace, localName) { return this._read().find(attr => attr.namespaceURI === (namespace || null) && attr.localName === localName) || null; }
    setNamedItem(attr) { return this.setNamedItemNS(attr); }
    setNamedItemNS(attr) {
      const { element } = namedMapData.get(this), state = attrData.get(attr);
      if (state.owner && state.owner !== element) fail("InUseAttributeError", "Attribute is already attached");
      const previous = this.getNamedItemNS(state.namespace, state.localName);
      if (previous === attr) return attr;
      const old = previous?.value;
      element.setAttributeNS(state.namespace, state.name, state.value);
      if (previous) { const s = attrData.get(previous); s.owner = null; s.value = old; }
      state.owner = element; state.document = element.ownerDocument; setOwner(attr, state.document);
      attributesFor(element).set(attributeKey(state.namespace, state.localName), attr);
      return previous;
    }
    removeNamedItem(name) {
      const attr = this.getNamedItem(name);
      if (!attr) fail("NotFoundError", "Attribute not found");
      return this.removeNamedItemNS(attr.namespaceURI, attr.localName);
    }
    removeNamedItemNS(namespace, localName) {
      const attr = this.getNamedItemNS(namespace, localName);
      if (!attr) fail("NotFoundError", "Attribute not found");
      namedMapData.get(this).element.removeAttributeNS(namespace, localName); return attr;
    }
    [Symbol.iterator]() { return this._read()[Symbol.iterator](); }
  }
  function makeNamedNodeMap(element) {
    const target = new NamedNodeMap(internalToken, element);
    const proxy = new Proxy(target, {
      get(target, key, receiver) {
        if (typeof key === "string" && /^(0|[1-9]\d*)$/.test(key)) return target.item(Number(key)) ?? undefined;
        const value = Reflect.get(target, key, receiver);
        return value === undefined && typeof key === "string" ? target.getNamedItem(key) ?? undefined : value;
      },
      ownKeys(target) { return target._read().map((_, index) => String(index)); },
      getOwnPropertyDescriptor(target, key) {
        if (typeof key === "string" && /^(0|[1-9]\d*)$/.test(key) && Number(key) < target.length)
          return { configurable: true, enumerable: true, value: target.item(Number(key)) };
        return Reflect.getOwnPropertyDescriptor(target, key);
      },
      has(target, key) { return Reflect.has(target, key) || (typeof key === "string" && (/^(0|[1-9]\d*)$/.test(key) ? Number(key) < target.length : !!target.getNamedItem(key))); },
    });
    namedMapData.set(proxy, namedMapData.get(target)); return proxy;
  }

  class DOMTokenList {
    constructor(token, element, attribute) {
      if (token !== internalToken) throw new TypeError("Illegal constructor");
      tokenData.set(this, { element, attribute });
    }
    get length() { return this._tokens().length; }
    _tokens() {
      const state = tokenData.get(this);
      return [...new Set((state.element.getAttribute(state.attribute) || "").split(/[\t\n\f\r ]+/).filter(Boolean))];
    }
    // DOMTokenList update steps: no attribute is created for an empty set.
    _write(tokens) {
      const state = tokenData.get(this);
      if (!tokens.length && !state.element.hasAttribute(state.attribute)) return;
      state.element.setAttribute(state.attribute, tokens.join(" "));
    }
    item(index) { return this._tokens()[index] ?? null; }
    contains(token) { return this._tokens().includes(String(token)); }
    add(...tokens) { tokensChecked(tokens); this._write([...new Set([...this._tokens(), ...tokens])]); }
    remove(...tokens) { tokensChecked(tokens); this._write(this._tokens().filter(token => !tokens.includes(token))); }
    toggle(token, force) {
      tokensChecked([token]);
      const tokens = this._tokens();
      if (tokens.includes(token)) {
        if (force) return true;
        this._write(tokens.filter((t) => t !== token));
        return false;
      }
      if (force === undefined || force) { this._write([...tokens, token]); return true; }
      return false;
    }
    replace(token, replacement) {
      // replace() checks both for emptiness before either for whitespace.
      if (!token || !replacement) fail("SyntaxError", "Token must not be empty");
      tokensChecked([token, replacement]);
      const tokens = this._tokens();
      if (!tokens.includes(token)) return false;
      // Ordered-set replace: the first of either becomes replacement, others go.
      const first = tokens.findIndex((t) => t === token || t === replacement);
      this._write(tokens.filter((t, i) => i === first || (t !== token && t !== replacement)).map((t, i) => (i === first ? replacement : t)));
      return true;
    }
    supports(token) {
      const state = tokenData.get(this);
      if (state.attribute !== "sandbox") throw new TypeError("This token list has no supported-token vocabulary");
      return ["allow-downloads", "allow-forms", "allow-modals", "allow-orientation-lock", "allow-pointer-lock", "allow-popups", "allow-popups-to-escape-sandbox", "allow-presentation", "allow-same-origin", "allow-scripts", "allow-storage-access-by-user-activation", "allow-top-navigation", "allow-top-navigation-by-user-activation", "allow-top-navigation-to-custom-protocols"].includes(token.toLowerCase());
    }
    get value() { const s = tokenData.get(this); return s.element.getAttribute(s.attribute) || ""; }
    set value(value) { const s = tokenData.get(this); s.element.setAttribute(s.attribute, value); }
    toString() { return this.value; }
    [Symbol.iterator]() { return this._tokens()[Symbol.iterator](); }
  }
  function makeTokenList(element, attribute) {
    const target = new DOMTokenList(internalToken, element, attribute);
    const proxy = new Proxy(target, { get(target, key, receiver) {
      if (typeof key === "string" && /^(0|[1-9]\d*)$/.test(key)) return target._tokens()[Number(key)];
      return Reflect.get(target, key, receiver);
    }});
    tokenData.set(proxy, tokenData.get(target)); return proxy;
  }

  // Cross-frame references are host-backed facades keyed by the browser-issued frame key, never
  // the other realm's objects. The facade exposes only the cross-origin-safe Window surface;
  // same-origin synchronous DOM access is not bridged (contentDocument is always null).
  const frameProxies = new Map();
  const SAFE_WINDOW_KEYS = new Set(["postMessage", "closed", "length", "frames", "parent", "top", "window", "self", "opener", "location", "focus", "blur"]);
  const securityError = (what) => new DOMException(
    `Blocked a frame from accessing a ${what}.`, "SecurityError");
  function postToFrame(kind, key, message, targetOrigin, transfer) {
    if (targetOrigin !== null && typeof targetOrigin === "object") {
      transfer = targetOrigin.transfer || [];
      targetOrigin = targetOrigin.targetOrigin === undefined ? "/" : targetOrigin.targetOrigin;
    }
    targetOrigin = String(targetOrigin);
    if (targetOrigin !== "*" && targetOrigin !== "/") {
      let parsed;
      try { parsed = new URL(targetOrigin); } catch { throw new DOMException("Invalid target origin", "SyntaxError"); }
      targetOrigin = parsed.origin;
    }
    transfer = transfer ? [...transfer] : [];
    if (transfer.some((item) => !(item instanceof ArrayBuffer || item instanceof web.MessagePort)))
      throw new DOMException("Value is not transferable across frames", "DataCloneError");
    host("framePost", kind + ":" + key, targetOrigin, web.codec.encode(message, transfer));
  }
  // Scripts borrow an untouched JSON from a same-origin frame in case the page changed its own.
  // Realms share no objects, so this is the built-in as it was before any page script ran.
  const frameJSON = Object.create(Object.prototype, {
    parse: { value: JSON.parse, writable: true, configurable: true },
    stringify: { value: JSON.stringify, writable: true, configurable: true },
    [Symbol.toStringTag]: { value: "JSON", configurable: true },
  });
  function windowProxy(kind, key) {
    const id = kind + ":" + key;
    const cached = frameProxies.get(id);
    if (cached) return cached;
    const info = () => kind === "child" ? host("frameInfo", String(key)) : null;
    const location = {
      set href(value) { if (kind === "child") host("frameNavigate", "child:" + key, String(value)); },
      replace(value) { if (kind === "child") host("frameNavigate", "child:" + key, String(value)); },
    };
    const surface = {
      postMessage(message, targetOrigin = "/", transfer = []) { postToFrame(kind, key, message, targetOrigin, transfer); },
      get closed() { return kind === "child" ? info() === null : false; },
      get length() { return kind === "child" ? (info()?.length ?? 0) : 0; },
      get opener() { return null; },
      get location() { return location; },
      focus() {}, blur() {},
    };
    const proxy = new Proxy(Object.create(null), {
      get(_, name, receiver) {
        if (name === Symbol.toStringTag) return "Window";
        if (name === "window" || name === "self" || name === "frames") return proxy;
        if (name === "parent" || name === "top") return kind === "parent" || kind === "top" ? proxy : null;
        if (typeof name === "string" && SAFE_WINDOW_KEYS.has(name)) return surface[name];
        if (name === "document") {
          const docId = kind === "child"
            ? host("frameWindowDocument", String(key))
            : (kind === "parent" || kind === "top" ? host("frameParentDocument") : null);
          if (!docId) throw securityError("cross-origin frame");
          const d = wrap(docId);
          if (d) d._defaultView = proxy;
          return d;
        }
        if (typeof name === "symbol") return undefined;
        if (name === "JSON" && kind === "child" && info()?.sameOrigin) return frameJSON;
        // A named frame of the parent, such as `parent.frames["other"]`.
        if (kind === "parent" || (kind === "top" && host("frameRole").depth === 1)) {
          const sibling = host("frameSibling", name);
          if (sibling !== null) return windowProxy("sibling", sibling);
        }
        throw securityError(kind === "child" && info()?.sameOrigin
          ? "same-origin frame property"
          : "cross-origin frame");
      },
      set(_, name, value) {
        if (name === "location") { location.href = value; return true; }
        throw securityError("cross-origin frame");
      },
      has: (_, name) => typeof name === "string" && SAFE_WINDOW_KEYS.has(name),
      ownKeys: () => [],
      getOwnPropertyDescriptor: () => undefined,
      getPrototypeOf: () => null,
      setPrototypeOf: () => false,
      defineProperty() { throw securityError("cross-origin frame"); },
      deleteProperty() { throw securityError("cross-origin frame"); },
    });
    frameProxies.set(id, proxy);
    return proxy;
  }
  globalThis.__wega_frame_message = function() {
    for (const { origin, source, data } of host("frameTake")) {
      let message;
      try { message = web.codec.decode(data); } catch { continue; }
      const src = source === null ? null : windowProxy(source.kind, source.key ?? "0");
      // Delivered as a task, like every other message.
      setTimeout(() => {
        globalThis.dispatchEvent(web.messageEvent("message", { ...message, origin, source: src }));
      }, 0);
    }
  };
  class HTMLIFrameElement extends HTMLElement {
    get contentWindow() {
      if (!this.isConnected) return null;
      const info = host("frameWindow", this._id);
      return info ? windowProxy("child", info.key) : null;
    }
    get contentDocument() {
      if (!this.isConnected) return null;
      const docId = host("frameDocument", this._id);
      if (!docId) return null;
      const d = wrap(docId);
      if (d) d._defaultView = this.contentWindow;
      return d;
    }
    get loading() { return this.getAttribute("loading") === "lazy" ? "lazy" : "eager"; }
    set loading(value) { this.setAttribute("loading", String(value)); }
    get referrerPolicy() { return this.getAttribute("referrerpolicy") || ""; }
    set referrerPolicy(value) { this.setAttribute("referrerpolicy", String(value)); }
    get allow() { return this.getAttribute("allow") || ""; }
    set allow(value) { this.setAttribute("allow", String(value)); }
    getSVGDocument() { return null; }
    get src() { return this.getAttribute("src") || ""; }
    set src(value) { this.setAttribute("src", String(value)); }
    get srcdoc() { return this.getAttribute("srcdoc") || ""; }
    set srcdoc(value) { this.setAttribute("srcdoc", String(value)); }
    get name() { return this.getAttribute("name") || ""; }
    set name(value) { this.setAttribute("name", String(value)); }
    get width() { return this.getAttribute("width") || ""; }
    set width(value) { this.setAttribute("width", String(value)); }
    get height() { return this.getAttribute("height") || ""; }
    set height(value) { this.setAttribute("height", String(value)); }
    get sandbox() { return this._sandbox || (this._sandbox = makeTokenList(this, "sandbox")); }
    set sandbox(value) { this.sandbox.value = String(value); }
  }
  Object.defineProperty(Element.prototype, "form", {
    get() {
      if (
        ![
          "input",
          "button",
          "select",
          "textarea",
          "fieldset",
          "output",
          "object",
        ].includes(this.localName)
      )
        return undefined;
      const owner = this.getAttribute("form");
      if (owner !== null)
        return this.ownerDocument.getElementById(owner)?.localName === "form"
          ? this.ownerDocument.getElementById(owner)
          : null;
      return this.closest("form");
    },
  });
  class HTMLInputElement extends HTMLElement {}
  class HTMLTextAreaElement extends HTMLElement {}
  for (const C of [HTMLInputElement, HTMLTextAreaElement]) {
    Object.defineProperties(C.prototype, {
      selectionStart: {
        configurable: true,
        get() {
          return host("selectionRange", this._id)[0];
        },
        set(val) {
          const end = this.selectionEnd;
          this.setSelectionRange(val, Math.max(val, end));
        },
      },
      selectionEnd: {
        configurable: true,
        get() {
          return host("selectionRange", this._id)[1];
        },
        set(val) {
          const start = this.selectionStart;
          this.setSelectionRange(Math.min(start, val), val);
        },
      },
      select: {
        configurable: true,
        value() {
          this.setSelectionRange(0, (this.value || "").length);
        },
      },
      setSelectionRange: {
        configurable: true,
        value(start, end) {
          host("setSelectionRange", this._id, String(start), String(end));
        },
      },
    });
  }
  class ValidityState {
    constructor(element) {
      this._element = element;
    }
    get valueMissing() {
      const el = this._element;
      if (!el.hasAttribute("required")) return false;
      if (el.localName === "input") {
        if (el.type === "checkbox") return !el.checked;
        if (el.type === "radio") {
          const form = el.form;
          const group = form ? form.querySelectorAll(`input[type="radio"][name="${cssEscape(el.name)}"]`) : document.querySelectorAll(`input[type="radio"][name="${cssEscape(el.name)}"]`);
          return ![...group].some(r => r.checked);
        }
        return !el.value;
      }
      if (el.localName === "select") return el.selectedIndex < 0 || (el.value === "" && !el.multiple);
      if (el.localName === "textarea") return !el.value;
      return false;
    }
    get typeMismatch() {
      const el = this._element;
      if (el.localName !== "input" || !el.value) return false;
      if (el.type === "email") return !/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(el.value);
      if (el.type === "url") {
        try { new URL(el.value); return false; } catch { return true; }
      }
      return false;
    }
    get patternMismatch() {
      const el = this._element;
      if (el.localName !== "input" || !el.hasAttribute("pattern") || !el.value) return false;
      try {
        const regex = new RegExp("^(?:" + el.getAttribute("pattern") + ")$", "u");
        return !regex.test(el.value);
      } catch { return false; }
    }
    get tooLong() {
      const el = this._element;
      if (!el.hasAttribute("maxlength")) return false;
      const max = Number(el.getAttribute("maxlength"));
      return !isNaN(max) && max >= 0 && el.value.length > max;
    }
    get tooShort() {
      const el = this._element;
      if (!el.hasAttribute("minlength")) return false;
      const min = Number(el.getAttribute("minlength"));
      return !isNaN(min) && min >= 0 && el.value.length > 0 && el.value.length < min;
    }
    get rangeUnderflow() {
      const el = this._element;
      if (el.localName !== "input" || !el.hasAttribute("min") || !el.value) return false;
      const min = Number(el.getAttribute("min"));
      const val = Number(el.value);
      return !isNaN(min) && !isNaN(val) && val < min;
    }
    get rangeOverflow() {
      const el = this._element;
      if (el.localName !== "input" || !el.hasAttribute("max") || !el.value) return false;
      const max = Number(el.getAttribute("max"));
      const val = Number(el.value);
      return !isNaN(max) && !isNaN(val) && val > max;
    }
    get stepMismatch() { return false; }
    get badInput() { return false; }
    get customError() { return !!this._element._customValidityMessage; }
    get valid() {
      return !this.valueMissing && !this.typeMismatch && !this.patternMismatch &&
             !this.tooLong && !this.tooShort && !this.rangeUnderflow &&
             !this.rangeOverflow && !this.stepMismatch && !this.badInput && !this.customError;
    }
  }

  function setupFormValidation(proto) {
    Object.defineProperties(proto, {
      validity: {
        get() {
          return this._validityState || (this._validityState = new ValidityState(this));
        }
      },
      validationMessage: {
        get() {
          if (this._customValidityMessage) return this._customValidityMessage;
          const v = this.validity;
          if (v.valid) return "";
          if (v.valueMissing) return "Please fill out this field.";
          if (v.typeMismatch) return "Please enter a valid value.";
          if (v.patternMismatch) return "Please match the requested format.";
          if (v.tooLong) return "Please shorten this text.";
          if (v.tooShort) return "Please lengthen this text.";
          if (v.rangeUnderflow || v.rangeOverflow) return "Value out of range.";
          return "Constraints not satisfied.";
        }
      },
      willValidate: {
        get() {
          if (this.disabled) return false;
          if (this.hasAttribute("readonly")) return false;
          if (this.localName === "input" && ["hidden", "button", "reset"].includes(this.type)) return false;
          if (this.localName === "button" && this.type === "reset") return false;
          return true;
        }
      },
      checkValidity: {
        value() {
          if (!this.willValidate || this.validity.valid) return true;
          this.dispatchEvent(new Event("invalid", { bubbles: false, cancelable: true }));
          return false;
        }
      },
      reportValidity: {
        value() { return this.checkValidity(); }
      },
      setCustomValidity: {
        value(msg) {
          this._customValidityMessage = String(msg || "");
        }
      }
    });
  }

  setupFormValidation(HTMLInputElement.prototype);
  setupFormValidation(HTMLTextAreaElement.prototype);

  class HTMLSelectElement extends HTMLElement {
    get options() {
      return this.querySelectorAll("option");
    }
    get length() {
      return this.options.length;
    }
    get selectedOptions() {
      return nodeList(() => [...this.options].filter(o => o.selected));
    }
    get selectedIndex() {
      const opts = [...this.options];
      return opts.findIndex(o => o.selected);
    }
    set selectedIndex(idx) {
      const opts = [...this.options];
      opts.forEach((o, i) => { o.selected = (i === Number(idx)); });
    }
    get value() {
      const sel = [...this.options].find(o => o.selected);
      return sel ? sel.value : "";
    }
    set value(val) {
      val = String(val);
      for (const o of this.options) {
        o.selected = (o.value === val);
      }
    }
    get multiple() { return this.hasAttribute("multiple"); }
    set multiple(val) {
      if (val) this.setAttribute("multiple", "");
      else this.removeAttribute("multiple");
    }
    item(i) { return this.options[i] || null; }
    namedItem(name) { return this.options.namedItem?.(name) || null; }
  }
  setupFormValidation(HTMLSelectElement.prototype);

  class HTMLOptionElement extends HTMLElement {
    // Selectedness lives in the native document (like input checkedness) so
    // rendering, :checked, accessibility and form submission all see it.
    get selected() {
      return host("optionSelected", this._id);
    }
    set selected(val) {
      val = !!val;
      host("setChecked", this._id, String(val));
      const select = this.closest("select");
      if (val && select && !select.multiple) {
        for (const opt of select.options) {
          if (opt !== this) host("setChecked", opt._id, "false");
        }
      }
    }
    get defaultSelected() {
      return this.hasAttribute("selected");
    }
    set defaultSelected(val) {
      this.toggleAttribute("selected", !!val);
    }
    get value() {
      return this.getAttribute("value") ?? this.textContent ?? "";
    }
    set value(val) {
      this.setAttribute("value", String(val));
    }
    get text() { return (this.textContent || "").trim(); }
    set text(val) { this.textContent = String(val); }
    get index() {
      const select = this.closest("select");
      if (!select) return 0;
      return host("optionIndex", this._id);
    }
    get form() {
      return this.closest("select")?.form || null;
    }
  }

  class HTMLButtonElement extends HTMLElement {
    get type() {
      const t = (this.getAttribute("type") || "submit").toLowerCase();
      return ["submit", "reset", "button"].includes(t) ? t : "submit";
    }
    set type(val) { this.setAttribute("type", String(val)); }
    get value() { return this.getAttribute("value") || ""; }
    set value(val) { this.setAttribute("value", String(val)); }
  }
  setupFormValidation(HTMLButtonElement.prototype);
  class HTMLFormElement extends HTMLElement {
    // submit() skips the submit event and validation, per HTML.
    submit() {
      host("submitForm", this._id, "");
    }
    requestSubmit(submitter = null) {
      if (submitter !== null && submitter.form !== this)
        fail("NotFoundError", "The submitter is not owned by this form");
      if (!__wega_submit_event(this._id, submitter ? submitter._id : null))
        host("submitForm", this._id, submitter ? submitter._id : "");
    }
    reset() {
      if (
        this.dispatchEvent(
          new Event("reset", { bubbles: true, cancelable: true }),
        )
      ) {
        host("resetForm", this._id, "");
        for (const control of this.elements)
          if (control.localName === "output") control.value = control.defaultValue;
      }
    }
    get length() {
      return this.elements.length;
    }
    get action() {
      const value = this.getAttribute("action");
      return new URL(value || "", this.ownerDocument.URL).href;
    }
    set action(value) {
      this.setAttribute("action", value);
    }
    get method() {
      return (this.getAttribute("method") || "get").toLowerCase() === "post"
        ? "post"
        : "get";
    }
    set method(value) {
      this.setAttribute("method", value);
    }
    get enctype() {
      const value = (this.getAttribute("enctype") || "").toLowerCase();
      return ["multipart/form-data", "text/plain"].includes(value)
        ? value
        : "application/x-www-form-urlencoded";
    }
    set enctype(value) {
      this.setAttribute("enctype", value);
    }
    get elements() {
      return nodeList(
        () => [
          ...this.querySelectorAll(
            "input,select,textarea,button,fieldset,object,output",
          ),
        ],
        true,
      );
    }
  }
  class HTMLAnchorElement extends HTMLElement {}
  for (const key of [
    "protocol",
    "host",
    "hostname",
    "port",
    "pathname",
    "search",
    "hash",
    "origin",
  ])
    Object.defineProperty(HTMLAnchorElement.prototype, key, {
      get() {
        return new URL(this.href || this.ownerDocument.URL)[key];
      },
      set(value) {
        const url = new URL(this.href || this.ownerDocument.URL);
        url[key] = String(value);
        this.href = url.href;
      },
    });
  // Images outside the document that are still loading.
  const pendingImages = new Set();
  // Addresses that failed; they are not requested again.
  const failedImages = new Set();
  class HTMLImageElement extends HTMLElement {
    get src() {
      const value = this.getAttribute("src");
      return value === null ? "" : value;
    }
    // An image loads as soon as its address is set, also outside the document:
    // scripts preload with `new Image()` and wait for its `load`.
    set src(value) {
      this.setAttribute("src", String(value));
      this._loaded = undefined;
      pendingImages.delete(this);
      const url = this._address;
      if (!url) return;
      if (host("loadImage", url)) {
        setTimeout(() => {
          if (this._address !== url || this._loaded === url) return;
          this._loaded = url;
          this.dispatchEvent(new Event("load"));
        }, 0);
      } else if (failedImages.has(url)) {
        setTimeout(() => {
          if (this._address !== url || this._loaded === url) return;
          this._loaded = url;
          this.dispatchEvent(new Event("error"));
        }, 0);
      } else if (!this.isConnected) pendingImages.add(this);
    }
    get _address() {
      const value = this.getAttribute("src");
      if (!value) return "";
      try {
        return new URL(value, document.URL).href;
      } catch {
        return "";
      }
    }
    get _size() {
      const url = this._address;
      return (url && host("imageSize", url)) || [0, 0];
    }
    get complete() {
      const url = this._address;
      return !url || this._loaded === url || host("imageSize", url) !== null;
    }
    get naturalWidth() {
      return Math.round(this._size[0]);
    }
    get naturalHeight() {
      return Math.round(this._size[1]);
    }
    get crossOrigin() {
      return this.getAttribute("crossorigin");
    }
    set crossOrigin(value) {
      this.setAttribute("crossorigin", value);
    }
  }
  class HTMLScriptElement extends HTMLElement {
    get src() {
      const value = this.getAttribute("src");
      return value === null ? "" : new URL(value, this.ownerDocument.URL).href;
    }
    set src(value) {
      this.setAttribute("src", value);
    }
    get text() {
      return this.textContent;
    }
    set text(value) {
      this.textContent = value;
    }
    // Script-created scripts are async unless script clears `async`.
    get async() {
      return this._forceAsync === true || this.hasAttribute("async");
    }
    set async(value) {
      this._forceAsync = false;
      this.toggleAttribute("async", !!value);
    }
  }
  for (const [key, attribute] of [
    ["defer", "defer"],
    ["noModule", "nomodule"],
  ])
    Object.defineProperty(HTMLScriptElement.prototype, key, {
      get() {
        return this.hasAttribute(attribute);
      },
      set(value) {
        this.toggleAttribute(attribute, !!value);
      },
    });
  for (const [key, attribute] of [
    ["nonce", "nonce"],
    ["charset", "charset"],
    ["integrity", "integrity"],
    ["crossOrigin", "crossorigin"],
    ["referrerPolicy", "referrerpolicy"],
  ])
    Object.defineProperty(HTMLScriptElement.prototype, key, {
      get() {
        return (
          this.getAttribute(attribute) ?? (key === "crossOrigin" ? null : "")
        );
      },
      set(value) {
        this.setAttribute(attribute, value);
      },
    });
  const HTML_NS = "http://www.w3.org/1999/xhtml";
  const isScript = (node) =>
    node?.nodeType === 1 &&
    node.localName === "script" &&
    node.namespaceURI === HTML_NS;
  const scriptType = (script) => {
    const type = (script.getAttribute("type") ?? "").trim().toLowerCase();
    if (type === "module") return "module";
    return /^(|(text|application)\/(x-)?(java|ecma)script|text\/javascript1\.[0-5]|text\/(jscript|livescript))$/.test(
      type,
    )
      ? "classic"
      : null;
  };
  let currentScript = null;
  // HTML "prepare the script element" for script-inserted scripts: inline
  // classic scripts run now; external and module scripts go to the native loader.
  function prepareScript(script) {
    if (!isScript(script) || !script.isConnected) return;
    const kind = scriptType(script);
    if (!kind) return;
    if (!script.hasAttribute("src")) {
      const text = script.textContent;
      if (!text) return;
      if (kind === "module") {
        host("scriptInserted", script._id, "true");
        return;
      }
      if (!host("scriptStart", script._id)) return;
      if (!host("cspInline", script.getAttribute("nonce") || "", text)) {
        host(
          "error",
          "Refused to execute an inline script: Content Security Policy",
        );
        return;
      }
      const previous = currentScript;
      currentScript = script;
      try {
        __wega_run_script(text, host("url"));
      } catch (error) {
        report(error);
      } finally {
        currentScript = previous;
      }
      return;
    }
    host("scriptInserted", script._id, String(script._forceAsync === true));
  }
  function prepareInserted(node) {
    if (node?.nodeType !== 1) return;
    if (isScript(node)) prepareScript(node);
    else if (node.firstElementChild) {
      for (const script of node.querySelectorAll("script"))
        prepareScript(script);
    }
  }
  class HTMLTemplateElement extends HTMLElement {
    get content() {
      return wrap(host("templateContent", this._id), this.ownerDocument);
    }
  }
  class HTMLSlotElement extends HTMLElement {
    get name() {
      return this.getAttribute("name") || "";
    }
    set name(value) {
      this.setAttribute("name", value);
    }
    assignedNodes(options) {
      return component("assignedNodes", this._id, !!options?.flatten).map(id => wrap(id));
    }
    assignedElements(options) {
      return this.assignedNodes(options).filter((node) => node.nodeType === 1);
    }
  }
  const {
    CanvasGradient,
    CanvasPattern,
    ImageData,
    Path2D,
    WebGLObject,
    WebGLBuffer,
    WebGLShader,
    WebGLProgram,
    WebGLTexture,
    WebGLFramebuffer,
    WebGLRenderbuffer,
    WebGLUniformLocation,
    WebGLRenderingContextBase,
    WebGLRenderingContext,
    WebGL2RenderingContext,
    CanvasRenderingContext2DBase,
    CanvasRenderingContext2D,
    OffscreenCanvasRenderingContext2D,
    OffscreenCanvas,
  } = __wega_canvas({
    host,
    fail,
    isCanvasElement: (value) => value instanceof HTMLCanvasElement,
    isImageElement: (value) => value instanceof HTMLImageElement,
  });
  // Transferring an OffscreenCanvas made by transferControlToOffscreen() lets
  // a worker draw into this document's placeholder canvas.
  web?.codec.register({
    name: "canvas",
    describe(value) {
      if (!(value instanceof OffscreenCanvas)) return null;
      if (value._detached) fail("DataCloneError", "OffscreenCanvas is detached");
      if (value._context2d || value._webglCtx) fail("DataCloneError", "OffscreenCanvas with a context cannot be transferred");
      return {
        wire: { k: "canvas", w: value.width, h: value.height, p: value._placeholder ? value._canvasId : 0 },
        detach() { value._detached = true; },
      };
    },
    revive: (wire) => new OffscreenCanvas(wire.w, wire.h),
  });
  class HTMLCanvasElement extends HTMLElement {
    get width() {
      const v = this.getAttribute("width");
      return v === null ? 300 : parseInt(v, 10) || 0;
    }
    set width(value) {
      const w = Math.max(1, value >>> 0);
      this.setAttribute("width", String(w));
      if (this._canvasId) {
        host("canvasResize", String(this._canvasId), String(w), String(this.height));
        this._context2d?.reset();
      }
    }
    get height() {
      const v = this.getAttribute("height");
      return v === null ? 150 : parseInt(v, 10) || 0;
    }
    set height(value) {
      const h = Math.max(1, value >>> 0);
      this.setAttribute("height", String(h));
      if (this._canvasId) {
        host("canvasResize", String(this._canvasId), String(this.width), String(h));
        this._context2d?.reset();
      }
    }
    getContext(type) {
      if (this._transferredToOffscreen) {
        fail("InvalidStateError", "Cannot get context on canvas that was transferred to offscreen");
      }
      if (type === "2d") {
        if (this._webglCtx) return null;
        if (!this._canvasId) {
          this._canvasId = host("canvasCreate", String(this.width), String(this.height), "false");
          host("canvasAttach", this._id, String(this._canvasId));
        }
        host("canvasAttach", this._id, String(this._canvasId));
        if (!this._context2d) {
          this._context2d = new CanvasRenderingContext2D(this, this._canvasId, false);
        }
        return this._context2d;
      }
      // Shaders do not run yet; null lets a page use its non-WebGL fallback.
      if (/webgl/.test(type) && !host("limits").simulations) return null;
      if (type === "webgl" || type === "experimental-webgl") {
        if (this._context2d) return null;
        if (!this._webglId) {
          this._webglId = host("webglCreate", String(this.width), String(this.height), "webgl");
        }
        if (!this._webglCtx) {
          this._webglCtx = new WebGLRenderingContext(this, this._webglId, false);
        }
        return this._webglCtx;
      }
      if (type === "webgl2") {
        if (this._context2d) return null;
        if (!this._webglId) {
          this._webglId = host("webglCreate", String(this.width), String(this.height), "webgl2");
        }
        if (!this._webglCtx) {
          this._webglCtx = new WebGL2RenderingContext(this, this._webglId, true);
        }
        return this._webglCtx;
      }
      return null;
    }
    toDataURL(type = "image/png", quality) {
      if (this._transferredToOffscreen) {
        fail("InvalidStateError", "Canvas was transferred to offscreen");
      }
      if (!this._canvasId) {
        this._canvasId = host("canvasCreate", String(this.width), String(this.height), "false");
      }
      try {
        return host("canvasToDataURL", String(this._canvasId), String(type));
      } catch (e) {
        if (String(e.message || e).includes("SecurityError")) {
          fail("SecurityError", "The operation is insecure");
        }
        throw e;
      }
    }
    toBlob(callback, type = "image/png", quality) {
      if (this._transferredToOffscreen) {
        fail("InvalidStateError", "Canvas was transferred to offscreen");
      }
      if (typeof callback !== "function") {
        throw new TypeError("Callback must be a function");
      }
      if (!this._canvasId) {
        this._canvasId = host("canvasCreate", String(this.width), String(this.height), "false");
      }
      try {
        const bytes = host("canvasToBlob", String(this._canvasId), String(type));
        const blob = new Blob([new Uint8Array(bytes)], { type });
        setTimeout(() => callback(blob), 0);
      } catch (e) {
        if (String(e.message || e).includes("SecurityError")) {
          fail("SecurityError", "The operation is insecure");
        }
        throw e;
      }
    }
    transferControlToOffscreen() {
      if (this._context2d || this._transferredToOffscreen) {
        fail("InvalidStateError", "Canvas control cannot be transferred");
      }
      this._transferredToOffscreen = true;
      if (!this._canvasId) {
        this._canvasId = host("canvasCreate", String(this.width), String(this.height), "true");
        host("canvasAttach", this._id, String(this._canvasId));
      }
      const offscreen = new OffscreenCanvas(this.width, this.height, this._canvasId);
      offscreen._placeholder = true;
      return offscreen;
    }
  }
  HTMLCanvasElement.getMemoryUsage = () => Number(host("canvasGetMemory") || 0);
  HTMLCanvasElement.destroy = (canvas) => {
    if (canvas && canvas._canvasId) {
      host("canvasDestroy", String(canvas._canvasId));
      canvas._canvasId = null;
      canvas._context2d = null;
    }
    if (canvas && canvas._webglId) {
      host("webglDestroy", String(canvas._webglId));
      canvas._webglId = null;
      canvas._webglCtx = null;
    }
  };
  WebGLRenderingContext.getMemoryUsage = () => Number(host("webglGetMemory") || 0);
  class Screen {
    get width() {
      try {
        return Math.round(host("viewport")?.width || 1920);
      } catch {
        return 1920;
      }
    }
    get height() {
      try {
        return Math.round(host("viewport")?.height || 1080);
      } catch {
        return 1080;
      }
    }
    get availWidth() {
      return this.width;
    }
    get availHeight() {
      return this.height;
    }
    get colorDepth() {
      return 24;
    }
    get pixelDepth() {
      return 24;
    }
    get orientation() {
      return screenOrientationInstance;
    }
  }
  const screen = new Screen();
  class MediaError {
    constructor(code, message) {
      this.code = code;
      this.message = message || "";
    }
    static get MEDIA_ERR_ABORTED() { return 1; }
    static get MEDIA_ERR_NETWORK() { return 2; }
    static get MEDIA_ERR_DECODE() { return 3; }
    static get MEDIA_ERR_SRC_NOT_SUPPORTED() { return 4; }
  }

  class TimeRanges {
    constructor(ranges = []) {
      this._ranges = ranges;
    }
    get length() {
      return this._ranges.length;
    }
    start(index) {
      if (index < 0 || index >= this._ranges.length) {
        fail("IndexSizeError", "TimeRanges index out of range");
      }
      return this._ranges[index].start;
    }
    end(index) {
      if (index < 0 || index >= this._ranges.length) {
        fail("IndexSizeError", "TimeRanges index out of range");
      }
      return this._ranges[index].end;
    }
  }

  class HTMLMediaElement extends HTMLElement {
    static get NETWORK_EMPTY() { return 0; }
    static get NETWORK_IDLE() { return 1; }
    static get NETWORK_LOADING() { return 2; }
    static get NETWORK_NO_SOURCE() { return 3; }

    static get HAVE_NOTHING() { return 0; }
    static get HAVE_METADATA() { return 1; }
    static get HAVE_CURRENT_DATA() { return 2; }
    static get HAVE_FUTURE_DATA() { return 3; }
    static get HAVE_ENOUGH_DATA() { return 4; }

    _ensureHost() {
      if (!this._mediaId) {
        const kind = this.localName === "video" ? "video" : "audio";
        this._mediaId = host("mediaCreate", kind);
      }
      return this._mediaId;
    }

    _ensureLoaded() {
      if (!this._mediaId && (this.getAttribute("src") || this.src)) {
        this.load();
      }
    }

    _syncFromHost() {
      this._ensureLoaded();
      if (!this._mediaId) {
        this._paused ??= true;
        this._ended ??= false;
        this._readyState ??= 0;
        this._networkState ??= 0;
        this._error ??= null;
        this._buffered ??= new TimeRanges([]);
        return;
      }
      try {
        const state = host("mediaGetState", String(this._mediaId));
        if (state) {
          this._currentTime = state.currentTime;
          this._duration = state.duration;
          this._paused = state.paused;
          this._ended = state.ended;
          this._seeking = state.seeking;
          this._playbackRate = state.playbackRate;
          this._volume = state.volume;
          this._muted = state.muted;
          this._loop = state.loop;
          this._readyState = state.readyState;
          this._networkState = state.networkState;
          if (state.videoWidth) this._videoWidth = state.videoWidth;
          if (state.videoHeight) this._videoHeight = state.videoHeight;
          if (state.error) {
            this._error = new MediaError(state.error.code, state.error.message);
          } else {
            this._error = null;
          }
          if (state.duration > 0) {
            this._buffered = new TimeRanges([{ start: 0, end: state.duration }]);
          }
        }
      } catch {}
    }

    get src() {
      return this.getAttribute("src") || "";
    }
    set src(value) {
      this.setAttribute("src", String(value));
      this.load();
    }

    get currentSrc() {
      const s = this.src;
      if (!s) return "";
      try {
        return new URL(s, location.href).href;
      } catch {
        return s;
      }
    }

    get currentTime() {
      this._syncFromHost();
      return this._currentTime;
    }
    set currentTime(value) {
      const t = Math.max(0, Number(value) || 0);
      this._currentTime = t;
      this._ensureHost();
      host("mediaSeek", String(this._mediaId), String(t));
      this.dispatchEvent(new Event("seeking"));
      this.dispatchEvent(new Event("timeupdate"));
      this.dispatchEvent(new Event("seeked"));
    }

    get duration() {
      this._syncFromHost();
      return this._duration || NaN;
    }

    get paused() {
      this._syncFromHost();
      return this._paused;
    }

    get ended() {
      this._syncFromHost();
      return this._ended;
    }

    get seeking() {
      return this._seeking ?? false;
    }

    get volume() {
      return this._volume ?? 1;
    }
    set volume(value) {
      const v = Number(value);
      if (isNaN(v) || v < 0 || v > 1) {
        fail("IndexSizeError", "Volume must be in the range [0.0, 1.0]");
      }
      this._volume = v;
      this._ensureHost();
      host("mediaSetVolume", String(this._mediaId), String(v));
      this.dispatchEvent(new Event("volumechange"));
    }

    get muted() {
      return this.hasAttribute("muted") || !!this._muted;
    }
    set muted(value) {
      this._muted = Boolean(value);
      if (this._muted) {
        this.setAttribute("muted", "");
      } else {
        this.removeAttribute("muted");
      }
      this._ensureHost();
      host("mediaSetMuted", String(this._mediaId), String(this._muted));
      this.dispatchEvent(new Event("volumechange"));
    }

    get loop() {
      return this.hasAttribute("loop") || !!this._loop;
    }
    set loop(value) {
      this._loop = Boolean(value);
      if (this._loop) this.setAttribute("loop", "");
      else this.removeAttribute("loop");
      this._ensureHost();
      host("mediaSetLoop", String(this._mediaId), String(this._loop));
    }

    get autoplay() {
      return this.hasAttribute("autoplay") || !!this._autoplay;
    }
    set autoplay(value) {
      this._autoplay = Boolean(value);
      if (this._autoplay) this.setAttribute("autoplay", "");
      else this.removeAttribute("autoplay");
    }

    get controls() {
      return this.hasAttribute("controls") || !!this._controls;
    }
    set controls(value) {
      this._controls = Boolean(value);
      if (this._controls) this.setAttribute("controls", "");
      else this.removeAttribute("controls");
    }

    get playbackRate() {
      return this._playbackRate ?? 1;
    }
    set playbackRate(value) {
      this._playbackRate = Number(value) || 1.0;
      this._ensureHost();
      host("mediaSetRate", String(this._mediaId), String(this._playbackRate));
      this.dispatchEvent(new Event("ratechange"));
    }

    get defaultPlaybackRate() {
      return this._defaultPlaybackRate ?? 1;
    }
    set defaultPlaybackRate(value) {
      this._defaultPlaybackRate = Number(value) || 1.0;
    }

    get readyState() {
      this._syncFromHost();
      return this._readyState;
    }

    get networkState() {
      this._syncFromHost();
      return this._networkState;
    }

    get error() {
      this._syncFromHost();
      return this._error;
    }

    get buffered() {
      this._syncFromHost();
      return this._buffered;
    }

    canPlayType(type) {
      return host("mediaCanPlayType", String(type)) || "";
    }

    load() {
      this._ensureHost();
      const s = this.src;
      this._networkState = HTMLMediaElement.NETWORK_LOADING;
      this.dispatchEvent(new Event("loadstart"));

      if (!s) {
        this._networkState = HTMLMediaElement.NETWORK_NO_SOURCE;
        return;
      }

      try {
        const fullUrl = this.currentSrc;
        host("mediaLoad", String(this._mediaId), fullUrl);
        this._syncFromHost();

        if (this._error) {
          this.dispatchEvent(new Event("error"));
          return;
        }

        this.dispatchEvent(new Event("loadedmetadata"));
        this.dispatchEvent(new Event("loadeddata"));
        this.dispatchEvent(new Event("canplay"));
        this.dispatchEvent(new Event("canplaythrough"));

        if (this.autoplay) {
          this.play().catch(() => {});
        }
      } catch (e) {
        this._error = new MediaError(MediaError.MEDIA_ERR_DECODE, String(e.message || e));
        this._networkState = HTMLMediaElement.NETWORK_NO_SOURCE;
        this.dispatchEvent(new Event("error"));
      }
    }

    play() {
      this._ensureHost();
      if (!this._duration && this.src) {
        this.load();
      }
      if (this._error) {
        return Promise.reject(new DOMException(this._error.message, "NotSupportedError"));
      }
      try {
        host("mediaPlay", String(this._mediaId));
        this._paused = false;
        this.dispatchEvent(new Event("play"));
        this.dispatchEvent(new Event("playing"));

        if (!this._timer) {
          this._timer = setInterval(() => {
            this._syncFromHost();
            if (!this._paused) {
              this.dispatchEvent(new Event("timeupdate"));
            }
            if (this._ended) {
              clearInterval(this._timer);
              this._timer = null;
              this.dispatchEvent(new Event("ended"));
            }
          }, 100);
        }

        return Promise.resolve();
      } catch (e) {
        return Promise.reject(e);
      }
    }

    pause() {
      this._ensureHost();
      host("mediaPause", String(this._mediaId));
      this._paused = true;
      if (this._timer) {
        clearInterval(this._timer);
        this._timer = null;
      }
      this.dispatchEvent(new Event("pause"));
    }

    fastSeek(time) {
      this.currentTime = time;
    }
  }

  class HTMLAudioElement extends HTMLMediaElement {}


  class HTMLVideoElement extends HTMLMediaElement {
    get videoWidth() {
      this._syncFromHost();
      return this._videoWidth || (this.getAttribute("width") ? parseInt(this.getAttribute("width"), 10) : 0);
    }
    get videoHeight() {
      this._syncFromHost();
      return this._videoHeight || (this.getAttribute("height") ? parseInt(this.getAttribute("height"), 10) : 0);
    }
    get poster() {
      return this.getAttribute("poster") || "";
    }
    set poster(val) {
      this.setAttribute("poster", String(val));
    }
    get playsInline() {
      return this.hasAttribute("playsinline");
    }
    set playsInline(val) {
      if (val) this.setAttribute("playsinline", "");
      else this.removeAttribute("playsinline");
    }
  }

  class MediaMetadata {
    constructor(init = {}) {
      this.title = String(init.title || "");
      this.artist = String(init.artist || "");
      this.album = String(init.album || "");
      this.artwork = Array.isArray(init.artwork) ? init.artwork : [];
    }
  }

  class MediaSession {
    constructor() {
      this._metadata = null;
      this._playbackState = "none";
      this._positionState = null;
      this._handlers = {};
    }

    get metadata() {
      return this._metadata;
    }
    set metadata(val) {
      this._metadata = val instanceof MediaMetadata ? val : new MediaMetadata(val || {});
      try {
        host("mediaSessionEvent", "metadata", JSON.stringify({
          title: this._metadata.title,
          artist: this._metadata.artist,
          album: this._metadata.album,
          artwork: this._metadata.artwork,
        }));
      } catch {}
    }

    get playbackState() {
      return this._playbackState;
    }
    set playbackState(val) {
      const valid = ["none", "paused", "playing"];
      const s = valid.includes(val) ? val : "none";
      this._playbackState = s;
      try {
        host("mediaSessionEvent", "playbackState", JSON.stringify(s));
      } catch {}
    }

    setActionHandler(action, handler) {
      const act = String(action || "").toLowerCase();
      if (typeof handler === "function") {
        this._handlers[act] = handler;
      } else {
        delete this._handlers[act];
      }
    }

    setPositionState(state = {}) {
      this._positionState = {
        duration: Number(state.duration) || 0,
        playbackRate: Number(state.playbackRate) || 1.0,
        position: Number(state.position) || 0,
      };
      try {
        host("mediaSessionEvent", "positionState", JSON.stringify(this._positionState));
      } catch {}
    }
  }

  const mediaSessionInstance = new MediaSession();


  // --- Step 21: Permissions, Notifications and Device Capabilities ---
  let currentFullscreenElement = null;

  class ScreenOrientation extends BaseTarget {
    constructor() {
      super();
      this._type = "landscape-primary";
      this._angle = 0;
      this.onchange = null;
    }
    get type() { return this._type; }
    get angle() { return this._angle; }
    lock(orientation) {
      return Promise.resolve();
    }
    unlock() {
      return undefined;
    }
  }
  const screenOrientationInstance = new ScreenOrientation();

  class PermissionStatus extends BaseTarget {
    constructor(name, state) {
      super();
      this._name = name;
      this._state = state;
      this.onchange = null;
    }
    get name() { return this._name; }
    get state() { return this._state; }
    _update(newState) {
      if (this._state !== newState) {
        this._state = newState;
        const ev = new Event("change");
        this.dispatchEvent(ev);
        if (typeof this.onchange === "function") {
          try { this.onchange.call(this, ev); } catch(e) { report(e); }
        }
      }
    }
  }

  const activePermissionStatuses = new Set();
  const permissionsApi = {
    query(desc) {
      return new Promise((resolve, reject) => {
        if (!desc || typeof desc.name !== "string") {
          return reject(new TypeError("PermissionDescriptor.name is required"));
        }
        try {
          const state = host("permissionQuery", desc.name);
          const status = new PermissionStatus(desc.name, state);
          activePermissionStatuses.add(status);
          resolve(status);
        } catch(e) {
          reject(new TypeError("Invalid permission feature: " + desc.name));
        }
      });
    }
  };

  let nextNotificationId = 1;
  const activeNotifications = new Map();
  const pendingPermissionRequests = new Map();

  class Notification extends BaseTarget {
    constructor(title, options = {}) {
      super();
      if (Notification.permission !== "granted") {
        throw new TypeError("Notification permission not granted");
      }
      this.title = String(title || "");
      this.body = options.body ? String(options.body) : "";
      this.icon = options.icon ? String(options.icon) : "";
      this.tag = options.tag ? String(options.tag) : "";
      this.lang = options.lang ? String(options.lang) : "";
      this.dir = options.dir ? String(options.dir) : "auto";
      this._id = nextNotificationId++;
      activeNotifications.set(this._id, this);

      this.onclick = null;
      this.onclose = null;
      this.onerror = null;
      this.onshow = null;

      try {
        host("notificationCreate", String(this._id), this.title, JSON.stringify({
          body: this.body,
          icon: this.icon,
          tag: this.tag,
          lang: this.lang,
          dir: this.dir,
        }));
        setTimeout(() => {
          const ev = new Event("show");
          this.dispatchEvent(ev);
          if (typeof this.onshow === "function") this.onshow.call(this, ev);
        }, 0);
      } catch(e) {
        setTimeout(() => {
          const ev = new Event("error");
          this.dispatchEvent(ev);
          if (typeof this.onerror === "function") this.onerror.call(this, ev);
        }, 0);
      }
    }
    close() {
      if (activeNotifications.has(this._id)) {
        activeNotifications.delete(this._id);
        try {
          host("notificationClose", String(this._id));
        } catch(_) {}
        const ev = new Event("close");
        this.dispatchEvent(ev);
        if (typeof this.onclose === "function") this.onclose.call(this, ev);
      }
    }
    static get permission() {
      try {
        const state = host("permissionQuery", "notifications");
        if (state === "granted") return "granted";
        if (state === "denied") return "denied";
        return "default";
      } catch {
        return "default";
      }
    }
    static requestPermission(callback) {
      return new Promise((resolve) => {
        try {
          const res = host("permissionRequest", "notifications");
          const info = typeof res === "string" ? JSON.parse(res) : res;
          const finalize = (rawState) => {
            const perm = rawState === "granted" ? "granted" : (rawState === "denied" ? "denied" : "default");
            if (typeof callback === "function") {
              try { callback(perm); } catch(e) { report(e); }
            }
            resolve(perm);
          };
          if (info.promptId) {
            pendingPermissionRequests.set(info.promptId, finalize);
          } else {
            finalize(info.state);
          }
        } catch(e) {
          if (typeof callback === "function") callback("denied");
          resolve("denied");
        }
      });
    }
  }

  const activeMediaTracks = new Map();

  class MediaStreamTrack extends BaseTarget {
    constructor(id, kind, label) {
      super();
      this._id = String(id);
      this._kind = String(kind);
      this._label = String(label || "");
      this._enabled = true;
      this._readyState = "live";
      this.onended = null;
      activeMediaTracks.set(this._id, this);
    }
    get id() { return this._id; }
    get kind() { return this._kind; }
    get label() { return this._label; }
    get enabled() { return this._enabled; }
    set enabled(val) { this._enabled = !!val; }
    get readyState() { return this._readyState; }
    stop() {
      if (this._readyState !== "ended") {
        this._readyState = "ended";
        try { host("deviceTrackStop", this._id); } catch(_) {}
        activeMediaTracks.delete(this._id);
        const ev = new Event("ended");
        this.dispatchEvent(ev);
        if (typeof this.onended === "function") this.onended.call(this, ev);
      }
    }
    clone() {
      const cloneId = host("deviceTrackClone", this._id);
      const cloned = new MediaStreamTrack(cloneId, this._kind, this._label + " (clone)");
      cloned._enabled = this._enabled;
      if (this._readyState === "ended") {
        cloned._readyState = "ended";
      }
      return cloned;
    }
    _terminate() {
      if (this._readyState !== "ended") {
        this._readyState = "ended";
        activeMediaTracks.delete(this._id);
        const ev = new Event("ended");
        this.dispatchEvent(ev);
        if (typeof this.onended === "function") this.onended.call(this, ev);
      }
    }
  }

  class MediaStream extends BaseTarget {
    constructor(tracks = []) {
      super();
      this._tracks = [...tracks];
    }
    getTracks() { return [...this._tracks]; }
    getVideoTracks() { return this._tracks.filter(t => t.kind === "video"); }
    getAudioTracks() { return this._tracks.filter(t => t.kind === "audio"); }
    addTrack(track) {
      if (track && !this._tracks.includes(track)) this._tracks.push(track);
    }
    removeTrack(track) {
      const idx = this._tracks.indexOf(track);
      if (idx >= 0) this._tracks.splice(idx, 1);
    }
    clone() {
      return new MediaStream(this._tracks.map(t => t.clone()));
    }
  }

  const mediaDevicesApi = {
    getUserMedia(constraints = {}) {
      return new Promise((resolve, reject) => {
        const needAudio = !!constraints.audio;
        const needVideo = !!constraints.video;
        if (!needAudio && !needVideo) {
          return reject(new TypeError("At least one audio or video constraint is required"));
        }
        // No native capture backend: report missing hardware, not silent placeholder tracks.
        if (!host("limits").simulations)
          return reject(new DOMException("No capture device is available", "NotFoundError"));
        try {
          const res = host("deviceGetUserMedia", String(needAudio), String(needVideo));
          const list = typeof res === "string" ? JSON.parse(res) : res;
          const tracks = list.map(item => new MediaStreamTrack(item.id, item.kind, item.label));
          resolve(new MediaStream(tracks));
        } catch(e) {
          reject(new DOMException("Permission denied or device unavailable", "NotAllowedError"));
        }
      });
    },
    enumerateDevices() {
      // No native capture backend is connected, so there is no hardware to
      // describe. An empty list is the truthful answer.
      return Promise.resolve([]);
    }
  };

  const activeWakeLocks = new Map();

  class WakeLockSentinel extends BaseTarget {
    constructor(id, type) {
      super();
      this._id = id;
      this._type = type;
      this._released = false;
      this.onrelease = null;
      activeWakeLocks.set(this._id, this);
    }
    get type() { return this._type; }
    get released() { return this._released; }
    release() {
      if (!this._released) {
        this._released = true;
        activeWakeLocks.delete(this._id);
        try { host("wakeLockRelease", String(this._id)); } catch(_) {}
        const ev = new Event("release");
        this.dispatchEvent(ev);
        if (typeof this.onrelease === "function") this.onrelease.call(this, ev);
      }
      return Promise.resolve();
    }
    _terminate() {
      if (!this._released) {
        this._released = true;
        activeWakeLocks.delete(this._id);
        const ev = new Event("release");
        this.dispatchEvent(ev);
        if (typeof this.onrelease === "function") this.onrelease.call(this, ev);
      }
    }
  }

  const wakeLockApi = {
    request(type = "screen") {
      return new Promise((resolve, reject) => {
        if (type !== "screen") {
          return reject(new DOMException("Unsupported wake lock type", "NotSupportedError"));
        }
        try {
          const id = host("wakeLockRequest", type);
          resolve(new WakeLockSentinel(Number(id), type));
        } catch(e) {
          reject(new DOMException("Wake lock request denied", "NotAllowedError"));
        }
      });
    }
  };

  Element.prototype.requestFullscreen = function() {
    return new Promise((resolve, reject) => {
      try {
        host("requestFullscreen");
        currentFullscreenElement = this;
        const ev = new Event("fullscreenchange", { bubbles: true });
        if (this.ownerDocument) this.ownerDocument.dispatchEvent(ev);
        resolve();
      } catch(e) {
        reject(new TypeError("Fullscreen request denied: transient activation required"));
      }
    });
  };

  globalThis.__wega_permission_answered = function(promptId, state) {
    const cb = pendingPermissionRequests.get(Number(promptId));
    if (cb) {
      pendingPermissionRequests.delete(Number(promptId));
      cb(state);
    }
    for (const status of activePermissionStatuses) {
      try {
        const current = host("permissionQuery", status.name);
        status._update(current);
      } catch(_) {}
    }
  };

  globalThis.__wega_revoke_permission = function(origin, feature, stoppedTracks, releasedLocks) {
    for (const status of activePermissionStatuses) {
      const featNorm = feature.toLowerCase().replace(/_/g, "-");
      const statNorm = status.name.toLowerCase().replace(/_/g, "-");
      if (featNorm === statNorm || (featNorm === "screen-wake-lock" && statNorm === "wake-lock")) {
        try {
          const current = host("permissionQuery", status.name);
          status._update(current);
        } catch(_) {
          status._update("prompt");
        }
      }
    }

    if (Array.isArray(stoppedTracks)) {
      for (const trackId of stoppedTracks) {
        const track = activeMediaTracks.get(trackId);
        if (track) {
          track._terminate();
        }
      }
    }

    if (Array.isArray(releasedLocks)) {
      for (const lockId of releasedLocks) {
        const lock = activeWakeLocks.get(Number(lockId));
        if (lock) {
          lock._terminate();
        }
      }
    }
  };

  globalThis.__wega_fullscreen_changed = function(fullscreen) {
    if (!fullscreen) {
      currentFullscreenElement = null;
      const ev = new Event("fullscreenchange", { bubbles: true });
      document.dispatchEvent(ev);
    }
  };

  const htmlConstructors = {
    iframe: HTMLIFrameElement,
    input: HTMLInputElement,
    textarea: HTMLTextAreaElement,
    select: HTMLSelectElement,
    option: HTMLOptionElement,
    button: HTMLButtonElement,
    form: HTMLFormElement,
    a: HTMLAnchorElement,
    img: HTMLImageElement,
    canvas: HTMLCanvasElement,
    video: HTMLVideoElement,
    audio: HTMLAudioElement,
    script: HTMLScriptElement,
    template: HTMLTemplateElement,
    slot: HTMLSlotElement,
  };

  // Per-tag interfaces without element-specific behaviour yet. They give
  // pages the correct prototype chain, instanceof results and constructor names.
  const plainHtmlInterfaces = {};
  for (const [name, tagNames] of Object.entries({
    HTMLHtmlElement: ["html"],
    HTMLHeadElement: ["head"],
    HTMLBodyElement: ["body"],
    HTMLTitleElement: ["title"],
    HTMLBaseElement: ["base"],
    HTMLLinkElement: ["link"],
    HTMLMetaElement: ["meta"],
    HTMLStyleElement: ["style"],
    HTMLDivElement: ["div"],
    HTMLSpanElement: ["span"],
    HTMLParagraphElement: ["p"],
    HTMLHeadingElement: ["h1", "h2", "h3", "h4", "h5", "h6"],
    HTMLQuoteElement: ["blockquote", "q"],
    HTMLPreElement: ["pre", "listing", "xmp"],
    HTMLBRElement: ["br"],
    HTMLHRElement: ["hr"],
    HTMLUListElement: ["ul"],
    HTMLOListElement: ["ol"],
    HTMLLIElement: ["li"],
    HTMLDListElement: ["dl"],
    HTMLMenuElement: ["menu"],
    HTMLDirectoryElement: ["dir"],
    HTMLTableElement: ["table"],
    HTMLTableCaptionElement: ["caption"],
    HTMLTableColElement: ["col", "colgroup"],
    HTMLTableSectionElement: ["thead", "tbody", "tfoot"],
    HTMLTableRowElement: ["tr"],
    HTMLTableCellElement: ["td", "th"],
    HTMLLabelElement: ["label"],
    HTMLFieldSetElement: ["fieldset"],
    HTMLLegendElement: ["legend"],
    HTMLOptGroupElement: ["optgroup"],
    HTMLDataListElement: ["datalist"],
    HTMLOutputElement: ["output"],
    HTMLProgressElement: ["progress"],
    HTMLMeterElement: ["meter"],
    HTMLAreaElement: ["area"],
    HTMLMapElement: ["map"],
    HTMLPictureElement: ["picture"],
    HTMLSourceElement: ["source"],
    HTMLTrackElement: ["track"],
    HTMLEmbedElement: ["embed"],
    HTMLObjectElement: ["object"],
    HTMLParamElement: ["param"],
    HTMLDetailsElement: ["details"],
    HTMLDialogElement: ["dialog"],
    HTMLDataElement: ["data"],
    HTMLTimeElement: ["time"],
    HTMLModElement: ["ins", "del"],
    HTMLFontElement: ["font"],
    HTMLMarqueeElement: ["marquee"],
    HTMLFrameElement: ["frame"],
    HTMLFrameSetElement: ["frameset"],
    HTMLUnknownElement: [],
  })) {
    const Interface = ({ [name]: class extends HTMLElement {} })[name];
    plainHtmlInterfaces[name] = Interface;
    for (const tagName of tagNames) htmlConstructors[tagName] = Interface;
  }

  // Ranges hold real DOM boundary points. Fragment parsing uses the start
  // element's HTML/SVG context and retains executable fragment scripts.
  const liveRanges = new Set();
  function eachRange(update) {
    for (const reference of liveRanges) {
      const range = weak ? reference.deref() : reference;
      if (range) update(range);
      else liveRanges.delete(reference);
    }
  }
  const nodeIndex = (node) => host("index", node._id);
  const nodeLength = (node) =>
    node instanceof CharacterData ? node.length : node.childNodes.length;
  function boundary(node, offset) {
    if (!(node instanceof Node)) throw new TypeError("Expected a Node");
    if (node.nodeType === 10) {
      fail("InvalidNodeTypeError", "A doctype cannot be a range boundary");
    }
    offset = Number(offset) >>> 0;
    if (offset > nodeLength(node)) {
      fail("IndexSizeError", "Offset exceeds node length");
    }
    return [node, offset];
  }
  function comparePoints(a, b) {
    if (a[0] === b[0]) return Math.sign(a[1] - b[1]);
    if (a[0].contains(b[0])) {
      let child = b[0];
      while (child.parentNode !== a[0]) child = child.parentNode;
      return nodeIndex(child) < a[1] ? 1 : -1;
    }
    if (b[0].contains(a[0])) return -comparePoints(b, a);
    return a[0].compareDocumentPosition(b[0]) & 4 ? -1 : 1;
  }
  function removedRangeNode(node) {
    if (liveIterators.size) leaveIterators(node);
    if (!liveRanges.size) return;
    const parent = node.parentNode, index = nodeIndex(node);
    eachRange((range) => {
      for (const key of ["_start", "_end"]) {
        const point = range[key];
        if (node.contains(point[0])) range[key] = [parent, index];
        else if (point[0] === parent && point[1] > index) point[1]--;
      }
    });
  }
  function insertedRangeNode(parent, index) {
    if (!liveRanges.size) return;
    eachRange((range) => {
      for (const point of [range._start, range._end]) {
        if (point[0] === parent && point[1] > index) point[1]++;
      }
    });
  }
  function changedRangeData(node, offset, count, length) {
    if (!liveRanges.size) return;
    eachRange((range) => {
      for (const point of [range._start, range._end]) {
        if (point[0] === node && point[1] > offset) {
          point[1] = point[1] <= offset + count
            ? offset
            : point[1] + length - count;
        }
      }
    });
  }
  function replacedRangeChildren(parent, children) {
    eachRange((range) => {
      for (const key of ["_start", "_end"]) {
        if (
          range[key][0] === parent ||
          children.some((child) => child.contains(range[key][0]))
        ) {
          range[key] = [parent, 0];
        }
      }
    });
  }
  // The node after this one and everything in it.
  function nodeAfter(node) {
    for (; node; node = node.parentNode) if (node.nextSibling) return node.nextSibling;
    return null;
  }
  // The first node that begins after a boundary point.
  const pointNode = (node, offset) =>
    (node instanceof CharacterData ? null : node.childNodes[offset]) || nodeAfter(node);
  // DOM "extract" and "clone the contents": `remove` takes the nodes out of the document,
  // `keep` collects them (or copies) in a fragment.
  function takeContents(range, remove, keep) {
    const fragment = keep ? (range.startContainer.ownerDocument || document).createDocumentFragment() : null;
    if (range.collapsed) return fragment;
    const [start, from] = range._start, [end, to] = range._end;
    let after = [start, from];
    if (!start.contains(end)) {
      let node = start;
      while (!node.parentNode.contains(end)) node = node.parentNode;
      after = [node, null];
    }
    takeBetween(start, from, end, to, remove, fragment);
    if (remove) {
      if (after[1] === null) after = [after[0].parentNode, nodeIndex(after[0]) + 1];
      range._start = [...after];
      range._end = [...after];
    }
    return fragment;
  }
  function takeBetween(start, from, end, to, remove, into) {
    const takeText = (node, begin, finish) => {
      if (into) {
        const clone = node.cloneNode(false);
        clone.data = node.data.slice(begin, finish);
        into.appendChild(clone);
      }
      if (remove) node.replaceData(begin, finish - begin, "");
    };
    if (start === end && start instanceof CharacterData) return takeText(start, from, to);
    let common = start;
    while (!common.contains(end)) common = common.parentNode;
    const branch = (node) => {
      if (node === common) return null;
      while (node.parentNode !== common) node = node.parentNode;
      return node;
    };
    const first = branch(start), last = branch(end);
    const whole = [];
    const stop = last || common.childNodes[to] || null;
    for (let node = first ? first.nextSibling : common.childNodes[from]; node && node !== stop; node = node.nextSibling)
      whole.push(node);
    const takePart = (node, a, begin, b, finish) => {
      if (node instanceof CharacterData) return takeText(node, begin, finish);
      const clone = into && node.cloneNode(false);
      if (into) into.appendChild(clone);
      takeBetween(a, begin, b, finish, remove, clone);
    };
    if (first) takePart(first, start, from, first, nodeLength(first));
    for (const node of whole) {
      if (into) into.appendChild(remove ? node : node.cloneNode(true));
      else if (node.parentNode) node.parentNode.removeChild(node);
    }
    if (last) takePart(last, last, 0, end, to);
  }
  class Range {
    constructor() {
      this._start = [document, 0];
      this._end = [document, 0];
      liveRanges.add(weak ? new WeakRef(this) : this);
    }
    get startContainer() {
      return this._start[0];
    }
    get startOffset() {
      return this._start[1];
    }
    get endContainer() {
      return this._end[0];
    }
    get endOffset() {
      return this._end[1];
    }
    get collapsed() {
      return this.startContainer === this.endContainer &&
        this.startOffset === this.endOffset;
    }
    get commonAncestorContainer() {
      let node = this.startContainer;
      while (!node.contains(this.endContainer)) node = node.parentNode;
      return node;
    }
    setStart(node, offset) {
      const point = boundary(node, offset);
      if (
        node.getRootNode() !== this.endContainer.getRootNode() ||
        comparePoints(point, this._end) > 0
      ) {
        this._end = [...point];
      }
      this._start = point;
    }
    setEnd(node, offset) {
      const point = boundary(node, offset);
      if (
        node.getRootNode() !== this.startContainer.getRootNode() ||
        comparePoints(point, this._start) < 0
      ) {
        this._start = [...point];
      }
      this._end = point;
    }
    _relative(node, after, end) {
      if (!(node instanceof Node)) throw new TypeError("Expected a Node");
      if (!node.parentNode) {
        fail("InvalidNodeTypeError", "The node needs a parent");
      }
      this[end ? "setEnd" : "setStart"](
        node.parentNode,
        nodeIndex(node) + Number(after),
      );
    }
    setStartBefore(node) {
      this._relative(node, false, false);
    }
    setStartAfter(node) {
      this._relative(node, true, false);
    }
    setEndBefore(node) {
      this._relative(node, false, true);
    }
    setEndAfter(node) {
      this._relative(node, true, true);
    }
    selectNode(node) {
      this.setStartBefore(node);
      this.setEndAfter(node);
    }
    selectNodeContents(node) {
      const end = boundary(node, nodeLength(node));
      this._start = [node, 0];
      this._end = end;
    }
    collapse(toStart = false) {
      const point = toStart ? this._start : this._end;
      this._start = [...point];
      this._end = [...point];
    }
    cloneRange() {
      const clone = new Range();
      clone._start = [...this._start];
      clone._end = [...this._end];
      return clone;
    }
    detach() {} // Specified no-op; it must not disable a live range.
    compareBoundaryPoints(how, other) {
      how = Number(how) >>> 0;
      if (how > 3) fail("NotSupportedError", "Invalid comparison mode");
      if (!(other instanceof Range)) throw new TypeError("Expected a Range");
      if (
        this.startContainer.getRootNode() !== other.startContainer.getRootNode()
      ) {
        fail("WrongDocumentError", "Ranges have different roots");
      }
      return comparePoints(
        how === 1 || how === 2 ? this._end : this._start,
        how === 2 || how === 3 ? other._end : other._start,
      );
    }
    comparePoint(node, offset) {
      const point = boundary(node, offset);
      if (node.getRootNode() !== this.startContainer.getRootNode()) {
        fail("WrongDocumentError", "Different roots");
      }
      return comparePoints(point, this._start) < 0
        ? -1
        : comparePoints(point, this._end) > 0
        ? 1
        : 0;
    }
    isPointInRange(node, offset) {
      const point = boundary(node, offset);
      return node.getRootNode() === this.startContainer.getRootNode() &&
        comparePoints(point, this._start) >= 0 &&
        comparePoints(point, this._end) <= 0;
    }
    intersectsNode(node) {
      if (!(node instanceof Node)) throw new TypeError("Expected a Node");
      if (node.getRootNode() !== this.startContainer.getRootNode()) {
        return false;
      }
      if (!node.parentNode) return true;
      const index = nodeIndex(node);
      return comparePoints([node.parentNode, index], this._end) < 0 &&
        comparePoints([node.parentNode, index + 1], this._start) > 0;
    }
    insertNode(node) {
      if (!(node instanceof Node)) throw new TypeError("Expected a Node");
      if (node.nodeType === 9 || node.contains(this.startContainer)) {
        fail("HierarchyRequestError", "Invalid range insertion");
      }
      const collapsed = this.collapsed;
      let parent = this.startContainer,
        reference = parent.childNodes[this.startOffset] || null;
      if (parent.nodeType === 3) {
        if (!parent.parentNode) {
          fail(
            "HierarchyRequestError",
            "Detached text has no insertion parent",
          );
        }
        reference = parent.splitText(this.startOffset);
        parent = reference.parentNode;
      } else if (parent instanceof CharacterData) {
        fail("HierarchyRequestError", "Cannot insert into character data");
      }
      const count = node.nodeType === 11 ? node.childNodes.length : 1;
      if (node === reference) reference = reference.nextSibling;
      if (node.parentNode) node.parentNode.removeChild(node);
      const offset = reference
        ? nodeIndex(reference)
        : parent.childNodes.length;
      parent.insertBefore(node, reference);
      if (collapsed) this._end = [parent, offset + count];
    }
    createContextualFragment(html) {
      let context = this.startContainer;
      const owner = context.ownerDocument || context;
      if (context.nodeType !== 1) context = context.parentElement;
      if (
        !context ||
        (context.namespaceURI === HTML_NS && context.localName === "html")
      ) {
        context = owner.createElement("body");
      }
      return wrap(host("contextualFragment", context._id, String(html)), owner);
    }
    toString() {
      if (this.collapsed) return "";
      const [start, from] = this._start, [end, to] = this._end;
      const isText = (node) => node.nodeType === 3;
      if (start === end && isText(start)) return start.data.slice(from, to);
      let result = isText(start) ? start.data.slice(from) : "";
      const stop = isText(end) ? end : pointNode(end, to);
      for (let node = pointNode(start, from); node && node !== stop; node = node.firstChild || nodeAfter(node))
        if (isText(node)) result += node.data;
      return isText(end) ? result + end.data.slice(0, to) : result;
    }
    deleteContents() {
      takeContents(this, true, false);
    }
    extractContents() {
      return takeContents(this, true, true);
    }
    cloneContents() {
      return takeContents(this, false, true);
    }
    surroundContents(newParent) {
      if (!(newParent instanceof Node)) throw new TypeError("Expected a Node");
      const holder = (node) => node.nodeType === 3 ? node.parentNode : node;
      if (holder(this.startContainer) !== holder(this.endContainer))
        fail("InvalidStateError", "The range contains a part of an element");
      if (newParent.nodeType === 9 || newParent.nodeType === 11 || newParent.nodeType === 10) {
        fail("InvalidNodeTypeError", "Invalid parent node type");
      }
      const fragment = this.extractContents();
      while (newParent.firstChild) newParent.removeChild(newParent.firstChild);
      this.insertNode(newParent);
      newParent.appendChild(fragment);
      this.selectNode(newParent);
    }
    getBoundingClientRect() {
      const rects = this.getClientRects().filter((r) => r.width || r.height);
      if (!rects.length) {
        const node = this.startContainer;
        return this.collapsed && node.nodeType === 1 ? node.getBoundingClientRect() : new DOMRect();
      }
      const left = Math.min(...rects.map((r) => r.left)), top = Math.min(...rects.map((r) => r.top));
      const right = Math.max(...rects.map((r) => r.right)), bottom = Math.max(...rects.map((r) => r.bottom));
      return new DOMRect(left, top, right - left, bottom - top);
    }
    getClientRects() {
      const rects = [], [start, from] = this._start, [end, to] = this._end;
      const add = (node, inSelected) => {
        if (node.nodeType === 3) {
          rects.push(...textRects(node, node === start ? from : 0, node === end ? to : node.length));
          return;
        }
        const parent = node.parentNode;
        const selected = inSelected || (parent && node.nodeType === 1 && (() => {
          const index = nodeIndex(node);
          return comparePoints([parent, index], this._start) >= 0 && comparePoints([parent, index + 1], this._end) <= 0;
        })());
        if (selected && !inSelected) rects.push(...node.getClientRects());
        for (const child of node.childNodes) if (selected || this.intersectsNode(child)) add(child, selected);
      };
      add(this.commonAncestorContainer, false);
      return rects;
    }
  }
  // Layout does not keep the place of each character: a part of a text is estimated from its
  // share of the characters, which is exact for a whole text node.
  function textRects(node, from, to) {
    const lines = host("clientRects", node._id);
    const width = lines.reduce((sum, r) => sum + r.width, 0), unit = width / (node.length || 1);
    let passed = 0;
    const rects = [];
    for (const r of lines) {
      const a = Math.max(from * unit - passed, 0), b = Math.min(to * unit - passed, r.width);
      passed += r.width;
      if (b > a || (from === to && b === a)) rects.push(new DOMRect(r.x + a, r.y, b - a, r.height));
    }
    return rects;
  }
  for (
    const [name, value] of Object.entries({
      START_TO_START: 0,
      START_TO_END: 1,
      END_TO_END: 2,
      END_TO_START: 3,
    })
  ) {
    Object.defineProperty(Range, name, { value });
    Object.defineProperty(Range.prototype, name, { value });
  }
  Object.defineProperty(Range.prototype, Symbol.toStringTag, {
    value: "Range",
  });
  class Selection {
    constructor(doc) {
      this._doc = doc;
      this._range = null;
      this._direction = "none";
    }
    get anchorNode() {
      return this._range ? (this._direction === "backward" ? this._range.endContainer : this._range.startContainer) : null;
    }
    get anchorOffset() {
      return this._range ? (this._direction === "backward" ? this._range.endOffset : this._range.startOffset) : 0;
    }
    get focusNode() {
      return this._range ? (this._direction === "backward" ? this._range.startContainer : this._range.endContainer) : null;
    }
    get focusOffset() {
      return this._range ? (this._direction === "backward" ? this._range.startOffset : this._range.endOffset) : 0;
    }
    get isCollapsed() {
      return !this._range || this._range.collapsed;
    }
    get rangeCount() {
      return this._range ? 1 : 0;
    }
    get type() {
      if (!this._range) return "None";
      if (this._range.collapsed) return "Caret";
      return "Range";
    }
    getRangeAt(index) {
      if (Number(index) !== 0 || !this._range) {
        fail("IndexSizeError", "Index out of bounds");
      }
      return this._range;
    }
    addRange(range) {
      if (!(range instanceof Range)) throw new TypeError("Expected a Range");
      if (!this._range) {
        this._range = range;
        this._direction = "forward";
      }
    }
    removeRange(range) {
      if (this._range === range) {
        this._range = null;
        this._direction = "none";
      } else {
        fail("NotFoundError", "Range not found in selection");
      }
    }
    removeAllRanges() {
      this._range = null;
      this._direction = "none";
    }
    empty() {
      this.removeAllRanges();
    }
    collapse(node, offset = 0) {
      if (!node) {
        this.removeAllRanges();
        return;
      }
      const range = this._doc.createRange();
      range.setStart(node, offset);
      range.setEnd(node, offset);
      this._range = range;
      this._direction = "none";
    }
    setPosition(node, offset = 0) {
      this.collapse(node, offset);
    }
    collapseToStart() {
      if (!this._range) fail("InvalidStateError", "Selection has no ranges");
      this._range.collapse(true);
      this._direction = "none";
    }
    collapseToEnd() {
      if (!this._range) fail("InvalidStateError", "Selection has no ranges");
      this._range.collapse(false);
      this._direction = "none";
    }
    extend(node, offset = 0) {
      if (!this._range) fail("InvalidStateError", "Selection has no ranges");
      const anchor = [this.anchorNode, this.anchorOffset];
      const newFocus = boundary(node, offset);
      const range = this._doc.createRange();
      if (comparePoints(anchor, newFocus) <= 0) {
        range.setStart(anchor[0], anchor[1]);
        range.setEnd(newFocus[0], newFocus[1]);
        this._direction = "forward";
      } else {
        range.setStart(newFocus[0], newFocus[1]);
        range.setEnd(anchor[0], anchor[1]);
        this._direction = "backward";
      }
      this._range = range;
    }
    setBaseAndExtent(anchorNode, anchorOffset, focusNode, focusOffset) {
      const anchor = boundary(anchorNode, anchorOffset);
      const focus = boundary(focusNode, focusOffset);
      const range = this._doc.createRange();
      if (comparePoints(anchor, focus) <= 0) {
        range.setStart(anchor[0], anchor[1]);
        range.setEnd(focus[0], focus[1]);
        this._direction = "forward";
      } else {
        range.setStart(focus[0], focus[1]);
        range.setEnd(anchor[0], anchor[1]);
        this._direction = "backward";
      }
      this._range = range;
    }
    selectAllChildren(node) {
      if (!(node instanceof Node)) throw new TypeError("Expected a Node");
      const range = this._doc.createRange();
      range.selectNodeContents(node);
      this._range = range;
      this._direction = "forward";
    }
    deleteFromDocument() {
      if (this._range) {
        this._range.deleteContents();
      }
    }
    containsNode(node, allowPartial = false) {
      if (!this._range || !(node instanceof Node)) return false;
      return allowPartial
        ? this._range.intersectsNode(node)
        : (this._range.comparePoint(node, 0) >= 0 && this._range.comparePoint(node, nodeLength(node)) <= 0);
    }
    toString() {
      return this._range ? this._range.toString() : "";
    }
  }
  Object.defineProperty(Selection.prototype, Symbol.toStringTag, { value: "Selection" });

  const NodeFilter = {
    FILTER_ACCEPT: 1,
    FILTER_REJECT: 2,
    FILTER_SKIP: 3,
    SHOW_ALL: 0xFFFFFFFF,
    SHOW_ELEMENT: 0x1,
    SHOW_ATTRIBUTE: 0x2,
    SHOW_TEXT: 0x4,
    SHOW_CDATA_SECTION: 0x8,
    SHOW_PROCESSING_INSTRUCTION: 0x40,
    SHOW_COMMENT: 0x80,
    SHOW_DOCUMENT: 0x100,
    SHOW_DOCUMENT_TYPE: 0x200,
    SHOW_DOCUMENT_FRAGMENT: 0x400,
  };
  Object.defineProperty(globalThis, "NodeFilter", { value: NodeFilter, configurable: true, writable: true });

  class TreeWalker {
    constructor(root, whatToShow = NodeFilter.SHOW_ALL, filter = null) {
      if (!(root instanceof Node)) throw new TypeError("Expected a Node");
      this.root = root;
      this.whatToShow = Number(whatToShow) >>> 0;
      this.filter = typeof filter === "function" ? { acceptNode: filter } : filter;
      this.currentNode = root;
    }
    _accept(node) {
      const mask = 1 << (node.nodeType - 1);
      if (!(this.whatToShow & mask)) return NodeFilter.FILTER_SKIP;
      if (!this.filter || typeof this.filter.acceptNode !== "function") return NodeFilter.FILTER_ACCEPT;
      return this.filter.acceptNode(node);
    }
    _enter(node) { this.currentNode = node; return node; }
    nextNode() {
      let node = this.currentNode, result = NodeFilter.FILTER_ACCEPT;
      while (true) {
        // The descendants of a rejected node are rejected with it.
        while (result !== NodeFilter.FILTER_REJECT && node.firstChild) {
          node = node.firstChild;
          result = this._accept(node);
          if (result === NodeFilter.FILTER_ACCEPT) return this._enter(node);
        }
        let next = null;
        for (let at = node; at && at !== this.root && !next; at = at.parentNode) next = at.nextSibling;
        if (!next) return null;
        node = next;
        result = this._accept(node);
        if (result === NodeFilter.FILTER_ACCEPT) return this._enter(node);
      }
    }
    previousNode() {
      let node = this.currentNode;
      while (node !== this.root) {
        for (let sibling = node.previousSibling; sibling; sibling = node.previousSibling) {
          node = sibling;
          let result = this._accept(node);
          while (result !== NodeFilter.FILTER_REJECT && node.lastChild) {
            node = node.lastChild;
            result = this._accept(node);
          }
          if (result === NodeFilter.FILTER_ACCEPT) return this._enter(node);
        }
        if (node === this.root || !node.parentNode) return null;
        node = node.parentNode;
        if (this._accept(node) === NodeFilter.FILTER_ACCEPT) return this._enter(node);
      }
      return null;
    }
    parentNode() {
      let node = this.currentNode;
      while (node && node !== this.root) {
        node = node.parentNode;
        if (node && this._accept(node) === NodeFilter.FILTER_ACCEPT) return this._enter(node);
      }
      return null;
    }
    // A skipped node is replaced by its children.
    _child(first, next) {
      let node = this.currentNode[first];
      while (node) {
        const result = this._accept(node);
        if (result === NodeFilter.FILTER_ACCEPT) return this._enter(node);
        if (result === NodeFilter.FILTER_SKIP && node[first]) { node = node[first]; continue; }
        while (node && !node[next]) {
          node = node.parentNode;
          if (!node || node === this.root || node === this.currentNode) return null;
        }
        node = node?.[next];
      }
      return null;
    }
    firstChild() { return this._child("firstChild", "nextSibling"); }
    lastChild() { return this._child("lastChild", "previousSibling"); }
    _sibling(next, first) {
      let node = this.currentNode;
      if (node === this.root) return null;
      while (true) {
        let sibling = node[next];
        while (sibling) {
          node = sibling;
          const result = this._accept(node);
          if (result === NodeFilter.FILTER_ACCEPT) return this._enter(node);
          sibling = result === NodeFilter.FILTER_REJECT ? node[next] : node[first] || node[next];
        }
        node = node.parentNode;
        if (!node || node === this.root || this._accept(node) === NodeFilter.FILTER_ACCEPT) return null;
      }
    }
    nextSibling() { return this._sibling("nextSibling", "firstChild"); }
    previousSibling() { return this._sibling("previousSibling", "lastChild"); }
  }
  Object.defineProperty(TreeWalker.prototype, Symbol.toStringTag, { value: "TreeWalker" });

  // Iterators that still exist, so that removing a node can move their position.
  const liveIterators = new Set();
  function following(node, root, inside = true) {
    if (inside && node.firstChild) return node.firstChild;
    for (let at = node; at && at !== root; at = at.parentNode)
      if (at.nextSibling) return at.nextSibling;
    return null;
  }
  function lastInside(node) {
    while (node.lastChild) node = node.lastChild;
    return node;
  }
  function leaveIterators(node) {
    for (const entry of liveIterators) {
      const iterator = weak ? entry.deref() : entry;
      if (!iterator) { liveIterators.delete(entry); continue; }
      const state = iteratorData.get(iterator);
      if (!node.contains(state.reference) || node.contains(state.root)) continue;
      if (state.before) {
        const next = following(node, state.root, false);
        if (next) { state.reference = next; continue; }
        state.before = false;
      }
      state.reference = node.previousSibling ? lastInside(node.previousSibling) : node.parentNode;
    }
  }
  const iteratorData = new WeakMap();
  class NodeIterator {
    constructor(token, root, whatToShow, filter) {
      if (token !== internalToken) throw new TypeError("Illegal constructor");
      if (!(root instanceof Node)) throw new TypeError("Expected a Node");
      const walker = new TreeWalker(root, whatToShow, filter);
      iteratorData.set(this, { root, walker, filter: filter ?? null, reference: root, before: true, active: false });
      liveIterators.add(weak ? new WeakRef(this) : this);
    }
    get root() { return iteratorData.get(this).root; }
    get whatToShow() { return iteratorData.get(this).walker.whatToShow; }
    get filter() { return iteratorData.get(this).filter; }
    get referenceNode() { return iteratorData.get(this).reference; }
    get pointerBeforeReferenceNode() { return iteratorData.get(this).before; }
    nextNode() { return step(this, true); }
    previousNode() { return step(this, false); }
    detach() {}
  }
  function step(iterator, forward) {
    const state = iteratorData.get(iterator);
    if (state.active) fail("InvalidStateError", "The iterator is already running its filter");
    let node = state.reference, before = state.before;
    while (true) {
      if (before !== forward) {
        node = forward ? following(node, state.root)
          : node === state.root ? null
          : node.previousSibling ? lastInside(node.previousSibling) : node.parentNode;
        if (!node) return null;
      } else before = !forward;
      state.active = true;
      let result;
      try { result = state.walker._accept(node); } finally { state.active = false; }
      if (result === NodeFilter.FILTER_ACCEPT) break;
    }
    state.reference = node;
    state.before = before;
    return node;
  }
  Object.defineProperty(NodeIterator.prototype, Symbol.toStringTag, { value: "NodeIterator", configurable: true });

  class DataTransfer {
    constructor() {
      this._data = new Map();
      this.dropEffect = "none";
      this.effectAllowed = "uninitialized";
      this.files = [];
    }
    get types() {
      return Object.freeze([...this._data.keys()]);
    }
    getData(format) {
      return this._data.get(String(format).toLowerCase()) || "";
    }
    setData(format, data) {
      this._data.set(String(format).toLowerCase(), String(data));
    }
    clearData(format) {
      if (format !== undefined) {
        this._data.delete(String(format).toLowerCase());
      } else {
        this._data.clear();
      }
    }
    setDragImage(image, x, y) {}
  }
  Object.defineProperty(DataTransfer.prototype, Symbol.toStringTag, { value: "DataTransfer" });

  class DragEvent extends (globalThis.MouseEvent || Event) {
    constructor(type, init = {}) {
      super(type, init);
      this.dataTransfer = init.dataTransfer || new DataTransfer();
    }
  }
  Object.defineProperty(DragEvent.prototype, Symbol.toStringTag, { value: "DragEvent" });

  class ClipboardEvent extends Event {
    constructor(type, init = {}) {
      super(type, init);
      this.clipboardData = init.clipboardData || new DataTransfer();
    }
  }
  Object.defineProperty(ClipboardEvent.prototype, Symbol.toStringTag, { value: "ClipboardEvent" });

  class Document extends Node {
    elementFromPoint(x,y) { return wrap(host("elementFromPoint",this._id,String(Number(x)),String(Number(y)))); }
    elementsFromPoint(x,y) { 
      const found = host("elementsFromPoint", this._id, String(Number(x)), String(Number(y))).map((id) => wrap(id));
      // The root covers the whole viewport, whatever its size.
      const root = this.documentElement, inside = x >= 0 && y >= 0 && x <= innerWidth && y <= innerHeight;
      if (root && inside && found.at(-1) !== root) found.push(root);
      return found;
    }
    constructor(id, info) {
      if (id === undefined) return wrap(host("createDocument"));
      super(id, info);
    }
    get documentElement() {
      return this.firstElementChild;
    }
    get head() {
      return this.querySelector("head");
    }
    get body() {
      return this.querySelector("body");
    }
    set body(value) {
      if (this.body) this.body.replaceWith(value);
      else this.documentElement.appendChild(value);
    }
    get scripts() {
      return this.getElementsByTagName("script");
    }
    get visibilityState() {
      return this === document ? this._visibility || "visible" : "hidden";
    }
    get hidden() {
      return this.visibilityState === "hidden";
    }
    get domain() {
      return new URL(this.URL).hostname;
    }
    set domain(value) {
      // Each Wega tab is origin-keyed; legacy domain relaxation is disabled.
      // Keep the origin used by cookies, storage, fetch and other tabs intact.
      host("documentDomain", String(value));
    }
    createRange() {
      const range = new Range();
      range._start = [this, 0];
      range._end = [this, 0];
      return range;
    }
    getSelection() {
      if (!this._selection) this._selection = new Selection(this);
      return this._selection;
    }
    get designMode() {
      return this._designMode || "off";
    }
    set designMode(val) {
      const lower = String(val).toLowerCase();
      this._designMode = lower === "on" ? "on" : "off";
    }
    createTreeWalker(root, whatToShow = NodeFilter.SHOW_ALL, filter = null) {
      return new TreeWalker(root, whatToShow, filter);
    }
    createNodeIterator(root, whatToShow = NodeFilter.SHOW_ALL, filter = null) {
      return new NodeIterator(internalToken, root, whatToShow, filter);
    }
    execCommand(command, showUI = false, value = "") {
      const cmd = String(command).toLowerCase();
      const sel = this.getSelection();
      switch (cmd) {
        case "selectall": {
          let target = this.activeElement && this.activeElement.isContentEditable ? this.activeElement : null;
          if (!target && sel.anchorNode) {
            let cur = sel.anchorNode.nodeType === 1 ? sel.anchorNode : sel.anchorNode.parentElement;
            while (cur && cur.isContentEditable && cur.parentElement && cur.parentElement.isContentEditable) {
              cur = cur.parentElement;
            }
            if (cur && cur.isContentEditable) target = cur;
          }
          if (!target) target = this.body || this.documentElement;
          if (target) sel.selectAllChildren(target);
          return true;
        }
        case "copy": {
          const text = sel.toString();
          if (text) {
            try { host("clipboardWrite", text); } catch(_) {}
          }
          const evt = new CustomEvent("copy", { bubbles: true, cancelable: true });
          (sel.anchorNode?.parentElement || this.body || this.documentElement)?.dispatchEvent(evt);
          return true;
        }
        case "cut": {
          const text = sel.toString();
          if (text) {
            try { host("clipboardWrite", text); } catch(_) {}
          }
          const evt = new CustomEvent("cut", { bubbles: true, cancelable: true });
          const target = sel.anchorNode?.parentElement || this.body || this.documentElement;
          if (!target?.dispatchEvent(evt)) return true;
          sel.deleteFromDocument();
          return true;
        }
        case "paste": {
          let text = String(value || "");
          if (!text) {
            try { text = host("clipboardRead") || ""; } catch(_) {}
          }
          if (text) {
            const evt = new CustomEvent("paste", { bubbles: true, cancelable: true });
            const target = sel.anchorNode?.parentElement || this.body || this.documentElement;
            if (target?.dispatchEvent(evt)) {
              if (sel.rangeCount > 0) {
                const range = sel.getRangeAt(0);
                range.deleteContents();
                const node = this.createTextNode(text);
                range.insertNode(node);
                range.collapse(false);
              }
            }
          }
          return true;
        }
        case "inserttext": {
          const text = String(value || "");
          if (sel.rangeCount > 0) {
            const range = sel.getRangeAt(0);
            range.deleteContents();
            const node = this.createTextNode(text);
            range.insertNode(node);
            range.collapse(false);
          }
          return true;
        }
        case "delete":
        case "forwarddelete": {
          sel.deleteFromDocument();
          return true;
        }
        case "bold":
        case "italic":
        case "underline": {
          if (sel.rangeCount > 0 && !sel.isCollapsed) {
            const tag = cmd === "bold" ? "b" : cmd === "italic" ? "i" : "u";
            const el = this.createElement(tag);
            try { sel.getRangeAt(0).surroundContents(el); } catch(_) {}
          }
          return true;
        }
        case "undo":
        case "redo":
          return true;
        default:
          return false;
      }
    }
    queryCommandSupported(command) {
      const cmd = String(command).toLowerCase();
      return [
        "selectall", "copy", "cut", "paste", "inserttext", "delete", "forwarddelete",
        "bold", "italic", "underline", "undo", "redo"
      ].includes(cmd);
    }
    queryCommandEnabled(command) {
      return this.queryCommandSupported(command);
    }
    queryCommandState(command) {
      const cmd = String(command).toLowerCase();
      const sel = this.getSelection();
      if (!sel.anchorNode) return false;
      const tag = cmd === "bold" ? "b, strong" : cmd === "italic" ? "i, em" : cmd === "underline" ? "u" : null;
      if (!tag) return false;
      const parent = sel.anchorNode.nodeType === 1 ? sel.anchorNode : sel.anchorNode.parentElement;
      return !!parent?.closest(tag);
    }
    queryCommandValue(command) {
      return "";
    }
    get defaultView() {
      return this === document ? globalThis : (this._defaultView || null);
    }
    get location() {
      return this === document ? globalThis.location : (this._location || null);
    }
    set location(value) {
      if (this === document) globalThis.location.href = String(value);
      else if (this._location) this._location.href = String(value);
    }
    get URL() {
      if (this === document) return host("url");
      return this._location ? this._location.href : "about:blank";
    }
    get documentURI() {
      return this.URL;
    }
    get baseURI() {
      return this.URL;
    }
    get contentType() {
      return "text/html";
    }
    get characterSet() { return "UTF-8"; }
    get charset() { return this.characterSet; }
    get inputEncoding() { return this.characterSet; }
    get readyState() { return this._readyState || "loading"; }
    set readyState(value) { this._readyState = value; }
    get images() { return this.getElementsByTagName("img"); }
    get embeds() { return this.getElementsByTagName("embed"); }
    get plugins() { return this.embeds; }
    get forms() { return this.getElementsByTagName("form"); }
    get links() { return nodeList(() => [...this.querySelectorAll("a[href],area[href]")], true); }
    getElementsByTagNameNS(namespace, localName) {
      return nodeList(() => [...this.querySelectorAll("*")].filter(node =>
        (namespace === "*" || node.namespaceURI === (namespace || null)) &&
        (localName === "*" || node.localName === localName)), true);
    }
    createAttribute(name) { return makeAttribute(this, null, String(name).toLowerCase(), ""); }
    createAttributeNS(namespace, name) { return makeAttribute(this, namespace || null, name, ""); }
    get compatMode() {
      return "CSS1Compat";
    }
    get title() {
      return (this.querySelector("title")?.textContent || "").replace(/[\t\n\f\r ]+/g, " ").replace(/^ | $/g, "");
    }
    set title(value) {
      let title = this.querySelector("title");
      if (!title) {
        title = this.createElement("title");
        (this.head || this.documentElement).appendChild(title);
      }
      title.textContent = value;
    }
    querySelector(selector) {
      return wrap(host("queryIn", this._id, String(selector)), this);
    }
    querySelectorAll(selector) {
      const nodes = host("queryAllIn", this._id, String(selector)).map((id) =>
        wrap(id, this),
      );
      return nodeList(() => nodes);
    }
    getElementById(id) {
      return wrap(host("getById", String(id), this._id), this);
    }
    getElementsByTagName(name) {
      return nodeList(() => [...this.querySelectorAll(String(name))], true, null, true, "structure");
    }
    getElementsByClassName(names) {
      return nodeList(
        () => [
          ...this.querySelectorAll(
            String(names)
              .trim()
              .split(/\s+/)
              .map((n) => "." + cssEscape(n))
              .join(""),
          ),
        ],
        true,
      );
    }
    getElementsByName(name) {
      name = String(name);
      return nodeList(
        () =>
          [...this.querySelectorAll("[name]")].filter(
            (element) =>
              element.namespaceURI === "http://www.w3.org/1999/xhtml" &&
              element.getAttribute("name") === name,
          ),
        false,
        null,
        true,
      );
    }
    createElement(name, options) {
      if ((typeof options === "string" && options) || options?.is) fail("NotSupportedError", "Customized built-in elements are not implemented");
      name = String(name).toLowerCase();
      if (!/^[a-z_][\w.:-]*$/i.test(name))
        fail("InvalidCharacterError", "Invalid element name");
      const element = wrap(host("create", name, this._id), this);
      if (name === "script") element._forceAsync = true;
      return element;
    }
    createElementNS(namespace, name, options) {
      if ((typeof options === "string" && options) || options?.is) fail("NotSupportedError", "Customized built-in elements are not implemented");
      return wrap(
        host("createNS", String(namespace || ""), String(name), this._id),
        this,
      );
    }
    createTextNode(text) {
      return wrap(host("createText", String(text), this._id), this);
    }
    createComment(text) {
      return wrap(host("createComment", String(text), this._id), this);
    }
    createDocumentFragment() {
      return wrap(host("createFragment", this._id), this);
    }
    createEvent(name) {
      const event = new Event("uninitialized");
      if (!event.initCustomEvent)
        event.initCustomEvent = function (type, bubbles, cancelable, detail) {
          this.initEvent(type, bubbles, cancelable);
          this.detail = detail;
        };
      return event;
    }
    get implementation() {
      if (!this._implementation) {
        this._implementation = new DOMImplementation();
        this._implementation._document = this;
      }
      return this._implementation;
    }
    importNode(node, deep = false) {
      const clone = node.cloneNode(deep);
      setOwner(clone, this);
      return clone;
    }
    adoptNode(node) {
      const oldOwner = node.ownerDocument;
      node.remove();
      component("customAdopt", node._id, oldOwner?._id || "", this._id);
      setOwner(node, this);
      flushComponents();
      return node;
    }
    get activeElement() {
      const focused = wrap(host("active"), this);
      return (focused && retarget(focused, this)) || this.body;
    }
    get currentScript() {
      return this === document ? currentScript : null;
    }
    write(...text) {
      if (this === document) host("write", text.join(""));
    }
    writeln(...text) {
      this.write(...text, "\n");
    }
    open() {
      return this;
    }
    close() {}
    hasFocus() {
      return true;
    }
  }
  function defineHandler(target, name) {
    if (web) {
      web.event.defineEventHandler(
        target,
        name,
        undefined,
        name === "error" && target === globalThis,
      );
      return;
    }
    Object.defineProperty(target, "on" + name, {
      configurable: true,
      enumerable: true,
      get() {
        return this._handlers?.get(name)?.handler || null;
      },
      set(handler) {
        if (!this._handlers) this._handlers = new Map();
        let entry = this._handlers.get(name);
        if (!entry) {
          entry = { handler: null };
          this._handlers.set(name, entry);
          this.addEventListener(name, (event) => {
            if (
              typeof entry.handler === "function" &&
              (name === "error" && this === globalThis
                ? entry.handler.call(
                    this,
                    event.message,
                    "",
                    0,
                    0,
                    event.error,
                  ) === true
                : entry.handler.call(this, event) === false)
            )
              event.preventDefault();
          });
        }
        entry.handler = typeof handler === "function" ? handler : null;
      },
    });
  }
  function ensureHandler(name) {
    if (!Object.getOwnPropertyDescriptor(Element.prototype, "on" + name))
      defineHandler(Element.prototype, name);
  }
  /** Set the handler that the content attribute `attribute` ("onclick") holds as source. */
  function setInlineHandler(element, attribute, source) {
    ensureHandler(attribute.slice(2));
    const onWindow = attribute === "onerror" && /^(body|frameset)$/.test(element._info.localName);
    element[attribute] = onWindow
      ? new Function("event", "source", "lineno", "colno", "error", source)
      : new Function("event", source);
  }
  /** The handlers `body` and `frameset` share with the window (HTML: "Window-reflecting body
   *  element event handler set" and `WindowEventHandlers`). */
  const windowHandlers = [
    "blur", "error", "focus", "load", "resize", "scroll",
    "afterprint", "beforeprint", "beforeunload", "hashchange", "languagechange", "message",
    "messageerror", "offline", "online", "pagehide", "pageshow", "popstate",
    "rejectionhandled", "storage", "unhandledrejection", "unload",
  ];
  function reflectWindowHandlers(prototype) {
    for (const name of windowHandlers) {
      const property = "on" + name;
      Object.defineProperty(prototype, property, {
        configurable: true,
        enumerable: true,
        // A document without a window has nowhere to send them.
        get() {
          return this.ownerDocument === document ? globalThis[property] : null;
        },
        set(handler) {
          if (this.ownerDocument === document) globalThis[property] = handler;
        },
      });
    }
  }
  // Native input resolves its target by id. A node that no longer exists (dropped between the
  // hit-test and the dispatch, e.g. by an earlier handler) is not an error: the event is ignored.
  Object.defineProperty(globalThis, "__wega_node", {
    value: (id) => {
      try {
        return wrap(id);
      } catch (error) {
        if (String(error?.message).includes("Node no longer exists")) return null;
        throw error;
      }
    },
  });
  defineHandler(Document.prototype, "visibilitychange");
  Object.defineProperty(Document.prototype, "cookie", {
    get() {
      return host("cookie");
    },
    set(value) {
      host("setCookie", String(value));
    },
  });
  Document.prototype.exitFullscreen = function() {
    return new Promise((resolve) => {
      try { host("exitFullscreen"); } catch(_) {}
      currentFullscreenElement = null;
      const ev = new Event("fullscreenchange", { bubbles: true });
      this.dispatchEvent(ev);
      resolve();
    });
  };

  Object.defineProperty(Document.prototype, "fullscreenElement", {
    get() { return currentFullscreenElement; },
    configurable: true,
  });

  Object.defineProperty(Document.prototype, "fullscreenEnabled", {
    get() { return true; },
    configurable: true,
  });

  for (const name of [
    "click",
    "dblclick",
    "beforeinput",
    "compositionstart",
    "compositionupdate",
    "compositionend",
    "input",
    "change",
    "submit",
    "reset",
    "focus",
    "blur",
    "keydown",
    "keyup",
    "pointerdown",
    "pointerup",
    "mousedown",
    "mouseup",
    "load",
    "error",
    "dragstart",
    "drag",
    "dragenter",
    "dragover",
    "dragleave",
    "drop",
    "dragend",
    "copy",
    "cut",
    "paste",
  ])
    ensureHandler(name);
  const mutationObservers = new Set();
  let scheduled = false;
  class MutationRecord {
    constructor(token, record) {
      if (token !== internalToken) throw new TypeError("Illegal constructor");
      recordData.set(this, record);
    }
  }
  for (const name of ["type", "target", "addedNodes", "removedNodes", "previousSibling", "nextSibling", "attributeName", "attributeNamespace", "oldValue"])
    Object.defineProperty(MutationRecord.prototype, name, { configurable: true, enumerable: true, get() {
      const state = recordData.get(this); if (!state) throw new TypeError("Illegal invocation"); return state[name];
    }});
  function notify(target, type, detail = {}) {
    if (!mutationObservers.size) return;
    for (const observer of mutationObservers) {
      const state = observerData.get(observer);
      let interested = false, oldValue = false;
      for (const [root, options] of [...state.targets, ...state.transient]) {
        if (root !== target && !(options.subtree && root.contains(target))) continue;
        if (type === "childList" && options.subtree)
          for (const node of detail.removedNodes || []) state.transient.set(node, options);
        if (!options[type] || (type === "attributes" && options.attributeFilter && !options.attributeFilter.includes(detail.attributeName))) continue;
        interested = true;
        oldValue ||= type === "attributes" ? !!options.attributeOldValue : !!options.characterDataOldValue;
      }
      if (!interested) continue;
      const added = [...(detail.addedNodes || [])], removed = [...(detail.removedNodes || [])];
      state.records.push(new MutationRecord(internalToken, {
        type, target, previousSibling: null, nextSibling: null, attributeName: null,
        attributeNamespace: null, ...detail, oldValue: oldValue ? detail.oldValue ?? null : null,
        addedNodes: nodeList(() => added), removedNodes: nodeList(() => removed),
      }));
    }
    if (scheduled) return;
    scheduled = true;
    (globalThis.queueMicrotask || (fn => Promise.resolve().then(fn)))(() => {
      scheduled = false;
      for (const observer of [...mutationObservers]) {
        const state = observerData.get(observer), records = observer.takeRecords();
        state.transient.clear();
        if (records.length) try { Reflect.apply(state.callback, observer, [records, observer]); } catch (error) { report(error); }
      }
    });
  }
  class MutationObserver {
    constructor(callback) {
      if (typeof callback !== "function") throw new TypeError("Callback required");
      observerData.set(this, { callback, targets: new Map(), transient: new Map(), records: [] });
    }
    observe(target, options) {
      const normalized = { ...options };
      if (options.attributes === undefined && (options.attributeOldValue !== undefined || options.attributeFilter !== undefined)) normalized.attributes = true;
      if (options.characterData === undefined && options.characterDataOldValue !== undefined) normalized.characterData = true;
      if ((!normalized.childList && !normalized.attributes && !normalized.characterData) ||
          (!normalized.attributes && (options.attributeOldValue || options.attributeFilter !== undefined)) ||
          (!normalized.characterData && options.characterDataOldValue)) throw new TypeError("Invalid mutation observer options");
      const state = observerData.get(this);
      state.targets.set(target, normalized); state.transient.clear(); mutationObservers.add(this);
    }
    disconnect() { const s = observerData.get(this); s.targets.clear(); s.transient.clear(); s.records = []; mutationObservers.delete(this); }
    takeRecords() { const s = observerData.get(this), records = s.records; s.records = []; return records; }
  }
  // CSSOM "serialize an identifier".
  const cssEscape = (value) => {
    const text = String(value);
    return [...text].map((c, at) => {
      const code = c.codePointAt(0), digit = c >= "0" && c <= "9";
      if (!code) return "\ufffd";
      if (code < 32 || code === 127 || (digit && (at === 0 || (at === 1 && text[0] === "-")))) return `\\${code.toString(16)} `;
      return code >= 128 || (/[\w-]/.test(c) && text !== "-") ? c : "\\" + c;
    }).join("");
  };
  const timers = new Map();
  let timerId = 0;
  function schedule(fn, delay, repeat, args) {
    if (timers.size >= 256) throw new Error("Timer limit exceeded");
    const id = ++timerId;
    timers.set(id, {
      fn,
      args,
      delay: Math.max(4, Number(delay) || 0),
      due: host("now") + Math.max(4, Number(delay) || 0),
      repeat,
    });
    return id;
  }
  document = wrap(host("root"));
  document.readyState = "loading";
  document.addEventListener("error", (event) => {
    const media = event.target;
    if (!media || !["VIDEO", "AUDIO"].includes(media.tagName) || !media.error || media.error.code === 1) return;
    const existing = media.nextElementSibling;
    if (existing && existing.hasAttribute("data-wega-media-message")) existing.remove();
    const panel = document.createElement("div");
    panel.setAttribute("data-wega-media-message", "");
    panel.setAttribute("role", "status");
    panel.style.cssText = "font:14px system-ui;padding:12px;margin:8px 0;border:1px solid currentColor;border-radius:8px;max-width:38rem";
    const message = document.createElement("p");
    message.textContent = media.error.code === 2
      ? "The media could not be downloaded. Check your connection or try again."
      : "This media could not be played. Its format may be unsupported, or the file may be damaged.";
    panel.append(message);
    try {
      const url = new URL(media.currentSrc || media.src || "about:blank", location.href);
      if (["http:", "https:"].includes(url.protocol)) {
        const download = document.createElement("a");
        download.href = url.href;
        download.setAttribute("download", "");
        download.textContent = "Download media to play in another app";
        panel.append(download);
      }
    } catch {}
    media.after(panel);
  }, true);

  connected.set(document._id, document);
  const globalEvents = new BaseTarget();
  class Window extends BaseTarget {
    constructor() {
      throw new TypeError("Illegal constructor");
    }
  }
  Object.setPrototypeOf(globalEvents, Window.prototype);
  Object.defineProperty(Window.prototype, Symbol.toStringTag, { value: "Window" });
  // HTML named properties live behind Window's own properties and remain live
  // when an element is renamed, removed, or shadowed by a script-owned property.
  const namedWindow = (key) =>
    typeof key === "string" && key.length ? host("windowNamed", key) : [];
  Object.setPrototypeOf(
    globalThis,
    new Proxy(globalEvents, {
      has(target, key) {
        return Reflect.has(target, key) || namedWindow(key).length > 0;
      },
      get(target, key, receiver) {
        if (Reflect.has(target, key)) return Reflect.get(target, key, receiver);
        const ids = namedWindow(key);
        if (!ids.length) return undefined;
        return ids.length === 1
          ? wrap(ids[0])
          : nodeList(() => namedWindow(key).map((id) => wrap(id)), true);
      },
    }),
  );
  for (const method of [
    "addEventListener",
    "removeEventListener",
    "dispatchEvent",
  ])
    Object.defineProperty(globalThis, method, {
      value: BaseTarget.prototype[method].bind(globalThis),
      writable: true,
      configurable: true,
    });
  for (const name of [
    "load",
    "beforeunload",
    "unload",
    "resize",
    "scroll",
    "popstate",
    "hashchange",
    "DOMContentLoaded",
    "error",
    "message",
  ])
    defineHandler(globalThis, name);
  for (const name of windowHandlers)
    if (!("on" + name in globalThis)) defineHandler(globalThis, name);
  for (const name of ["HTMLBodyElement", "HTMLFrameSetElement"])
    if (plainHtmlInterfaces[name]) reflectWindowHandlers(plainHtmlInterfaces[name].prototype);
  Object.assign(globalThis, plainHtmlInterfaces);
  Object.assign(globalThis, {
    Node,
    CharacterData,
    Attr,
    NamedNodeMap,
    MutationRecord,
    Element,
    HTMLElement,
    ...svgInterfaces,
    HTMLIFrameElement,
    DOMTokenList,
    ValidityState,
    HTMLInputElement,
    HTMLTextAreaElement,
    HTMLSelectElement,
    HTMLOptionElement,
    HTMLButtonElement,
    HTMLFormElement,
    HTMLAnchorElement,
    HTMLImageElement,
    HTMLCanvasElement,
    HTMLMediaElement,
    HTMLAudioElement,
    HTMLVideoElement,
    Audio: HTMLAudioElement,
    MediaError,
    TimeRanges,
    MediaMetadata,
    MediaSession,
    HTMLScriptElement,
    HTMLTemplateElement,
    HTMLSlotElement,
    ShadowRoot,
    CustomElementRegistry,
    customElements,
    CanvasRenderingContext2D,
    OffscreenCanvasRenderingContext2D,
    WebGLRenderingContext,
    WebGL2RenderingContext,
    WebGLBuffer,
    WebGLShader,
    WebGLProgram,
    WebGLTexture,
    WebGLFramebuffer,
    WebGLRenderbuffer,
    WebGLUniformLocation,
    OffscreenCanvas,
    ImageData,
    Path2D,
    CanvasGradient,
    CanvasPattern,
    Document,
    HTMLDocument: Document,
    DocumentFragment,
    Range,
    Text,
    Comment,
    NodeList,
    HTMLCollection,
    CSSStyleDeclaration,
    MutationObserver,
    Event,
    MessageEvent: web.MessageEvent,
    EventTarget: BaseTarget,
    Window,
    Screen,
    screen,
    document,
    window: globalThis,
    self: globalThis,
    top: globalThis,
    parent: globalThis,
    frames: globalThis,
    postMessage(message, targetOrigin = "/", transfer = []) {
      if (targetOrigin !== null && typeof targetOrigin === "object") {
        transfer = targetOrigin.transfer || [];
        targetOrigin = targetOrigin.targetOrigin === undefined ? "/" : targetOrigin.targetOrigin;
      }
      const accepts = component("messageTarget", String(targetOrigin));
      // V8/Deno owns serialization and transfer validation. Serialization errors
      // propagate synchronously; original objects are never delivered as fallback.
      const data = web.structuredClone(message, { transfer });
      const origin = host("origin");
      if (accepts) setTimeout(() => {
        const event = new web.MessageEvent("message", { data, origin, source: globalThis });
        globalThis.dispatchEvent(event);
      }, 0);
    },
    navigator: {
      userAgent:
        "Mozilla/5.0 (compatible; Wega/0.2; Blitz) AppleWebKit/537.36 (KHTML, like Gecko)",
      appName: "Netscape",
      appVersion: "5.0 (compatible; Wega/0.2; Blitz)",
      product: "Gecko",
      vendor: "",
      platform: host("platform"),
      language: "en-US",
      languages: ["en-US"],
      onLine: true,
      cookieEnabled: true,
      hardwareConcurrency: 2,
      maxTouchPoints: 0,
      webdriver: false,
      javaEnabled: () => false,
      sendBeacon: (url, data) => {
        try {
          fetch(url, { method: "POST", body: data, keepalive: true }).catch(
            () => {},
          );
          return true;
        } catch {
          return false;
        }
      },
      get mediaSession() {
        return mediaSessionInstance;
      },
      get permissions() {
        return permissionsApi;
      },
      get mediaDevices() {
        return mediaDevicesApi;
      },
      get wakeLock() {
        return wakeLockApi;
      },
      registerProtocolHandler(scheme, url) {
        host("registerProtocolHandler", String(scheme), String(url));
      },
      get serviceWorker() {
        return web && globalThis.isSecureContext ? web.serviceWorkerContainer : undefined;
      },
      clipboard: {
        async writeText(text) {
          try {
            host("clipboardWriteText", String(text));
            return undefined;
          } catch(e) {
            throw new DOMException(String(e?.message || "Clipboard write failed"), "NotAllowedError");
          }
        },
        async readText() {
          try {
            return String(host("clipboardRead") || "");
          } catch(e) {
            throw new DOMException("Clipboard read failed", "NotAllowedError");
          }
        },
      },
    },
    Audio: function Audio(src) {
      const audio = document.createElement("audio");
      if (src !== undefined) audio.src = src;
      return audio;
    },
    Image: function Image(width, height) {
      const image = document.createElement("img");
      if (width !== undefined) image.setAttribute("width", String(width));
      if (height !== undefined) image.setAttribute("height", String(height));
      return image;
    },
    alert: (message = "") => {
      host("dialog", "alert", String(message), "");
    },
    confirm: (message = "") =>
      host("dialog", "confirm", String(message), "") === "true",
    prompt: (message = "", value = "") =>
      host("dialog", "prompt", String(message), String(value)),
    open: (url = "", _target = "_blank", _features = "") => {
      if (url === "" || url === "about:blank") return null;
      if (!host("open", String(url))) return null;
      // The new page runs in its own engine; this handle cannot reach it.
return {
        closed: false,
        close() {},
        focus() {},
        blur() {},
        postMessage() {},
      };
    },
    getSelection: () => document.getSelection(),
    find: (aString, aCaseSensitive = false, aBackwards = false, aWrapAround = true, aWholeWord = false, aSearchInFrames = false, aShowDialog = false) => {
      const query = String(aString || "");
      if (!query) return false;
      const doc = window.document;
      const body = doc.body || doc.documentElement;
      if (!body) return false;
      const needle = aCaseSensitive ? query : query.toLocaleLowerCase();
      const walker = doc.createTreeWalker(body, NodeFilter.SHOW_TEXT);
      const matches = [];
      let node, count = 0;
      while ((node = walker.nextNode()) && ++count < 50000 && matches.length < 10000) {
        const parent = node.parentElement;
        if (!parent || parent.closest("script,style,noscript,textarea,input,[hidden]")) continue;
        const text = aCaseSensitive ? node.data : node.data.toLocaleLowerCase();
        let offset = 0, at;
        while ((at = text.indexOf(needle, offset)) !== -1 && matches.length < 10000) {
          matches.push({ node, offset: at, length: needle.length });
          offset = at + Math.max(1, needle.length);
        }
      }
      if (!matches.length) return false;
      const last = window.__wegaBrowserFind;
      let index = 0;
      if (last && last.query === query) {
        index = aBackwards ? (last.index - 1 + matches.length) % matches.length : (last.index + 1) % matches.length;
      } else {
        index = aBackwards ? matches.length - 1 : 0;
      }
      const match = matches[index];
      const range = doc.createRange();
      range.setStart(match.node, match.offset);
      range.setEnd(match.node, match.offset + match.length);
      const selection = window.getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      match.node.parentElement?.scrollIntoView?.({ block: "center", behavior: "auto" });
      window.__wegaBrowserFind = { query, index, total: matches.length };
      return true;
    },
    getComputedStyle: (element, pseudo) =>
      new CSSStyleDeclaration(
        element,
        true,
        /^::?(before|after)$/i.exec(String(pseudo ?? ""))?.[1].toLowerCase() ?? "",
      ),
    CSS: {
      escape: cssEscape,
      supports: (...args) => {
        if (!args.length)
          throw new TypeError("CSS.supports requires an argument");
        return args.length === 1
          ? host("supports", String(args[0]))
          : host("supportsProperty", String(args[0]), String(args[1]));
      },
    },
    console: {
      log: (...v) => host("log", v.map(String).join(" ")),
      warn: (...v) => host("log", v.map(String).join(" "), "2"),
      error: (...v) => host("log", v.map(String).join(" "), "3"),
    },
    setTimeout: (fn, delay, ...args) => schedule(fn, delay, false, args),
    setInterval: (fn, delay, ...args) => schedule(fn, delay, true, args),
    clearTimeout: (id) => timers.delete(id),
    clearInterval: (id) => timers.delete(id),
  });
  Object.defineProperty(globalThis, "frameElement", {
    configurable: true,
    enumerable: true,
    get() {
      const id = host("frameElement");
      return id ? wrap(id) : null;
    },
  });
  if (!globalThis.URL) {
    class URLFallback {
      constructor(value, base) {
        const result = host(
          "resolveURL",
          String(value),
          String(base || host("url")),
        );
        Object.assign(this, result);
      }
      toString() {
        return this.href;
      }
    }
    globalThis.URL = URLFallback;
  }
  class Location {
    constructor(token) { if (token !== internalToken) throw new TypeError("Illegal constructor"); locationData.add(this); }
    get href() { return host("url"); }
    set href(value) { __wega_location_navigate(value, false); }
    get origin() { return new URL(this.href).origin; }
    assign(value) { __wega_location_navigate(value, false); }
    replace(value) { __wega_location_navigate(value, true); }
    reload() { host("navigate", host("url")); }
    toString() { return this.href; }
  }
  for (const key of ["protocol", "host", "hostname", "port", "pathname", "search", "hash"])
    Object.defineProperty(Location.prototype, key, { configurable: true, enumerable: true,
      get() { return new URL(this.href)[key]; },
      set(value) { const url = new URL(this.href); url[key] = value; __wega_location_navigate(url.href, false); },
    });
  const location = new Location(internalToken);
  // HTML Location object creation: unforgeable own valueOf and @@toPrimitive.
  Object.defineProperty(location, "valueOf", { value: Object.prototype.valueOf, writable: false, enumerable: false, configurable: false });
  Object.defineProperty(location, Symbol.toPrimitive, { value: undefined, writable: false, enumerable: false, configurable: false });
  Object.defineProperty(globalThis, "location", { configurable: true, get: () => location, set: value => { location.href = value; } });
  Object.defineProperties(globalThis, {
    __wega_dispatch: {
      value: (type, id, event) => {
        const target = wrap(id);
        if (!target) return false;
        return !target.dispatchEvent(
          event || new Event(type, { bubbles: true, cancelable: true }),
        );
      },
    },
    __wega_visibility: {
      value: (hidden) => {
        const state = hidden ? "hidden" : "visible";
        if (document.visibilityState === state) return;
        document._visibility = state;
        document.dispatchEvent(
          new Event("visibilitychange", { bubbles: true }),
        );
      },
    },
    __wega_current_script: {
      value: (id) => {
        // The handlers in the attributes of `body` are on the window before scripts in it run.
        void document.body;
        currentScript = id === null ? null : wrap(id);
      },
    },
    __wega_script_done: {
      value: (id, ok) => {
        wrap(id)?.dispatchEvent(new Event(ok ? "load" : "error"));
      },
    },
    __wega_resources_done: {
      value: (done) => {
        const status = new Map(done);
        for (const [url, ok] of done) if (!ok) failedImages.add(url);
        for (const element of [
          ...document.querySelectorAll("img[src], link[href]"),
          ...pendingImages,
        ]) {
          const raw = element.getAttribute(
            element.localName === "img" ? "src" : "href",
          );
          let url;
          try {
            url = new URL(raw, document.URL).href;
          } catch {
            continue;
          }
          if (!status.has(url) || element._loaded === url) continue;
          element._loaded = url;
          pendingImages.delete(element);
          element.dispatchEvent(new Event(status.get(url) ? "load" : "error"));
        }
      },
    },
    __wega_submit_event: {
      value: (formId, submitterId) => {
        const form = wrap(formId);
        if (!form) return true;
        const event = new Event("submit", { bubbles: true, cancelable: true });
        event.submitter = submitterId === null ? null : wrap(submitterId);
        return !form.dispatchEvent(event);
      },
    },
    __wega_timers: {
      value: () => {
        for (const [id, timer] of [...timers]) {
          if (timer.due > host("now")) continue;
          if (timer.repeat) timer.due = host("now") + timer.delay;
          else timers.delete(id);
          try {
            typeof timer.fn === "function"
              ? timer.fn(...timer.args)
              : (0, eval)(String(timer.fn));
          } catch (error) {
            report(error);
          }
        }
      },
    },
    __wega_next_timer: {
      value: () =>
        Math.min(
          Infinity,
          ...[...timers.values()].map((t) => t.due - host("now")),
        ),
    },
  });
  // HTML [Replaceable] window.event backed by the dispatcher's current event.
  Object.defineProperty(globalThis, "event", {
    configurable: true,
    enumerable: true,
    get: () => web.event.getWegaCurrentEvent(),
    set(value) { Object.defineProperty(globalThis, "event", { value, writable: true, configurable: true, enumerable: true }); },
  });
  web.event.setWegaDomHooks({
    parent: (node, event, originalRoot) => {
      if (!node?._id) return null;
      if (node._info.nodeType === 9) return node.defaultView;
      return wrap(component("eventParent", node._id, event ? !!event.composed : true, originalRoot?._id || ""));
    },
    host: node => node?._id ? wrap(component("shadowHost", node._id)) : null,
    mode: node => shadowDescriptors.get(node)?.mode || null,
    nodeType: node => (nodeHandles.has(node) ? node._info.nodeType : undefined),
    // `getRootNode()` without the guarded getters it reads (`ownerDocument`, `nodeType`).
    ancestor: (ancestor, node) => component("shadowIncludingAncestor", ancestor._id, node._id),
    root: node => {
      const owner = node._info.nodeType === 9 ? null : node._owner || document;
      return wrap(component("componentRoot", node._id, false), owner || node);
    },
    slot: node => node?._id ? wrap(component("assignedSlotInternal", node._id)) : null,
  });
  {
    const roleOf = () => host("frameRole");
    const framesView = new Proxy(Object.create(null), {
      get(_, name) {
        if (name === "length") return host("frameList").length;
        if (name === "window" || name === "self" || name === "frames") return framesView;
        if (typeof name === "string" && /^(0|[1-9]\d*)$/.test(name)) {
          const row = host("frameList")[Number(name)];
          return row ? windowProxy("child", row.key) : undefined;
        }
        if (typeof name === "string") {
          const row = host("frameList").find(candidate => candidate.name === name);
          return row ? windowProxy("child", row.key) : undefined;
        }
        return undefined;
      },
    });
    // `frames`, `parent` and `length` are [Replaceable]: assigning replaces the accessor.
    const replaceable = (name, get) => ({ configurable: true, enumerable: true, get,
      set(value) { Object.defineProperty(globalThis, name, { value, writable: true, configurable: true, enumerable: true }); } });
    let ownName = null;
    Object.defineProperties(globalThis, {
      name: { configurable: true, enumerable: true, get: () => ownName ?? roleOf().name, set(value) { ownName = String(value); } },
      parent: replaceable("parent", () => roleOf().hasParent ? windowProxy("parent", "0") : globalThis),
      top: { configurable: true, enumerable: true, get: () => roleOf().hasParent ? windowProxy("top", "0") : globalThis },
      frames: replaceable("frames", () => framesView),
      length: replaceable("length", () => host("frameList").length),
    });
  }
  const classes = { Node, Element, Document, DocumentFragment, CharacterData, Text, Comment, CDATASection, ProcessingInstruction, DocumentType,
    Attr, NamedNodeMap, NodeList, HTMLCollection, DOMTokenList, MutationObserver, MutationRecord,
    Location, Event, EventTarget: BaseTarget, HTMLElement, ...plainHtmlInterfaces,
    HTMLScriptElement, ShadowRoot, Range, Selection, TreeWalker, DataTransfer, DragEvent, ClipboardEvent, Window, DOMImplementation, AbortSignal: web.AbortSignal,
    Notification, MediaStream, MediaStreamTrack, PermissionStatus, WakeLockSentinel, ScreenOrientation };
  globalThis.Selection = Selection;
  globalThis.TreeWalker = TreeWalker;
  Object.defineProperty(globalThis, "NodeIterator", { value: NodeIterator, configurable: true, writable: true });
  globalThis.DataTransfer = DataTransfer;
  globalThis.DragEvent = DragEvent;
  globalThis.ClipboardEvent = ClipboardEvent;
  globalThis.MessageEvent = web.MessageEvent;
  globalThis.Notification = Notification;
  globalThis.MediaStream = MediaStream;
  globalThis.MediaStreamTrack = MediaStreamTrack;
  globalThis.PermissionStatus = PermissionStatus;
  globalThis.WakeLockSentinel = WakeLockSentinel;
  globalThis.ScreenOrientation = ScreenOrientation;
  if (web) {
    globalThis.MessagePort = web.MessagePort;
    globalThis.MessageChannel = web.MessageChannel;
    globalThis.Worker = web.Worker;
    globalThis.SharedWorker = web.SharedWorker;
    globalThis.ServiceWorkerRegistration = web.ServiceWorkerRegistration;
    globalThis.ServiceWorker = web.ServiceWorker;
    web.serviceWorkerContainer.attach();
    globalThis.structuredClone = web.structuredClone;
  }
  const eventTypeGetter = Object.getOwnPropertyDescriptor(Event.prototype, "type").get;
  const targetAdd = BaseTarget.prototype.addEventListener;
  Object.defineProperty(globalThis, "__wega_semantics", { configurable: true, value: {
    classes,
    // [LegacyUnforgeable] interfaces: members become own instance properties.
    unforgeable: { Location: [location] },
    brand(name, value) {
      if (value === null || (typeof value !== "object" && typeof value !== "function")) return false;
      const Ctor = classes[name] || globalThis[name];
      if (!Ctor || !apply(isPrototypeOf, Ctor.prototype, [value])) return false;
      if (name === "Event") { try { eventTypeGetter.call(value); return true; } catch { return false; } }
      if (name === "EventTarget") { try { Reflect.apply(targetAdd, value, ["__wega_brand", null]); return true; } catch { return false; } }
      if (Ctor === Node || apply(isPrototypeOf, Node.prototype, [Ctor.prototype])) return nodeHandles.has(value);
      if (name === "NodeList" || name === "HTMLCollection") return collectionData.has(value);
      if (name === "NamedNodeMap") return namedMapData.has(value);
      if (name === "DOMTokenList") return tokenData.has(value);
      if (name === "MutationObserver") return observerData.has(value);
      if (name === "MutationRecord") return recordData.has(value);
      if (name === "Location") return locationData.has(value);
      return true;
    },
    ids(value) {
      const id = nodeHandles.get(value);
      if (id) return [id];
      const attr = attrData.get(value); if (attr?.owner) return [nodeHandles.get(attr.owner)];
      const tokens = tokenData.get(value); if (tokens) return [nodeHandles.get(tokens.element)];
      const map = namedMapData.get(value); if (map) return [nodeHandles.get(map.element)];
      return [];
    },
    construct(name, args, newTarget) {
      if (name === "Text") return document.createTextNode(args[0]);
      if (name === "Comment") return document.createComment(args[0]);
      return Reflect.construct(classes[name], args, newTarget);
    },
    wrap,
    list: nodeList,
    options: optionsOf,
  }});
})();
