"use strict";
// Firefox owns this connection. Never expose a listener to a web page.
let port, pending, epoch = 0;
const { tabs, windows, browserAction: button } = browser;
const fail = state => { throw new Error(state); };
const pages = ["controls","links","headings","navigation","identity","numbers","hide","select",
  "follow","locate","section","nextHeading","previousHeading","returnPosition","paragraph","selection","title"];
let numberedTab, navigation = 0;
function dismiss() {
  const id = numberedTab;
  numberedTab = undefined;
  if (id !== undefined) tabs.sendMessage(id,{dismiss:true},{frameId:0}).catch(() => {});
}
const changed = () => { epoch++; dismiss(); };
tabs.onActivated.addListener(changed);
tabs.onRemoved.addListener(changed);
tabs.onMoved.addListener(changed);
tabs.onUpdated.addListener((id, info) => {
  if (info.status === "loading" && (id === pending?.tab?.id || id === numberedTab)) changed();
  if (info.status === "loading" || info.url !== undefined) navigation++;
});
windows.onCreated.addListener(changed);
windows.onRemoved.addListener(changed);

async function target() {
  const all = await windows.getAll({ windowTypes: ["normal"] });
  if (all.length !== 1 || all[0].incognito) fail("ambiguous");
  const list = await tabs.query({ windowId: all[0].id });
  const active = list.filter(t => t.active);
  if (active.length !== 1 || active[0].incognito || active[0].discarded) fail("ambiguous");
  return { tab: active[0], list: list.filter(t => !t.hidden) };
}

