// Executed in Firefox's isolated top-frame world only after an activeTab grant.
// Return a document nonce during prepare. Inspect only on a matching commit.
(() => {
  "use strict";
  if (window !== top || document.contentType !== "text/html" ||
      !["https:", "http:"].includes(location.protocol) || document.hidden) return null;
  if (globalThis.kmDocument) return globalThis.kmDocument;
  const nonce = globalThis.kmDocument = crypto.getRandomValues(new Uint32Array(4)).join("-");
  const excluded = "[hidden],[inert],[aria-hidden=true i],[aria-disabled=true i],:disabled," +
    "input,textarea,select,option,[contenteditable],[role=textbox],[role=searchbox]," +
    "[autocomplete],script,style,noscript,template,iframe,object,embed";
  const heading = "h1,h2,h3,h4,h5,h6,[role=heading]";
  const section = "section,[role=region],article,main";
  const navigation = "nav,[role=navigation]";
  const link = "a[href],[role=link]";
  const control = "button,[role=button],summary,[role=tab],[role=switch],[role=checkbox]";
  const selector = [heading,section,navigation,link,control].join(",");
  const sensitive = /password|passcode|one.time|authenticat|verification code|security code|secret|token|api.key|private key|credit card|recovery|account|sign.in|log.in|\d{4,}|@|[a-z0-9_-]{25,}/i;
  const clean = s => (s || "").replace(/[\u0000-\u001f\u007f-\u009f\u200b-\u200f\u2028-\u202e\u2066-\u2069]/g," ")
    .replace(/\s+/g," ").trim();
  function safe(s, limit = 64) {
    s = clean(s);
    return s.length <= limit && !sensitive.test(s) ? s : "";
  }

  function visible(el, viewport = true) {
    if (!el?.isConnected || el.closest(excluded) ||
        !el.checkVisibility({checkOpacity:true, checkVisibilityCSS:true, contentVisibilityAuto:true})) return false;
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return false;
    if (!viewport) return true;
    const left = Math.max(0,r.left), right = Math.min(innerWidth,r.right);
    const top = Math.max(0,r.top), bottom = Math.min(innerHeight,r.bottom);
    if (right-left < 2 || bottom-top < 2) return false;
    return el.contains(document.elementFromPoint((left+right)/2,(top+bottom)/2));
  }

  // Never use innerHTML, value or the text of hidden descendants.
  function text(el, limit = 64) {
    const walker = document.createTreeWalker(el,NodeFilter.SHOW_TEXT);
    let result = "", count = 0;
    for (let node; (node = walker.nextNode());) {
      if (++count > 80 || node.length > limit+64) return "";
      const parent = node.parentElement;
      if (parent.closest(excluded) || !parent.checkVisibility({checkOpacity:true,checkVisibilityCSS:true})) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      const r = range.getBoundingClientRect();
      if (r.width < 1 || r.height < 1) continue;
      result += " " + node.data;
      if (result.length > limit + 64) return "";
    }
    return safe(result,limit);
  }

  function role(el) {
    if (el.matches(link)) return "link";
    if (el.matches(control)) return el.matches("button,[role=button]") ? "button" : "control";
    if (el.matches(heading)) return "heading";
    return el.matches(navigation) ? "navigation" : "section";
  }

  function item(el, viewport = true) {
    if (!visible(el,viewport)) return null;
    const kind = role(el);
    const label = el.getAttribute("aria-label");
    const ref = document.getElementById(el.getAttribute("aria-labelledby") || "");
    const landmark = kind === "section" || kind === "navigation";
    const title = landmark ? el.querySelector(heading) : el;
    const words = title && visible(title,viewport) ? text(title) : "";
    const name = label ? safe(label) : ref && visible(ref,viewport) ? text(ref) : words;
    if (!name && !(kind === "navigation" && !label)) return null;
    return {el,kind,name:name || "Navigation",words};
  }

  // Only follow unmodified, local fragment links to readable landmarks.
  // Scroll directly. Never dispatch click, trigger handlers, set location or fetch a URL.
  function destination(el) {
    if (!el.matches("a[href]") || el.matches("[download],[ping],[target],[onclick],[role]:not([role=link])")) return null;
    const raw = el.getAttribute("href");
    if (!/^#[A-Za-z][\w.-]{0,79}$/.test(raw) || el.href !== location.href.split("#")[0]+raw) return null;
    const target = document.getElementById(raw.slice(1));
    if (!target?.matches(heading+","+section+","+navigation) || !visible(target,false)) return null;
    return target;
  }

  function scan() {
    const out = [];
    const walker = document.createTreeWalker(document.body,NodeFilter.SHOW_ELEMENT);
    let visited = 0;
    for (let el; (el=walker.nextNode());) {
      if (++visited > 6000 || out.length >= 200) throw new Error("limit");
      if (!el.matches(selector)) continue;
      const entry = item(el);
      if (entry) out.push(entry);
    }
    return out;
  }

  let overlay;
  function hide() {
    if (!overlay) return;
    const old = overlay;
    overlay = null;
    old.observer.disconnect();
    old.events.abort();
    clearTimeout(old.timer);
    old.host.remove();
  }

  function show(entries) {
    hide();
    const host = document.createElement("div");
    const root = host.attachShadow({mode:"closed"});
    host.style.cssText = "all:initial!important;position:fixed!important;inset:0!important;pointer-events:none!important;z-index:2147483647!important";
    host.setAttribute("aria-hidden","true");
    const boxes = [], refs = [];
    for (const entry of entries) {
      if (refs.length === 20) break;
      const {el} = entry;
      const r = el.getBoundingClientRect();
      const x = Math.max(0,Math.min(innerWidth-30,r.left));
      const y = Math.max(0,Math.min(innerHeight-24,r.top-12));
      let box;
      for (const [dx,dy] of [[0,0],[30,0],[0,24],[-30,0],[30,24],[0,-24]]) {
        const a = x+dx, b = y+dy;
        if (a<0 || b<0 || a+28>innerWidth || b+22>innerHeight ||
            boxes.some(p => Math.abs(p.a-a)<29 && Math.abs(p.b-b)<23)) continue;
        box = {a,b};
        break;
      }
      if (!box) continue;
      boxes.push(box);
      const badge = document.createElement("span");
      badge.textContent = String(refs.length+1);
      badge.style.cssText = "position:absolute;background:#bd1427;color:white;border:1px solid white;" +
        "border-radius:6px;width:26px;font:700 15px/20px system-ui;text-align:center;" +
        "box-shadow:0 1px 4px #0007;pointer-events:none;" +
        "left:"+box.a+"px;top:"+box.b+"px";
      root.append(badge);
      refs.push({...entry,target:destination(el),x:r.left,y:r.top});
    }
    if (!refs.length) return "No eligible visible targets.";
    document.documentElement.append(host);
    const events = new AbortController();
    const observer = new MutationObserver(hide);
    observer.observe(document.documentElement,{attributes:true,childList:true,characterData:true,subtree:true});
    for (const event of ["scroll","resize","pagehide","hashchange","popstate","visibilitychange"]) {
      window.addEventListener(event,hide,{capture:true,signal:events.signal});
    }
    window.addEventListener("keydown", e => { if (e.key === "Escape") hide(); },{signal:events.signal,capture:true});
    overlay = {host,refs,observer,events,timer:setTimeout(hide,30000),expires:performance.now()+30000};
    return "Showing "+refs.length+" numbers for 30 seconds. Only local section links can open.";
  }

  function jump(target) {
    hide();
    target.scrollIntoView({behavior:"instant",block:"start"});
    return visible(target) ? "Section in view." : "Could not verify section position.";
  }

  function select(n) {
    const old = overlay?.refs[n-1];
    if (!old || performance.now() >= overlay.expires || !overlay.host.isConnected ||
        overlay.observer.takeRecords().length) { hide(); throw new Error("stale"); }
    const now = item(old.el);
    const r = old.el.getBoundingClientRect();
    if (!now || old.name !== now.name || old.words !== now.words || old.kind !== now.kind ||
        r.left !== old.x || r.top !== old.y || old.target !== destination(old.el)) {
      hide();
      throw new Error("stale");
    }
    if (!old.target) return old.kind+" “"+old.name+"” requires manual interaction.";
    return jump(old.target);
  }

  function inspect(op,arg) {
    if (op === "hide") { hide(); return "Numbers hidden."; }
    if (op === "identity") return location.hostname.slice(0,100)+" · "+(safe(document.title,100) || "Title unavailable");
    if (op === "select") return select(arg);
    if (op === "numbers") hide();
    const entries = scan();
    const controls = entries.filter(e => ["link","button","control"].includes(e.kind));
    if (op === "numbers") return show(controls);
    const rows = op === "controls" ? controls : entries.filter(e =>
      op === "navigation" ? ["navigation","section","link"].includes(e.kind) :
      op === "links" ? e.kind === "link" : e.kind === "heading");
    if (!rows.length) return "No eligible visible results.";
    return rows.slice(0,5).map(e => e.kind+" “"+e.name+"”").join(" · ") +
      (rows.length > 5 ? " and "+(rows.length-5)+" more." : "");
  }

  browser.runtime.onMessage.addListener(msg => {
    if (msg.dismiss) { hide(); return; }
    if (msg.document !== nonce || document.hidden) return;
    try {
      return Promise.resolve({detail:inspect(msg.op,msg.arg)});
    } catch (e) {
      return Promise.resolve({error:e.message === "stale" ? "stale" : "failed"});
    }
  });
  return nonce;
})();