function validate({op, arg}) {
  if (pages.includes(op)) {
    if (["follow","locate","section"].includes(op)) {
      if (typeof arg !== "string" || !/^[a-zA-Z0-9 '-]{1,120}$/.test(arg) || !/[a-zA-Z0-9]/.test(arg)) fail("invalid");
      return;
    }
    if (op === "select" ? !Number.isInteger(arg) || arg < 1 || arg > 20 : arg !== null) fail("invalid");
    return;
  }
  switch (op) {
    case "visit": {
      const url = new URL(arg);
      if (typeof arg !== "string" || arg.length > 120 ||
          !/^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$/.test(url.hostname) ||
          arg.split("/").some(s => s === "." || s === "..") ||
          url.protocol !== "https:" || url.username || url.password || url.port ||
          url.search || url.hash || !/^https:\/\/[a-z0-9.-]+(\/[a-zA-Z0-9._~/-]*)?$/.test(arg)) fail("invalid");
      break;
    }
    case "find": case "search":
      if (typeof arg !== "string" || !/^[a-z0-9 '-]{1,120}$/.test(arg)) fail("invalid");
      break;
    case "tab": case "scroll":
      if (!Number.isInteger(arg) || (op === "tab" ? arg < 1 || arg > 10 :
          arg === 0 || Math.abs(arg) > 6)) fail("invalid");
      break;
    default:
      if (!["probe","focus","new","next","previous","back","forward","reload","top","bottom",
        "zoomIn","zoomOut","zoomReset","close"].includes(op) || arg !== null) fail("invalid");
  }
}

async function confirmTarget(job) {
  const current = await target();
  if (job !== pending || job.epoch !== epoch || Date.now() > job.until ||
      job.tab.id !== current.tab.id || job.tab.windowId !== current.tab.windowId ||
      job.list.map(t => t.id).join() !== current.list.map(t => t.id).join()) fail("changed");
  return current;
}

async function perform(job) {
  const {op, arg} = job.cmd;
  const {tab, list} = await confirmTarget(job);
  const id = tab.id;
  if (pages.includes(op)) {
    if (!job.document) fail("grant");
    if (["numbers","follow","locate","section"].includes(op)) numberedTab = id;
    if (job.cmd.transfer) {
      job.source = [tab.windowId, id, job.document, job.epoch, job.navigation].join(":");
      if (job.cmd.transfer === "verify" && job.source !== job.cmd.source) fail("changed");
      if (job.cmd.transfer === "begin" && !(await windows.get(tab.windowId)).focused) fail("changed");
      await confirmTarget(job);
      if (job.navigation !== navigation) fail("changed");
    }
    const result = await tabs.sendMessage(id,{...job.cmd,document:job.document},{frameId:0});
    await confirmTarget(job);
    if (result?.error === "stale") fail("stale");
    if (!result || typeof result.detail !== "string" || result.detail.length > 480) fail("unsupported");
    if (job.cmd.transfer) {
      if (!result.eligible || !result.detail || job.navigation !== navigation) fail("changed");
      if (job.cmd.transfer === "begin" && !(await windows.get(tab.windowId)).focused) fail("changed");
      await confirmTarget(job);
      if (job.navigation !== navigation) fail("changed");
    }
    job.detail = result.detail;
    return;
  }
  switch (op) {
    case "probe": return;
    case "focus":
      await windows.update(tab.windowId,{focused:true});
      if (!(await windows.get(tab.windowId)).focused) fail("changed");
      break;
    case "visit": case "new": case "search": {
      const url = op === "visit" ? arg : op === "new" ? "about:blank" :
        "https://duckduckgo.com/?q=" + encodeURIComponent(arg);
      const fresh = await tabs.create({ windowId: tab.windowId, active: true, url });
      if ((await target()).tab.id !== fresh.id) fail("changed");
      return;
    }
    case "next": case "previous": case "tab": {
      const i = list.findIndex(t => t.id === id);
      const n = op === "tab" ? arg - 1 : (i + (op === "next" ? 1 : -1) + list.length) % list.length;
      if (!list[n] || (list.length < 2 && op !== "tab")) fail("unsupported");
      await tabs.update(list[n].id, {active:true});
      if ((await target()).tab.id !== list[n].id) fail("changed");
      return;
    }
    case "close":
      if (!job.approved || tab.pinned || list.length < 2) fail("denied");
      // A single normal Firefox close request. Never dismiss unload dialogs.
      await tabs.remove(id);
      if ((await tabs.query({windowId:tab.windowId})).some(t => t.id === id)) fail("changed");
      return;
    case "zoomIn": case "zoomOut": case "zoomReset": {
      const before = await tabs.getZoom(id);
      const factor = op === "zoomReset" ? 1 : before + (op === "zoomIn" ? 0.1 : -0.1);
      if (factor < 0.3 || factor > 3) fail("unsupported");
      await confirmTarget(job);
      await tabs.setZoom(id,factor);
      if (Math.abs((await tabs.getZoom(id))-factor)>0.01) fail("changed");
      break;
    }
    case "reload": case "back": case "forward": {
      const method = {reload:"reload",back:"goBack",forward:"goForward"}[op];
      // Firefox may decline or prompt. Never synthesize a form response.
      await tabs[method](id);
      break;
    }
    case "scroll": case "top": case "bottom": case "find": {
      // activeTab, granted only by invoking the toolbar button. Fixed bundled code.
      try { await tabs.executeScript(id,{file:"page.js",frameId:0}); }
      catch { fail("grant"); }
      await confirmTarget(job);
      if ((await tabs.sendMessage(id,job.cmd,{frameId:0})) !== true) fail("unsupported");
      break;
    }
    default: fail("unsupported");
  }
  if ((await target()).tab.id !== id) fail("changed");
}

function clear() {
  clearTimeout(pending?.timer);
  pending = null;
  button.setBadgeText({text:""});
}
function reply(job, state) {
  if (job !== pending) return;
  if (state !== "ready") clear();
  else job.ready = true;
  port.postMessage({id:job.id,state,...(state === "done" && job.source ? {source:job.source} : {}),...(state === "done" && job.detail ? {detail:job.detail} : {})});
}
function review() {
  if (!port) connect();
  if (!pending?.review || pending.ready) return null;
  return {id:pending.id, text: pending.cmd.op === "search" ?
    "Send this query to DuckDuckGo? " + pending.cmd.arg :
    "Close the current Firefox tab (number " + (pending.tab.index+1) + ")?"};
}
function answer(id,yes) {
  if (!pending?.review || pending.id !== id || pending.ready) return;
  pending.approved = yes;
  reply(pending, yes ? "ready" : "denied");
}
async function message(msg) {
  let job = pending;
  try {
    if (msg.dismiss) return dismiss();
    if (msg.prepare) {
      if (pending) clear();
      job = pending = {id:msg.id, cmd:msg.prepare, epoch, until:Date.now()+20000};
      validate(job.cmd);
      if (job.cmd.transfer) {
        if (!["paragraph","selection","title"].includes(job.cmd.op) ||
            !["begin","verify"].includes(job.cmd.transfer)) fail("invalid");
        job.navigation = navigation;
      }
      Object.assign(job,await target());
      await confirmTarget(job);
      if (pages.includes(job.cmd.op)) {
        try {
          [job.document] = await tabs.executeScript(job.tab.id,{file:"semantic.js",frameId:0});
        } catch { fail("grant"); }
        if (!job.document) fail("grant");
        await confirmTarget(job);
      }
      job.review = ["search","close"].includes(job.cmd.op);
      job.timer = setTimeout(() => reply(job,"denied"),20000);
      if (job.review) button.setBadgeText({text:"?"});
      else reply(job,"ready");
    } else if (job && msg.id === job.id) {
      if (msg.abort) { dismiss(); return clear(); }
      if (!msg.commit || !job.ready || job.sent || (job.review && !job.approved)) fail("denied");
      job.sent = true;
      clearTimeout(job.timer);
      await perform(job);
      reply(job,"done");
    }
  } catch (e) {
    if (job) reply(job,["ambiguous","changed","denied","grant","stale"].includes(e.message) ? e.message : "failed");
  }
}
function connect() {
  port = browser.runtime.connectNative("org.kernmantle.browser");
  port.onMessage.addListener(message);
  port.onDisconnect.addListener(() => {
    clear();
    dismiss();
    port = null;
    button.setBadgeText({text:"!"});
  });
}
connect();
